use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use dekan_core::phase::GamePhase;
use dekan_core::state::{StateSender, clear_for_new_game, set_lcu_connected, set_phase};
use dekan_platform::watch::{FolderWatch, WatchOutcome};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use super::tls::make_lcu_tls_connector;
use crate::champ_select::apply_session_to_state;
use crate::client::{DEFAULT_LCU_TIMEOUT, LcuClient};
use crate::error::LcuError;
use crate::lockfile::{Lockfile, lockfile_folders, seen_lockfile_dir};
use crate::websocket::{
    BackoffManager, LcuEvent, TOPIC_CHAMP_SELECT, TOPIC_GAMEFLOW, TOPIC_LOBBY,
    dispatch_event_to_state, make_subscribe_frame,
};

const IDLE_REPORT_EVERY: u32 = 10;

const STABLE_SESSION: Duration = Duration::from_secs(10);
const CLIENT_WATCH_MAX_WAIT: Duration = Duration::from_secs(15);
const FOLDER_CHANGE_THROTTLE: Duration = Duration::from_secs(1);

pub struct LcuObserver {
    explicit_lockfile: Option<PathBuf>,
    state_tx: StateSender,
}

impl LcuObserver {
    pub fn new(state_tx: StateSender, explicit_lockfile: Option<PathBuf>) -> Self {
        Self {
            explicit_lockfile,
            state_tx,
        }
    }

    pub async fn run(&self, token: CancellationToken) {
        let mut backoff = BackoffManager::for_lcu_reconnect();
        let folder_watch = Arc::new(FolderWatch::new());
        let mut seen_dir: Option<PathBuf> = None;

        let mut waiting_since: Option<std::time::Instant> = None;
        let mut idle_reports: u32 = 0;

        while !token.is_cancelled() {
            let explicit = self.explicit_lockfile.clone();
            let seen_for_discover = seen_dir.clone();
            let discovery = tokio::task::spawn_blocking(move || {
                Lockfile::discover_with_seen(explicit.as_deref(), seen_for_discover.as_deref())
                    .map_err(|e| e.to_string())
            });

            let lock_res = tokio::select! {
                () = token.cancelled() => {
                    folder_watch.wake();
                    info!("LCU observer cancelled during lockfile discovery");
                    break;
                }
                joined = discovery => match joined {
                    Ok(res) => res,
                    Err(e) => {
                        warn!(error = %e, "Lockfile discovery task failed to join");
                        Err(LcuError::LockfileNotFound.to_string())
                    }
                },
            };

            if let Some(updated_seen) = seen_lockfile_dir() {
                seen_dir = Some(updated_seen);
            }

            let (had_lockfile, connected) = match lock_res {
                Ok(lockfile) => {
                    info!(
                        pid = lockfile.pid,
                        port = lockfile.port,
                        "League Client lockfile detected. Initiating connection."
                    );

                    let outcome = self.handle_connected_session(&lockfile, &token).await;

                    let previous_phase = self.state_tx.borrow().phase;
                    info!(previous_phase = ?previous_phase, "LCU session closed; match state reset");
                    set_lcu_connected(&self.state_tx, false);
                    clear_for_new_game(&self.state_tx);
                    set_phase(&self.state_tx, GamePhase::None);

                    let established = match outcome {
                        Ok(session_established) => session_established,
                        Err(e) => {
                            warn!(error = %e, pid = lockfile.pid, port = lockfile.port, "LCU session ended or encountered error");
                            false
                        }
                    };
                    (true, established)
                }
                Err(_) => (false, false),
            };

            if connected {
                backoff.reset();
                waiting_since = None;
                idle_reports = 0;
                continue;
            }

            if waiting_since.is_none() {
                waiting_since = Some(std::time::Instant::now());
                idle_reports = 0;
                info!("League Client not running; waiting for it");
            } else if idle_reports % IDLE_REPORT_EVERY == IDLE_REPORT_EVERY - 1 {
                let waited = waiting_since.map(|t| t.elapsed().as_secs()).unwrap_or(0);
                debug!(waited_s = waited, "Still waiting for the League Client");
            }
            idle_reports = idle_reports.saturating_add(1);

            if !had_lockfile {
                backoff.reset();
                if self
                    .wait_for_client_watch(&folder_watch, seen_dir.as_deref(), &token)
                    .await
                {
                    continue;
                }
                if token.is_cancelled() {
                    break;
                }
            }

            let delay = backoff.next_delay();
            tokio::select! {
                () = tokio::time::sleep(delay) => {}
                () = token.cancelled() => {
                    info!("LCU observer loop cancelled during discovery backoff");
                    break;
                }
            }
        }

        info!("LCU observer task finished cleanly");
    }

