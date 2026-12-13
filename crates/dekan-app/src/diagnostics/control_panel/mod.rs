use std::path::PathBuf;

use dekan_core::party::PartyStatus;
use dekan_platform::i18n::{Text, fill};
use dekan_platform::panel::{PanelCheck, PanelSnapshot};

mod export;
mod redact;
mod repair;

pub use export::export_diagnostics;
pub use repair::{
    REPAIR_STATE_BUSY, REPAIR_STATE_ERROR, REPAIR_STATE_IDLE, REPAIR_STATE_OK, RepairClientReport,
    RepairSkinsReport, RepairState, format_client_feedback, format_skins_feedback, repair_client,
    repair_epoch, repair_skins_and_mods,
};

#[derive(Debug, Clone)]
pub struct Facts {
    pub status: String,
    pub party_line: String,
    pub in_room: bool,
    pub party_members: Vec<String>,
    pub auto_accept: bool,
    pub injection: bool,
    pub random_skin: bool,
    pub light_loading: bool,
    pub in_client_ui: bool,
    pub autostart: bool,
    pub reduce_motion: bool,
    pub notifications: bool,
    pub tools_present: bool,
    pub game_found: bool,
    pub lcu_connected: bool,
    pub elevated: bool,
    pub league_elevated: bool,
    pub update: Option<String>,
    pub ltk_update: Option<(String, String)>,
    pub custom_mods: Option<crate::mod_repair::ScanSummary>,
    pub stats: dekan_platform::panel::PanelStats,
    pub repair: dekan_platform::panel::PanelRepair,
}

#[must_use]
pub fn party_line(status: &PartyStatus, hosting: bool, text: &Text) -> (String, bool) {
    match status {
        PartyStatus::Off => (text.party_off.to_owned(), false),
        PartyStatus::Unavailable { .. } => (text.party_unavailable.to_owned(), false),
        PartyStatus::Connecting if hosting => (text.party_created_connecting.to_owned(), true),
        PartyStatus::Connecting => (text.party_connecting.to_owned(), true),
        PartyStatus::Connected { members } => {
            let line = if hosting {
                text.party_created_in_room
            } else {
                text.party_in_room
            };
            (fill(line, "n", &members.to_string()), true)
        }
        PartyStatus::Error { .. } => (text.party_reconnecting.to_owned(), true),
    }
}

#[must_use]
pub fn snapshot(facts: &Facts, text: &Text) -> PanelSnapshot {
    let check = |label: &str, ok: bool, detail: String| PanelCheck {
        label: label.to_owned(),
        ok,
        detail,
    };
    let custom_mods = facts.custom_mods.map(|summary| {
        check(
            text.check_custom_mods,
            summary.refused == 0,
            fill(
                &fill(
                    text.detail_custom_mods,
                    "repaired",
                    &summary.repaired.to_string(),
                ),
                "refused",
                &summary.refused.to_string(),
            ),
        )
    });
    PanelSnapshot {
        status: facts.status.clone(),
        party_line: facts.party_line.clone(),
        in_room: facts.in_room,
        party_members: facts.party_members.clone(),
        auto_accept: facts.auto_accept,
        injection: facts.injection,
        random_skin: facts.random_skin,
        light_loading: facts.light_loading,
        in_client_ui: facts.in_client_ui,
        autostart: facts.autostart,
        reduce_motion: facts.reduce_motion,
        notifications: facts.notifications,
        update_line: facts.update.as_deref().map(|latest| {
            fill(
                &fill(text.panel_update_line, "version", latest),
                "current",
                dekan_platform::version::display_version(),
            )
        }),
        ltk_update_line: facts.ltk_update.as_ref().map(|(installed, latest)| {
            fill(
                &fill(text.panel_ltk_update_line, "latest", latest),
                "installed",
                installed,
            )
        }),
        stats: facts.stats.clone(),
        repair: facts.repair.clone(),
        checks: vec![
            check(
                text.check_injector,
                facts.tools_present,
                if facts.tools_present {
                    text.detail_ok
                } else {
                    text.detail_injector_missing
                }
                .to_owned(),
            ),
            check(
                text.check_game,
                facts.game_found,
                if facts.game_found {
                    text.detail_ok
                } else {
                    text.detail_game_missing
                }
                .to_owned(),
            ),
            check(
                text.check_client,
                facts.lcu_connected,
                if facts.lcu_connected {
                    text.detail_client_connected
                } else {
                    text.detail_client_waiting
                }
                .to_owned(),
            ),
            check(
                text.check_privileges,
                !facts.league_elevated,
                if facts.league_elevated {
                    text.detail_league_elevated
                } else if facts.elevated {
                    text.detail_elevated
                } else {
                    text.detail_not_elevated
                }
                .to_owned(),
            ),
        ]
        .into_iter()
        .chain(custom_mods)
        .collect(),
    }
}

