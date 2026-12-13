use std::time::Duration;

use dekan_core::overlay::ExploreMod;

use super::*;

pub(super) type PendingImport = futures_util::future::BoxFuture<'static, Option<FinishedImport>>;
pub(super) type PendingExplore =
    futures_util::future::BoxFuture<'static, Result<(u64, Vec<ExploreMod>), String>>;

pub(super) struct FinishedImport {
    category: ModCategory,
    champion: Option<ChampionId>,
    alias: Option<String>,
    source: PathBuf,
    outcome: Result<PathBuf, mods_store::ImportRefusal>,
    text: &'static dekan_platform::i18n::Text,
    from_watcher: bool,
}

pub(super) async fn next_import(pending: &mut Option<PendingImport>) -> Option<FinishedImport> {
    match pending {
        Some(task) => {
            let finished = task.await;
            *pending = None;
            finished
        }
        None => std::future::pending().await,
    }
}

pub(super) async fn next_explore(
    pending: &mut Option<PendingExplore>,
) -> Result<(u64, Vec<ExploreMod>), String> {
    match pending {
        Some(task) => {
            let out = task.await;
            *pending = None;
            out
        }
        None => std::future::pending().await,
    }
}

pub(super) async fn watch_downloads_and_import(
    own_root: PathBuf,
    category: ModCategory,
    champion: Option<ChampionId>,
    alias: Option<String>,
    url: String,
    text: &'static dekan_platform::i18n::Text,
) -> Option<FinishedImport> {
    if !(url.starts_with("https://runeforge.dev/") || url.starts_with("https://divineskins.gg/")) {
        return None;
    }
    let open_url = url.clone();
    drop(tokio::task::spawn_blocking(move || {
        let _ = dekan_platform::shell::open_web_page(&open_url); // ignore-ok: browser launch is best-effort
    }));
    let dl_dir = mods_store::explore::user_downloads_dir()?;
    let baseline = mods_store::explore::snapshot_downloads(&dl_dir);
    let mut candidate: Option<(PathBuf, u64)> = None;
    for _ in 0..300 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let current = mods_store::explore::snapshot_downloads(&dl_dir);
        let newest = current
            .into_iter()
            .filter(|(p, mtime)| baseline.get(p).is_none_or(|old| mtime > old))
            .max_by_key(|(_, mtime)| *mtime);
        let Some((path, _)) = newest else {
            candidate = None;
            continue;
        };
        let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        if size == 0 {
            continue;
        }
        if candidate
            .as_ref()
            .is_some_and(|(p, s)| p == &path && *s == size)
        {
            let from = path.clone();
            let outcome = tokio::task::spawn_blocking(move || {
                mods_store::import_archive(&own_root, category, champion, &from).or_else(|e| {
                    if e == mods_store::ImportRefusal::NoChampion && category == ModCategory::Skin {
                        mods_store::import_archive(&own_root, ModCategory::Other, None, &from)
                    } else {
                        Err(e)
                    }
                })
            })
            .await
            .ok()?;
            return Some(FinishedImport {
                category,
                champion,
                alias,
                source: path,
                outcome,
                text,
                from_watcher: true,
            });
        }
        candidate = Some((path, size));
    }
    None
}

pub(super) async fn pick_and_import(
    owner: isize,
    own_root: PathBuf,
    category: ModCategory,
    champion: Option<ChampionId>,
    alias: Option<String>,
    text: &'static dekan_platform::i18n::Text,
) -> Option<FinishedImport> {
    let title = text.import_title;
    let picked = tokio::task::spawn_blocking(move || {
        dekan_platform::dialog::pick_file(
            owner,
            title,
            "Mods (*.fantome, *.zip, *.modpkg)",
            "*.fantome;*.zip;*.modpkg",
        )
    })
    .await;
    let source = match picked {
        Ok(Ok(Some(path))) => path,
        Ok(Ok(None)) => return None,
        Ok(Err(e)) => {
            warn!(error = %e, "The file dialog could not be shown; nothing imported");
            return None;
        }
        Err(e) => {
            error!(error = %e, "The file dialog task failed");
            return None;
        }
    };
    let from = source.clone();
    let outcome = tokio::task::spawn_blocking(move || {
        mods_store::import_archive(&own_root, category, champion, &from)
    })
    .await
    .ok()?;
    Some(FinishedImport {
        category,
        champion,
        alias,
        source,
        outcome,
        text,
        from_watcher: false,
    })
}

