use super::*;

pub(super) fn prefer_lazy_wad_checks(game_dir: &Path) {
    match dekan_platform::client_settings::disable_crash_reporting(game_dir) {
        Ok(true) => info!(
            "Turned the League client's crash reporting off so the injector checks archives as the game loads them"
        ),
        Ok(false) => debug!(
            "The League client's crash reporting is already off or the client has no settings yet"
        ),
        Err(e) => warn!(
            error = %e,
            "Could not turn the League client's crash reporting off; the injector checks every archive as the match starts"
        ),
    }
}

pub(super) async fn match_ended(state_rx: &mut StateReceiver) {
    loop {
        if state_rx.borrow_and_update().phase.is_between_matches() {
            return;
        }
        if state_rx.changed().await.is_err() {
            return std::future::pending().await;
        }
    }
}

pub(super) fn note_wanted(last: &mut Option<WantedSkin>, wanted: WantedSkin, phase: GamePhase) {
    if *last != Some(wanted) {
        debug!(phase = ?phase, wanted = ?wanted, "The skin to arm for changed");
        *last = Some(wanted);
    }
}

#[derive(Default)]
pub(super) struct ElevatedLeagueGuard {
    last_lcu_connected: Option<bool>,
    prompted_pid: std::sync::Arc<std::sync::Mutex<Option<u32>>>,
}

impl ElevatedLeagueGuard {
    pub(super) fn observe(&mut self, state: &dekan_core::state::AppState) {
        if !state.phase.is_between_matches() {
            return;
        }
        if self.last_lcu_connected == Some(state.lcu_connected) {
            return;
        }
        self.last_lcu_connected = Some(state.lcu_connected);
        let connected = state.lcu_connected;
        let prompted = std::sync::Arc::clone(&self.prompted_pid);
        drop(tokio::task::spawn_blocking(move || {
            if !connected {
                *prompted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                let _ = dekan_app::control_panel::de_elevate_riot_client(false); // ignore-ok: background Riot cleanup count unused
                return;
            }
            let Some((name, pid)) = dekan_app::control_panel::league_process_elevated() else {
                *prompted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
                return;
            };
            {
                let mut slot = prompted
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if *slot == Some(pid) {
                    return;
                }
                *slot = Some(pid);
            }
            error!(
                process = %name,
                pid,
                "Riot/League client is running elevated (Administrator); Windows UIPI will block LTK patcher injection until restarted unelevated"
            );
            let text = dekan_platform::i18n::text();
            if matches!(
                dekan_platform::notice::ask_question(
                    text.league_elevated_title,
                    text.league_elevated_body,
                ),
                Ok(true)
            ) {
                let _ = dekan_app::control_panel::de_elevate_riot_client(true); // ignore-ok: user-approved Riot restart count unused
                dekan_platform::panel::refresh_open_panel();
            }
        }));
    }
}

#[derive(Clone, Default)]
pub(super) struct MapPrewarmSlot(std::sync::Arc<std::sync::Mutex<Option<u64>>>);

impl MapPrewarmSlot {
    pub(super) fn try_claim(&self, fp: u64) -> bool {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *slot == Some(fp) {
            return false;
        }
        *slot = Some(fp);
        true
    }

    pub(super) fn release_on_failure(&self, fp: u64) {
        let mut slot = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if *slot == Some(fp) {
            *slot = None;
        }
    }

    pub(super) fn invalidate(&self) {
        *self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = None;
    }
}