const RIOT_STACK_EXES: &[&str] = &[
    "LeagueClientUx.exe",
    "LeagueClient.exe",
    "Riot Client.exe",
    "RiotClientElectron.exe",
    "RiotClientServices.exe",
];

#[must_use]
pub fn league_process_elevated() -> Option<(String, u32)> {
    let list = dekan_platform::process::ProcessFinder::find_all_processes(&[
        "League of Legends.exe",
        "LeagueClient.exe",
        "LeagueClientUx.exe",
        "RiotClientServices.exe",
    ])
    .ok()?;
    list.into_iter()
        .find(|(_, pid)| dekan_platform::elevation::is_process_elevated(*pid) == Some(true))
}

fn find_riot_client_services_exe(running: &[(String, u32)]) -> Option<PathBuf> {
    for (name, pid) in running {
        if name.eq_ignore_ascii_case("RiotClientServices.exe")
            && let Ok(Some(path)) = dekan_platform::process::ProcessFinder::get_process_path(*pid)
            && path.is_file()
        {
            return Some(path);
        }
    }
    let sys_drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
    let installs =
        PathBuf::from(&sys_drive).join(r"ProgramData\Riot Games\RiotClientInstalls.json");
    if let Ok(raw) = std::fs::read_to_string(installs)
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(&raw)
    {
        for key in ["rc_live", "rc_default"] {
            if let Some(p) = json.get(key).and_then(|v| v.as_str()).map(PathBuf::from)
                && p.is_file()
            {
                return Some(p);
            }
        }
    }
    ["C:\\", "D:\\", "E:\\"]
        .into_iter()
        .map(|d| PathBuf::from(d).join(r"Riot Games\Riot Client\RiotClientServices.exe"))
        .find(|p| p.is_file())
}

pub fn de_elevate_riot_client(allow_close_league: bool) -> usize {
    let compat_cleared = dekan_platform::elevation::clear_riot_runas_compat_flags();
    if matches!(
        dekan_platform::process::ProcessFinder::find_process_by_name("League of Legends.exe"),
        Ok(Some(_))
    ) {
        return 0;
    }
    let Ok(running) = dekan_platform::process::ProcessFinder::find_all_processes(RIOT_STACK_EXES)
    else {
        return 0;
    };
    let elevated_procs: Vec<(String, u32)> = running
        .iter()
        .filter(|(_, pid)| dekan_platform::elevation::is_process_elevated(*pid) == Some(true))
        .cloned()
        .collect();
    if elevated_procs.is_empty() {
        return 0;
    }
    let league_open = running.iter().any(|(name, _)| {
        name.eq_ignore_ascii_case("LeagueClient.exe")
            || name.eq_ignore_ascii_case("LeagueClientUx.exe")
    });
    if league_open && !allow_close_league {
        return 0;
    }
    let rc_exe = find_riot_client_services_exe(&running);
    let mut stopped = 0usize;
    for (_, pid) in &running {
        if dekan_platform::elevation::is_process_elevated(*pid) == Some(true)
            && dekan_platform::process::terminate_process(*pid)
        {
            stopped += 1;
        }
    }
    if stopped > 0 {
        std::thread::sleep(std::time::Duration::from_millis(450));
    }
    let mut relaunched = false;
    if league_open
        && stopped > 0
        && let Some(exe) = rc_exe
    {
        relaunched = dekan_platform::elevation::spawn_unelevated(
            &exe,
            &[
                "--launch-product=league_of_legends",
                "--launch-patchline=live",
            ],
        )
        .is_ok();
    }
    tracing::info!(
        stopped,
        compat_cleared,
        relaunched,
        "Cleaned up elevated Riot/League client processes so hooks can attach"
    );
    stopped
}

#[must_use]
pub fn game_found(configured: &std::path::Path) -> bool {
    dekan_platform::paths::is_valid_game_dir(configured)
        || dekan_platform::paths::discover_game_dir().is_some()
}

#[must_use]
pub fn tools_present(files: &[PathBuf]) -> bool {
    files.iter().all(|file| file.is_file())
}

#[cfg(test)]
mod tests;
