use std::collections::HashSet;
use std::time::Duration;

use dekan_platform::process::{ProcessFinder, ProcessInstance};
use tracing::warn;

use crate::error::InjectError;
use crate::pipeline::{PipelineConfig, SAFE_HOOK_WINDOW};
use crate::provider::InjectionProvider;

pub fn validate_patcher_binaries(config: &PipelineConfig) -> Result<(), InjectError> {
    InjectionProvider::from_kind(config.provider_kind).validate_binaries(config)
}

#[derive(Debug, Default)]
pub struct LeftoverGames {
    seen: HashSet<ProcessInstance>,
    warned_pids: Vec<u32>,
}

impl LeftoverGames {
    pub fn record(&mut self, instances: impl IntoIterator<Item = ProcessInstance>) {
        self.seen.extend(instances);
    }

    pub fn record_running(&mut self) {
        if let Ok(running) =
            ProcessFinder::find_running_game_instances(&dekan_platform::game_version::GAME_EXES)
        {
            self.record(running);
        }
    }

    pub fn prune_with(&mut self, running: &[ProcessInstance]) -> HashSet<ProcessInstance> {
        let now: HashSet<ProcessInstance> = running.iter().copied().collect();
        self.seen.retain(|item| now.contains(item));
        let mut pids: Vec<u32> = self.seen.iter().map(|(pid, _)| *pid).collect();
        pids.sort_unstable();
        pids.dedup();
        if !pids.is_empty() && pids != self.warned_pids {
            warn!(
                pids = ?pids,
                "A game from earlier still runs in the background: it is not this game"
            );
        }
        self.warned_pids = pids;
        self.seen.clone()
    }

    pub fn leftovers(&mut self) -> HashSet<ProcessInstance> {
        if self.seen.is_empty() {
            return HashSet::new();
        }
        let Ok(running) =
            ProcessFinder::find_running_game_instances(&dekan_platform::game_version::GAME_EXES)
        else {
            return HashSet::new();
        };
        self.prune_with(&running)
    }
}

#[must_use]
pub fn find_new_game_in(
    running: &[ProcessInstance],
    exclude: &HashSet<ProcessInstance>,
) -> Option<ProcessInstance> {
    running.iter().copied().find(|inst| !exclude.contains(inst))
}

#[must_use]
pub fn find_new_game(exclude: &HashSet<ProcessInstance>) -> Option<ProcessInstance> {
    let running =
        ProcessFinder::find_running_game_instances(&dekan_platform::game_version::GAME_EXES)
            .ok()?;
    find_new_game_in(&running, exclude)
}

#[must_use]
pub fn game_already_loading_excluding(
    exclude: &HashSet<ProcessInstance>,
) -> Option<(u32, Duration)> {
    let running = match ProcessFinder::find_running_game_instances(
        &dekan_platform::game_version::GAME_EXES,
    ) {
        Ok(found) => found,
        Err(e) => {
            warn!(error = %e, "Could not look for a running game; arming as if none is loading");
            return None;
        }
    };
    let (pid, _) = find_new_game_in(&running, exclude)?;
    let Some(age) = ProcessFinder::process_age(pid) else {
        warn!(
            pid,
            "The running game's age could not be read; it is treated as not loading yet"
        );
        return None;
    };
    (age > SAFE_HOOK_WINDOW).then_some((pid, age))
}

impl super::InjectionPipeline {
    pub(super) fn require_game_integration(&self) -> Result<(), InjectError> {
        let provider = InjectionProvider::from_kind(self.config.provider_kind);
        let Err((code, reason)) = provider.require_integration(&self.config) else {
            return Ok(());
        };
        let message = format!("{code}: {reason}");
        tracing::warn!(
            provider = ?self.config.provider_kind,
            error_code = code,
            "Game integration unavailable before filesystem or process operations"
        );
        self.publish(dekan_core::state::InjectionStatus::Failed {
            error: message.clone(),
        });
        Err(InjectError::Process(message))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leftover_game_excludes_hung_instance_and_forgets_exited_pid_even_if_reused() {
        let mut tracker = LeftoverGames::default();
        let old = (4242, 100);
        tracker.record([old]);

        let same_running = vec![old];
        let exclude = tracker.prune_with(&same_running);
        assert!(exclude.contains(&old));
        assert_eq!(find_new_game_in(&same_running, &exclude), None);

        let new_game_same_pid = vec![(4242, 999)];
        let exclude_after_relaunch = tracker.prune_with(&new_game_same_pid);
        assert!(exclude_after_relaunch.is_empty());
        assert_eq!(
            find_new_game_in(&new_game_same_pid, &exclude_after_relaunch),
            Some((4242, 999))
        );

        let mixed = vec![old, (5151, 200)];
        tracker.record([old]);
        let exclude_mixed = tracker.prune_with(&mixed);
        assert_eq!(find_new_game_in(&mixed, &exclude_mixed), Some((5151, 200)));
    }
}