    async fn wait_for_client_watch(
        &self,
        folder_watch: &Arc<FolderWatch>,
        seen_dir: Option<&Path>,
        token: &CancellationToken,
    ) -> bool {
        let folders = lockfile_folders(self.explicit_lockfile.as_deref(), seen_dir);
        if folders.is_empty() {
            return false;
        }
        let watch = Arc::clone(folder_watch);
        let waker = folder_watch.waker();
        let explicit = self.explicit_lockfile.clone();
        let seen_owned = seen_dir.map(PathBuf::from);
        let started = std::time::Instant::now();

        let watch_task = tokio::task::spawn_blocking(move || {
            watch.wait(&folders, CLIENT_WATCH_MAX_WAIT, || {
                Lockfile::discover_with_seen(explicit.as_deref(), seen_owned.as_deref()).is_ok()
            })
        });

        let outcome = tokio::select! {
            () = token.cancelled() => {
                waker.wake();
                return false;
            }
            joined = watch_task => joined.unwrap_or_default(),
        };

        match outcome {
            Some(WatchOutcome::Ready | WatchOutcome::Timeout) => true,
            Some(WatchOutcome::Changed) => {
                if let Some(rest) = FOLDER_CHANGE_THROTTLE.checked_sub(started.elapsed())
                    && !rest.is_zero()
                {
                    tokio::select! {
                        () = tokio::time::sleep(rest) => {}
                        () = token.cancelled() => return false,
                    }
                }
                true
            }
            Some(WatchOutcome::Woken) | None => false,
        }
    }

    async fn sync_initial_state(&self, rest_client: &LcuClient) {
        match rest_client.get_current_summoner().await {
            Ok(summoner) if !summoner.puuid.is_empty() => {
                debug!("Current summoner identified on LCU connect");
                let current_team = self.state_tx.borrow().team.clone();
                dekan_core::state::set_team(&self.state_tx, Some(summoner.puuid), current_team);
            }
            Ok(_) => warn!("The client returned the current summoner without an id"),
            Err(e) => warn!(error = %e, "Could not read the current summoner on LCU connect"),
        }

        match rest_client.get_gameflow_phase().await {
            Ok(initial_phase) => {
                info!(phase = ?initial_phase, "Initial LCU gameflow phase synced");
                set_phase(&self.state_tx, initial_phase);

                if matches!(
                    initial_phase,
                    GamePhase::Lobby | GamePhase::Matchmaking | GamePhase::ReadyCheck
                ) {
                    match rest_client.get_lobby().await {
                        Ok(lobby) => {
                            crate::lobby::apply_lobby_to_state(&self.state_tx, lobby.as_ref())
                        }
                        Err(e) => warn!(error = %e, "Could not read the lobby on connect"),
                    }
                }

                if initial_phase == GamePhase::ChampSelect {
                    match rest_client.get_champ_select_session().await {
                        Ok(session) => {
                            info!("Initial champ select session populated");
                            apply_session_to_state(&self.state_tx, &session);
                        }
                        Err(e) => {
                            warn!(error = %e, "Could not read the champ select session on connect")
                        }
                    }
                }

                if matches!(
                    initial_phase,
                    GamePhase::Reconnect | GamePhase::InProgress | GamePhase::GameStart
                ) {
                    self.sync_live_game_selection(rest_client).await;
                }
            }
            Err(e) => {
                warn!(error = %e, "Could not sync the initial gameflow phase; the state may be stale until the next client event");
            }
        }
    }

    async fn sync_live_game_selection(&self, rest_client: &LcuClient) {
        let known_champion = self.state_tx.borrow().champion_id;
        match crate::live_selection::resolve_live_selection(rest_client, known_champion).await {
            Ok(live) => {
                info!(
                    champion_id = live.champion_id,
                    skin_id = live.skin_id,
                    source = ?live.source,
                    "Live match champion recovered from LCU gameflow session"
                );
                dekan_core::state::set_champion(&self.state_tx, live.champion_id);
                if live.skin_id != 0 {
                    dekan_core::state::set_selected_skin(&self.state_tx, live.skin_id);
                }
            }
            Err(e) => {
                debug!(error = %e, "Live match champion unavailable from LCU gameflow session");
            }
        }
    }