impl OverlaySession {
    pub(super) fn start_import(
        &mut self,
        category: ModCategory,
        champion: Option<ChampionId>,
        alias: Option<String>,
        locale: Option<&str>,
    ) {
        if self.pending_import.is_some() {
            return;
        }
        let text = dekan_platform::i18n::Language::for_locale(locale).text();
        self.pending_import = Some(Box::pin(pick_and_import(
            self.controller.window_handle(),
            self.mods.own_root.clone(),
            category,
            champion,
            alias,
            text,
        )));
    }

    pub(super) async fn finish_import(&mut self, finished: FinishedImport) {
        let FinishedImport {
            category,
            champion,
            alias,
            source,
            outcome,
            text,
            from_watcher,
        } = finished;
        match outcome {
            Ok(destination) => {
                info!(category = ?category, source = %source.display(), destination = %destination.display(), "Custom mod imported");
                self.global_mods_loaded = false;
                if from_watcher {
                    let name = destination
                        .file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("mod");
                    self.explore.watch_status = Some(format!("ok:{name}"));
                }
                if let Some(champion_id) = champion {
                    let panel = self.refresh_mods(champion_id, alias).await;
                    self.controller.set_mods(panel);
                }
            }
            Err(reason) => {
                warn!(category = ?category, source = %source.display(), reason = %reason, "Custom mod import refused");
                let message = dekan_platform::i18n::fill(
                    text.import_refused,
                    "reason",
                    &reason.describe(text),
                );
                if from_watcher {
                    self.explore.watch_status = Some(format!("err:{message}"));
                } else {
                    let title = text.import_title;
                    drop(tokio::task::spawn_blocking(move || {
                        dekan_platform::shell::message_box(title, &message);
                    }));
                }
            }
        }
    }

    pub(super) fn party_view(&self) -> dekan_core::overlay::InClientPartyView {
        let state = self.state_rx.borrow();
        let connected = match state.party_status {
            dekan_core::party::PartyStatus::Connected { members } => members,
            _ => 0,
        };
        let joinable_friends = if !state.party_share
            && connected >= 2
            && dekan_core::party::may_ask_to_share(state.phase)
        {
            connected - 1
        } else {
            0
        };
        let peer_identities = state
            .party_peers
            .iter()
            .filter_map(|p| {
                p.identity
                    .as_ref()
                    .filter(|id| !id.is_empty())
                    .map(|id| (p.puuid.clone(), id.clone()))
            })
            .collect();
        let mut members = Vec::new();
        if state.party_share && connected > 0 {
            if let Some(me) = state
                .local_summoner_name
                .as_deref()
                .map(str::trim)
                .filter(|n| !n.is_empty())
            {
                members.push(me.to_owned());
            }
            for peer in &state.party_peers {
                let name = peer.display_name.trim();
                members.push(if name.is_empty() {
                    format!("Player #{}", peer.member_id % 1000)
                } else {
                    name.to_owned()
                });
            }
            while members.len() < connected {
                members.push(format!("Player #{}", members.len() + 1));
            }
        }
        dekan_core::overlay::InClientPartyView {
            joinable_friends,
            connected_members: if state.party_share { connected } else { 0 },
            members,
            local_identity: state.local_identity.clone(),
            peer_identities,
        }
    }

    pub(super) fn resolve_mods_folder(
        root: &std::path::Path,
        category: Option<dekan_core::mods::ModCategory>,
    ) -> std::path::PathBuf {
        match category {
            Some(cat) => root.join(cat.folder()),
            None => root.to_path_buf(),
        }
    }

    pub(super) fn open_mods_folder(&self, category: Option<dekan_core::mods::ModCategory>) {
        let target = Self::resolve_mods_folder(&self.mods.own_root, category);
        let _ = std::fs::create_dir_all(&target); // ignore-ok: open_folder below reports failure if target could not be created
        match dekan_platform::shell::open_folder(&target) {
            Ok(()) => info!(folder = %target.display(), "Custom mods folder opened"),
            Err(e) => {
                warn!(error = %e, folder = %target.display(), "Could not open the custom mods folder")
            }
        }
    }
}