pub(super) fn map_prewarm_fingerprint(selection: &dekan_core::mods::ModSelection) -> Option<u64> {
    if selection.map.is_none() && selection.others.is_empty() {
        return None;
    }
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    let mut mix = |s: &str| {
        for b in s.as_bytes() {
            hash ^= u64::from(*b);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
        hash ^= 0xff;
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    };
    if let Some(map_id) = &selection.map {
        mix(map_id);
    }
    let mut others: Vec<&str> = selection.others.iter().map(String::as_str).collect();
    others.sort_unstable();
    for id in others {
        mix(id);
    }
    Some(hash)
}

fn targets_base_map_wad(entry: &dekan_core::mods::ModEntry) -> bool {
    dekan_app::mods_store::targeted_aliases(entry)
        .iter()
        .any(|alias| {
            alias
                .strip_prefix("map")
                .is_some_and(|rest| !rest.is_empty() && rest.bytes().all(|b| b.is_ascii_digit()))
        })
}

impl InjectionTrigger {
    pub(super) fn ltf_tools_dirs(&self) -> Vec<PathBuf> {
        let mut dirs =
            tools_dir_candidates(&data_dir().unwrap_or_else(|_| self.paths.tools_dir.clone()));
        if !dirs.contains(&self.paths.tools_dir) {
            dirs.insert(0, self.paths.tools_dir.clone());
        }
        dirs
    }

    pub(super) fn effective_game_dir(&self, pid: Option<u32>) -> PathBuf {
        let from_process = pid.and_then(|pid| match ProcessFinder::get_process_path(pid) {
            Ok(Some(exe_path)) => exe_path
                .parent()
                .and_then(dekan_platform::paths::normalize_game_dir),
            Ok(None) => None,
            Err(e) => {
                debug!(pid, error = %e, "The game process path could not be read; using the known game folder");
                None
            }
        });

        let dir = from_process
            .or_else(|| dekan_platform::paths::normalize_game_dir(&self.paths.game_dir))
            .or_else(dekan_platform::paths::discover_game_dir)
            .unwrap_or_else(|| self.paths.game_dir.clone());

        if !dir.is_dir() {
            if let Some(discovered) = dekan_platform::paths::discover_game_dir() {
                info!(from = %dir.display(), discovered = %discovered.display(), "The game folder did not exist; using the discovered path");
                return discovered;
            }
            warn!(game = %dir.display(), "The game folder is not known or does not exist; the overlay build may fail");
        }
        dir
    }

    pub(super) fn pipeline_config(&self, game_dir: PathBuf) -> PipelineConfig {
        use dekan_inject::provider::{ProviderKind, ProviderSelectionContext, ProviderSelector};

        let resolved_game_dir = if game_dir.is_dir() {
            game_dir
        } else {
            dekan_platform::paths::discover_game_dir().unwrap_or_else(|| {
                warn!("No game directory found; using paths.game_dir as fallback");
                self.paths.game_dir.clone()
            })
        };

        let league_root = if resolved_game_dir
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.eq_ignore_ascii_case("game"))
        {
            resolved_game_dir
                .parent()
                .map_or_else(|| resolved_game_dir.clone(), Path::to_path_buf)
        } else {
            resolved_game_dir.clone()
        };

        let lcu_exe = league_root.join("LeagueClientUx.exe");
        if !lcu_exe.is_file() {
            debug!(lcu = %lcu_exe.display(), "LeagueClientUx.exe not found next to League install root");
        }

        let selection = ProviderSelector::resolve(&ProviderSelectionContext::discover(
            self.ltf_tools_dirs(),
            resolved_game_dir.clone(),
        ));
        let diagnostics = selection.summary();

        let (provider_kind, native_host_exe, native_dll_path, native_target) =
            match selection.chosen {
                Some(desc) if desc.kind == ProviderKind::LtkStandalone => (
                    ProviderKind::LtkStandalone,
                    desc.host_exe,
                    desc.dll_path,
                    None,
                ),
                Some(desc) if desc.kind == ProviderKind::Native => (
                    ProviderKind::Native,
                    desc.host_exe,
                    desc.dll_path,
                    Some(dekan_inject::pipeline::NativeWindowTarget {
                        window_title: "League of Legends (TM) Client".to_string(),
                        image_name: "League of Legends.exe".to_string(),
                    }),
                ),
                Some(desc) if desc.kind == ProviderKind::MacOs => {
                    (ProviderKind::MacOs, None, None, None)
                }
                Some(desc) if desc.kind == ProviderKind::OnDisk => {
                    (ProviderKind::OnDisk, None, None, None)
                }
                _ => (ProviderKind::Ltf, None, None, None),
            };

        info!(
            tools_dir = %self.paths.tools_dir.display(),
            provider = ?provider_kind,
            diagnostics = %diagnostics,
            game_dir = %resolved_game_dir.display(),
            league_root = %league_root.display(),
            "Pipeline provider resolved"
        );

        PipelineConfig {
            provider_kind,
            native_host_exe,
            native_dll_path,
            native_target,
            overlay_config: OverlayConfig {
                mods_dir: self.paths.mods_dir.clone(),
                overlay_dir: self.paths.overlay_dir.clone(),
                game_dir: resolved_game_dir,
            },
            hook_timeout: dekan_inject::pipeline::DEFAULT_HOOK_TIMEOUT,
            build_timeout: dekan_inject::pipeline::DEFAULT_BUILD_TIMEOUT,
            late_budget: dekan_inject::pipeline::DEFAULT_LATE_BUDGET,
        }
    }

    pub(super) fn spawn_map_prewarm(
        &self,
        selection: dekan_core::mods::ModSelection,
        fp: u64,
        slot: MapPrewarmSlot,
    ) {
        if !slot.try_claim(fp) {
            return;
        }
        let dirs = self.ltf_tools_dirs();
        let roots = self.paths.mod_roots.clone();
        let mods_dir = self.paths.mods_dir.clone();
        let prewarm_dir = mods_dir.clone();
        let game_dir = self.effective_game_dir(None);
        tokio::spawn(async move {
            let staged = tokio::task::spawn_blocking(move || {
                let catalog = dekan_core::mods::scan_catalog(&roots, None, &|_| true);
                let map_others: Vec<String> = selection
                    .others
                    .iter()
                    .filter(|id| catalog.find(id).is_some_and(targets_base_map_wad))
                    .cloned()
                    .collect();
                if selection.map.is_none() && map_others.is_empty() {
                    return Vec::new();
                }
                let map_selection = dekan_core::mods::ModSelection {
                    map: selection.map,
                    others: map_others,
                    ..Default::default()
                };
                let staged = dekan_app::mods_store::stage_selected_keep_existing(
                    &catalog,
                    &map_selection,
                    None,
                    &mods_dir,
                );
                let staged =
                    dekan_inject::gamedata::materialize_gamedata_mods(staged, &mods_dir, &game_dir);
                prepare::mods::drop_incompatible_mods(staged, &mods_dir, &game_dir)
            })
            .await
            .unwrap_or_default();
            if staged.is_empty() {
                return;
            }
            if !dekan_inject::ltf::prewarm_custom_mods(&dirs, &prewarm_dir, &staged).await {
                slot.release_on_failure(fp);
            }
        });
    }
}

pub(crate) const ARM_DEBOUNCE: Duration = Duration::from_millis(500);

pub(crate) const INITIAL_ARM_DEBOUNCE: Duration = Duration::from_millis(450);

pub(crate) const GAME_PROCESS_POLL: Duration = Duration::from_millis(100);
