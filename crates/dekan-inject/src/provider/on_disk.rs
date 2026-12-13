use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use crate::{
    build::wadalign,
    error::InjectError,
    injector::overlay_process::{OverlayProcess, PatcherSignal, ShutdownHook},
    pipeline::PipelineConfig,
};

pub async fn spawn_on_disk(
    config: &PipelineConfig,
    mods: &[String],
    _state_tx: Option<dekan_core::state::StateSender>,
) -> Result<OverlayProcess, InjectError> {
    let game_dir = dekan_platform::paths::normalize_game_dir(&config.overlay_config.game_dir)
        .unwrap_or_else(|| config.overlay_config.game_dir.clone());
    let mods_dir = config.overlay_config.mods_dir.clone();
    let mods = mods.to_vec();
    info!(
        step = "start",
        mods = ?mods,
        game_dir = %game_dir.display(),
        "on-disk arming started"
    );

    refuse_running_game(
        "guard_before_planning",
        "the game is already running and holds its WAD files open; an on-disk patch is only written before the game starts",
    )?;
    restore_previous_patch(&game_dir);

    let (signal_tx, signal_rx) = mpsc::unbounded_channel::<PatcherSignal>();
    let patch = plan_patch(game_dir.clone(), mods_dir, mods).await?;
    if patch.is_empty() {
        warn!(
            step = "plan_patch",
            "on-disk patch is empty; no WAD host slots found for the requested mods"
        );
    }

    refuse_running_game(
        "guard_before_writing",
        "the game started while the patch was being planned; it has already read its WAD files, so writing now would only leave them patched for nothing",
    )?;

    let patch = Arc::new(patch);
    apply_patch(game_dir.clone(), Arc::clone(&patch)).await?;
    let _ = signal_tx.send(PatcherSignal::Armed); // ignore-ok: unbounded channel; receiver lives in OverlayProcess returned below
    let _ = signal_tx.send(PatcherSignal::Hooked); // ignore-ok: same
    let shutdown_hook: ShutdownHook = Box::new(move || {
        Box::pin(async move {
            if game_is_running() {
                info!("Game still running; waiting for it to exit before the patch is undone");
                if !wait_for_game_exit().await {
                    warn!(
                        "The game outlived the wait; the patch stays and is undone before the next match"
                    );
                    return;
                }
            }
            let result =
                tokio::task::spawn_blocking(move || wadalign::restore(&game_dir, &patch)).await;
            match result {
                Ok(Ok(n)) => info!(restored = n, "on-disk patch restored"),
                Ok(Err(e)) => warn!(
                    err = %e,
                    "on-disk restore failed; WAD files may need manual recovery"
                ),
                Err(e) => warn!(err = %e, "on-disk restore task panicked"),
            }
        })
    });
    Ok(OverlayProcess::from_managed_session(
        signal_rx,
        None,
        Some(shutdown_hook),
    ))
}

fn refuse_running_game(step: &'static str, reason: &str) -> Result<(), InjectError> {
    if game_is_running() {
        error!(
            step,
            "on-disk step refused: the game process already exists"
        );
        return Err(InjectError::Overlay(reason.to_owned()));
    }
    debug!(step, "on-disk step passed: no game process yet");
    Ok(())
}

fn restore_previous_patch(game_dir: &std::path::Path) {
    let started = std::time::Instant::now();
    match wadalign::restore_from_disk(game_dir) {
        Ok(0) => debug!(
            step = "restore_previous",
            ms = started.elapsed().as_millis(),
            "on-disk step done: no patch left by an earlier match"
        ),
        Ok(n) => info!(
            step = "restore_previous",
            ms = started.elapsed().as_millis(),
            restored = n,
            "on-disk step done: patch left by an earlier match restored"
        ),
        Err(e) => warn!(
            step = "restore_previous",
            ms = started.elapsed().as_millis(),
            err = %e,
            "on-disk step degraded: patch left by an earlier match not restored"
        ),
    }
}