    async fn handle_connected_session(
        &self,
        lockfile: &Lockfile,
        token: &CancellationToken,
    ) -> Result<bool, LcuError> {
        let rest_client = LcuClient::new(lockfile, DEFAULT_LCU_TIMEOUT)?;

        let mut req = lockfile
            .ws_url()
            .into_client_request()
            .map_err(|e| LcuError::Parse(e.to_string()))?;

        req.headers_mut().insert(
            "Authorization",
            lockfile
                .basic_auth_header()
                .parse()
                .map_err(|e: reqwest::header::InvalidHeaderValue| LcuError::Parse(e.to_string()))?,
        );

        let connector = make_lcu_tls_connector();
        let connect =
            tokio_tungstenite::connect_async_tls_with_config(req, None, false, Some(connector));
        let (mut ws_stream, _) = tokio::select! {
            () = token.cancelled() => {
                info!("LCU observer cancelled during WebSocket connect");
                return Ok(false);
            }
            res = connect => res.map_err(|e| LcuError::WebSocket(e.to_string()))?,
        };

        info!("LCU WebSocket connected successfully");

        let sub_gameflow = make_subscribe_frame(TOPIC_GAMEFLOW);
        let sub_champ_select = make_subscribe_frame(TOPIC_CHAMP_SELECT);
        let sub_lobby = make_subscribe_frame(TOPIC_LOBBY);

        for frame in [sub_gameflow, sub_champ_select, sub_lobby] {
            ws_stream
                .send(Message::Text(frame.into()))
                .await
                .map_err(|e| LcuError::WebSocket(e.to_string()))?;
        }

        info!("Subscribed to gameflow, champ-select and lobby LCU event streams");

        tokio::select! {
            () = token.cancelled() => {
                info!("LCU observer cancelled during initial REST sync");
                return Ok(false);
            }
            () = self.sync_initial_state(&rest_client) => {}
        }
        if let Ok(me) = rest_client.get_current_summoner().await {
            let puuid = (!me.puuid.is_empty()).then_some(me.puuid.clone());
            dekan_core::state::set_local_summoner(&self.state_tx, puuid, me.best_name());
        }
        set_lcu_connected(&self.state_tx, true);

        let started = std::time::Instant::now();
        let mut undecodable_frames = 0u32;
        let reason = loop {
            tokio::select! {
                () = token.cancelled() => {
                    info!("LCU session received cancellation signal; closing stream");
                    let _ = ws_stream.close(None).await; // ignore-ok: closing a socket we are done with
                    return Ok(true);
                }
                msg_opt = ws_stream.next() => {
                    match msg_opt {
                        Some(Ok(Message::Text(text))) => match LcuEvent::parse(&text) {
                            Ok(Some(event)) => {
                                dispatch_event_to_state(&self.state_tx, &event);
                                let needs_reconnect_champ = {
                                    let s = self.state_tx.borrow();
                                    s.phase == GamePhase::Reconnect && s.champion_id.is_none()
                                };
                                if needs_reconnect_champ {
                                    self.sync_live_game_selection(&rest_client).await;
                                }
                            }
                            Ok(None) => {}
                            Err(e) => {
                                undecodable_frames += 1;
                                if undecodable_frames == 1 {
                                    warn!(error = %e, bytes = text.len(), "LCU event frame could not be decoded; the client protocol may have changed");
                                } else {
                                    debug!(error = %e, bytes = text.len(), "LCU event frame could not be decoded");
                                }
                            }
                        },
                        Some(Ok(Message::Ping(payload))) => {
                            let _ = ws_stream.send(Message::Pong(payload)).await; // ignore-ok: a pong that cannot be sent means the socket is gone; the read loop reports it
                        }
                        Some(Ok(Message::Close(_))) => break "close frame from the client",
                        Some(Err(e)) => {
                            warn!(error = %e, "LCU WebSocket read error");
                            break "read error";
                        }
                        None => break "stream ended",
                        _ => {}
                    }
                }
            }
        };

        let lasted = started.elapsed();
        info!(
            reason,
            duration_s = lasted.as_secs(),
            undecodable_frames,
            "LCU WebSocket session ended"
        );
        Ok(lasted >= STABLE_SESSION)
    }
}

#[cfg(test)]
mod tests;
