use std::path::Path;
use std::sync::{Mutex, OnceLock};

use dekan_platform::panel::PanelStats;
use tracing::debug;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MatchStats {
    pub wins: u32,
    pub losses: u32,
}

static SESSION_STATS: OnceLock<Mutex<MatchStats>> = OnceLock::new();

fn session_store() -> &'static Mutex<MatchStats> {
    SESSION_STATS.get_or_init(|| Mutex::new(MatchStats::default()))
}

#[must_use]
pub fn winrate_pct(wins: u32, losses: u32) -> u8 {
    let total = wins.saturating_add(losses);
    if total == 0 {
        return 0;
    }
    let rounded = (u64::from(wins) * 100 + u64::from(total) / 2) / u64::from(total);
    u8::try_from(rounded.min(100)).unwrap_or(100)
}

#[must_use]
pub fn load(_state_dir: &Path) -> MatchStats {
    session_store()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default()
}

pub fn reset_session() {
    if let Ok(mut guard) = session_store().lock() {
        *guard = MatchStats::default();
    }
    debug!("Session match stats reset");
}

pub fn record_match(
    _state_dir: &Path,
    skin_id: u32,
    _champion_name: &str,
    _skin_name: &str,
    won: bool,
) {
    let (wins, losses) = {
        let mut guard = session_store()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if won {
            guard.wins = guard.wins.saturating_add(1);
        } else {
            guard.losses = guard.losses.saturating_add(1);
        }
        (guard.wins, guard.losses)
    };
    debug!(
        skin_id,
        won,
        total_wins = wins,
        total_losses = losses,
        "Session match stats recorded"
    );
}

#[must_use]
pub fn load_summary(state_dir: &Path) -> PanelStats {
    let stats = load(state_dir);
    PanelStats {
        wins: stats.wins,
        losses: stats.losses,
        winrate: winrate_pct(stats.wins, stats.losses),
        top: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_session_matches_and_resets_cleanly() {
        let dir = Path::new(".");
        reset_session();
        record_match(dir, 238031, "Zed", "Debonair Zed", true);
        record_match(dir, 157009, "Yasuo", "Nightbringer Yasuo", true);
        record_match(dir, 51006, "Caitlyn", "Headhunter Caitlyn", false);

        let summary = load_summary(dir);
        assert_eq!(summary.wins, 2);
        assert_eq!(summary.losses, 1);
        assert_eq!(summary.winrate, 67);
        assert!(summary.top.is_empty());

        reset_session();
        let cleared = load_summary(dir);
        assert_eq!(cleared.wins, 0);
        assert_eq!(cleared.losses, 0);
        assert_eq!(cleared.winrate, 0);
    }
}