async fn plan_patch(
    game_dir: std::path::PathBuf,
    mods_dir: std::path::PathBuf,
    mods: Vec<String>,
) -> Result<wadalign::WadAlignPatch, InjectError> {
    let started = std::time::Instant::now();
    let result = tokio::task::spawn_blocking({
        let game_dir = game_dir.clone();
        move || {
            let cancel = AtomicBool::new(false);
            let entries = collect_overlay_entries(&game_dir, &mods_dir, &mods, &cancel)?;
            wadalign::build_patch(&game_dir, &entries, &cancel)
        }
    })
    .await
    .map_err(|e| InjectError::Process(format!("wadalign build task panicked: {e}")))?;
    match &result {
        Ok(patch) => info!(
            step = "plan_patch",
            ms = started.elapsed().as_millis(),
            slots = patch.slot_count(),
            wads = patch.wads.len(),
            "on-disk step done: patch planned"
        ),
        Err(e) => error!(
            step = "plan_patch",
            ms = started.elapsed().as_millis(),
            err = %e,
            "on-disk step failed: the patch could not be planned"
        ),
    }
    result
}

async fn apply_patch(
    game_dir: std::path::PathBuf,
    patch: Arc<wadalign::WadAlignPatch>,
) -> Result<usize, InjectError> {
    let started = std::time::Instant::now();
    let slots = patch.slot_count();
    let result = tokio::task::spawn_blocking(move || wadalign::apply(&game_dir, &patch))
        .await
        .map_err(|e| InjectError::Process(format!("wadalign apply task panicked: {e}")))?;
    match &result {
        Ok(written) => info!(
            step = "apply_patch",
            ms = started.elapsed().as_millis(),
            slots,
            written,
            "on-disk step done: the game WAD files hold the patch"
        ),
        Err(e) => error!(
            step = "apply_patch",
            ms = started.elapsed().as_millis(),
            slots,
            err = %e,
            "on-disk step failed: the patch was not written"
        ),
    }
    result
}

const EXIT_POLL: std::time::Duration = std::time::Duration::from_secs(2);
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(60 * 60);

async fn wait_for_game_exit() -> bool {
    let deadline = std::time::Instant::now() + EXIT_WAIT;
    while std::time::Instant::now() < deadline {
        tokio::time::sleep(EXIT_POLL).await;
        if !game_is_running() {
            return true;
        }
    }
    false
}

fn game_is_running() -> bool {
    dekan_platform::process::ProcessFinder::find_any_process(
        &dekan_platform::game_version::GAME_EXES,
    )
    .ok()
    .flatten()
    .is_some()
}

fn decoded_bin(entry: &crate::overlay_builder::OverlayEntry) -> Option<Vec<u8>> {
    match dekan_wad::CompressionType::from_type_byte(entry.kind) {
        Ok(dekan_wad::CompressionType::Raw) => Some(entry.data.clone()),
        Ok(dekan_wad::CompressionType::Zstd) => {
            dekan_wad::writer::decode_zstd_bounded(&entry.data, entry.uncompressed_size)
        }
        _ => None,
    }
}

fn collect_overlay_entries(
    game_dir: &std::path::Path,
    mods_dir: &std::path::Path,
    mods: &[String],
    cancel: &AtomicBool,
) -> Result<Vec<wadalign::WadAlignInput>, InjectError> {
    let planned = crate::overlay_builder::plan_entries(game_dir, mods_dir, mods, cancel)?;
    let decoded: Vec<(u64, Vec<u8>)> = planned
        .iter()
        .filter_map(|e| decoded_bin(e).map(|data| (e.path_hash, data)))
        .collect();
    let known_paths = crate::build::wadalign::borrow::scan_decoded(&decoded).paths;
    drop(decoded);
    to_align_inputs(planned, &known_paths)
}

