use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use dekan_core::phase::GamePhase;
use dekan_core::state::{InjectionStatus, StateReceiver, StateSender, set_injection_status};
use dekan_inject::overlay::OverlayConfig;
use dekan_inject::pipeline::{InjectionPipeline, LeftoverGames, PipelineConfig};
use dekan_platform::paths::{data_dir, state_dir, tools_dir_candidates};
use dekan_platform::process::{ProcessFinder, ProcessInstance};
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

mod arm;
mod lifecycle;
mod prepare;
mod support;
pub(crate) use support::{ARM_DEBOUNCE, GAME_PROCESS_POLL, INITIAL_ARM_DEBOUNCE};

use arm::{arm_key, arming};
use arm_key::{
    ArmDecision, ArmKey, ArmRequest, WantedSkin, arm_decision, arms_in_lobby, build_key,
    is_classic, lobby_mods_fingerprint, lobby_overlay_serves, party_skins, should_disarm,
    wanted_skin_when,
};
use arming::{ArmedPatcher, Arming, next_armed, resume_for_reconnect};
pub use paths::{ResolvedPaths, ToolsSource, required_tool_files, tools_ready};
use prepare::paths;
use support::{match_ended, note_wanted, prefer_lazy_wad_checks};

pub struct InjectionTrigger {
    state_tx: StateSender,
    state_rx: StateReceiver,
    paths: ResolvedPaths,
}

impl InjectionTrigger {
    pub fn new(state_tx: StateSender, state_rx: StateReceiver, paths: ResolvedPaths) -> Self {
        Self {
            state_tx,
            state_rx,
            paths,
        }
    }
}

#[cfg(test)]
mod tests;