fn to_align_inputs(
    planned: Vec<crate::overlay_builder::OverlayEntry>,
    known_paths: &std::collections::HashMap<u64, String>,
) -> Result<Vec<wadalign::WadAlignInput>, InjectError> {
    let mut entries = Vec::with_capacity(planned.len());
    let mut unnamed = 0usize;
    for entry in planned {
        let compression = dekan_wad::CompressionType::from_type_byte(entry.kind).map_err(|e| {
            InjectError::Overlay(format!(
                "mod entry {:016x} has an unknown compression type {}: {e}",
                entry.path_hash, entry.kind
            ))
        })?;
        let uncompressed_size = usize::try_from(entry.uncompressed_size).map_err(|_| {
            InjectError::Overlay(format!(
                "mod entry {:016x} declares {} uncompressed bytes",
                entry.path_hash, entry.uncompressed_size
            ))
        })?;
        let named = known_paths.get(&entry.path_hash).cloned();
        if named.is_none() {
            unnamed += 1;
        }
        entries.push(wadalign::WadAlignInput {
            path: named.unwrap_or_default(),
            data: entry.data,
            path_hash: Some(entry.path_hash),
            wad_relpath: Some(entry.wad_relpath),
            compression,
            uncompressed_size,
            checksum: entry.checksum,
        });
    }
    info!(
        changed = entries.len(),
        unnamed, "Mod entries planned in memory; no overlay WAD is written for an on-disk patch"
    );
    Ok(entries)
}

#[cfg(test)]
mod tests {
    use crate::provider::{InjectionProvider, ProviderKind};

    #[test]
    fn on_disk_kind_roundtrip() {
        assert_eq!(InjectionProvider::OnDisk.kind(), ProviderKind::OnDisk);
        assert_eq!(
            InjectionProvider::from_kind(ProviderKind::OnDisk).kind(),
            ProviderKind::OnDisk
        );
    }

    #[test]
    fn on_disk_name() {
        assert_eq!(InjectionProvider::OnDisk.name(), "on-disk");
    }

    #[test]
    fn on_disk_capabilities() {
        let caps = InjectionProvider::OnDisk.capabilities();
        assert!(caps.builds_own_overlay);
        assert!(caps.live_match_supported);
    }

    #[test]
    fn no_mods_plans_no_entries_and_reads_no_overlay() {
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let result = super::collect_overlay_entries(
            std::path::Path::new("/nonexistent/game"),
            std::path::Path::new("/nonexistent/mods"),
            &[],
            &cancel,
        );
        assert!(result.is_err(), "a game folder without WADs is an error");
    }

    fn planned(path_hash: u64, kind: u8) -> crate::overlay_builder::OverlayEntry {
        crate::overlay_builder::OverlayEntry {
            wad_relpath: std::path::PathBuf::from("Champions\\Vayne.wad.client"),
            path_hash,
            data: vec![1, 2, 3, 4],
            kind,
            uncompressed_size: 4,
            checksum: 0x1234,
        }
    }

    #[test]
    fn a_planned_entry_keeps_its_slot_facts_and_takes_the_path_its_hash_names() {
        let named = "data/characters/vayne/skins/skin0.bin";
        let hash = dekan_wad::hash::wad_path_hash(named);
        let known = std::collections::HashMap::from([(hash, named.to_owned())]);

        let out =
            super::to_align_inputs(vec![planned(hash, 3), planned(7, 0)], &known).expect("convert");

        assert_eq!(out.len(), 2);
        assert_eq!(out[0].path, named);
        assert_eq!(out[0].path_hash, Some(hash));
        assert_eq!(out[0].compression, dekan_wad::CompressionType::Zstd);
        assert_eq!(out[0].uncompressed_size, 4);
        assert_eq!(out[0].checksum, 0x1234);
        assert_eq!(
            out[0].wad_relpath.as_deref(),
            Some(std::path::Path::new("Champions\\Vayne.wad.client"))
        );
        assert_eq!(out[1].path, "", "an entry no BIN names keeps no path");
    }

    #[test]
    fn an_unknown_compression_type_is_an_error_not_a_silent_drop() {
        let known = std::collections::HashMap::new();
        assert!(super::to_align_inputs(vec![planned(9, 200)], &known).is_err());
    }
}
