use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use dekan_platform::fs::{ExtractLimits, atomic_write, validate_archive_path};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tracing::{info, warn};

mod download;
mod manifest;
mod pipeline;

pub(super) use pipeline::{FileRecord, SyncState, file_mtime_ns, save_sync_state};
pub use pipeline::{dir_has_skins, get_local_sha, save_local_sha};
use pipeline::{finish_sync, load_sync_state, plan_downloads, scan_disk};

use download::{TodoFile, download_missing};
use manifest::{MANIFEST_COPY, Manifest, compute_blob_sha, fetch_manifest};

pub(crate) const APP_USER_AGENT: &str = concat!(
    "Dekan/",
    env!("CARGO_PKG_VERSION"),
    " (League of Legends skin manager)"
);

pub const VERSION_FILE_NAME: &str = ".skin_version";
pub const STATE_FILE_NAME: &str = ".skin_sync_state.json";
const VERIFY_WORKERS: usize = 8;

#[derive(Debug, Error)]
pub enum SkinSyncError {
    #[error("Network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Zip extraction error: {0}")]
    Zip(#[from] zip::result::ZipError),

    #[error("Platform filesystem error: {0}")]
    Platform(#[from] dekan_platform::error::PlatformError),

    #[error("Invalid repository response: {0}")]
    InvalidResponse(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SkinSyncResult {
    UpToDate { sha: String },
    Updated { sha: String, files_extracted: usize },
    Skipped { reason: String },
}

#[derive(Debug, Clone)]
pub struct SkinSyncConfig {
    pub api_base: String,
    pub zip_url: String,
    pub manifest_url: String,
    pub raw_base: String,
    pub tree_url: String,
    pub timeout: Duration,
}

impl SkinSyncConfig {
    #[must_use]
    pub fn from_env_value(value: Option<&str>) -> Option<Self> {
        let (owner, repo) = value?.trim().split_once('/')?;
        let valid = |part: &str| {
            !part.is_empty()
                && part != "."
                && part != ".."
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
        };
        if !valid(owner) || !valid(repo) {
            return None;
        }
        Some(Self {
            api_base: format!("https://api.github.com/repos/{owner}/{repo}"),
            zip_url: format!("https://github.com/{owner}/{repo}/archive/refs/heads/main.zip"),
            manifest_url: format!(
                "https://raw.githubusercontent.com/{owner}/{repo}/manifest/manifest.json"
            ),
            raw_base: format!("https://raw.githubusercontent.com/{owner}/{repo}"),
            tree_url: format!(
                "https://api.github.com/repos/{owner}/{repo}/git/trees/main?recursive=1"
            ),
            timeout: Duration::from_secs(30),
        })
    }
}

pub async fn sync_skin_library(
    library_dir: &Path,
    config: &SkinSyncConfig,
    force: bool,
) -> Result<SkinSyncResult, SkinSyncError> {
    let client = reqwest::Client::builder().timeout(config.timeout).build()?;
    let has_skins = dir_has_skins(library_dir);
    let local_sha = get_local_sha(library_dir);
    let state_path = library_dir.join(STATE_FILE_NAME);
    let manifest_copy_path = library_dir.join(MANIFEST_COPY);
    let mut state = load_sync_state(&state_path);

    let etag_for_req = (!force).then(|| state.manifest_etag.clone()).flatten();
    let Some(manifest) = fetch_manifest(
        &client,
        config,
        etag_for_req.as_deref(),
        &manifest_copy_path,
    )
    .await
    else {
        if has_skins {
            return Ok(SkinSyncResult::Skipped {
                reason: "manifest unavailable; keeping existing library".to_owned(),
            });
        }
        return Err(SkinSyncError::InvalidResponse(
            "skin manifest and repository listing unavailable".to_owned(),
        ));
    };

    let sha_label = manifest
        .commit
        .clone()
        .unwrap_or_else(|| "tree-main".to_owned());

    if !force
        && has_skins
        && state.complete == Some(true)
        && local_sha.as_deref() == Some(sha_label.as_str())
    {
        return Ok(SkinSyncResult::UpToDate { sha: sha_label });
    }

    let lib_for_scan = library_dir.to_path_buf();
    let manifest_for_plan = manifest.clone();
    let mut state_for_plan = state.clone();
    let (todo, empty_dirs, state_after_plan) = tokio::task::spawn_blocking(move || {
        let scan = scan_disk(&lib_for_scan);
        let todo = plan_downloads(
            &lib_for_scan,
            &manifest_for_plan,
            &mut state_for_plan,
            &scan.files,
        );
        (todo, scan.empty_dirs, state_for_plan)
    })
    .await
    .map_err(|e| SkinSyncError::Io(std::io::Error::other(e)))?;
    state = state_after_plan;

    let report = download_missing(
        &client,
        &config.raw_base,
        &manifest,
        &mut state,
        &state_path,
        todo,
    )
    .await;

    if report.complete {
        let lib_for_finish = library_dir.to_path_buf();
        let manifest_for_finish = manifest.clone();
        let mut state_for_finish = state.clone();
        let (removed, finished_state) = tokio::task::spawn_blocking(move || {
            let removed = finish_sync(
                &lib_for_finish,
                &manifest_for_finish,
                &mut state_for_finish,
                empty_dirs,
            );
            (removed, state_for_finish)
        })
        .await
        .map_err(|e| SkinSyncError::Io(std::io::Error::other(e)))?;
        state = finished_state;
        save_sync_state(&state_path, &state);
        if let Err(e) = save_local_sha(library_dir, &sha_label) {
            warn!(error = %e, "The skin library version could not be saved");
        }
        info!(
            downloaded = report.downloaded,
            removed,
            sha = %sha_label,
            "Skin library sync complete"
        );
        Ok(SkinSyncResult::Updated {
            sha: sha_label,
            files_extracted: report.downloaded,
        })
    } else {
        state.complete = Some(false);
        save_sync_state(&state_path, &state);
        if has_skins {
            Ok(SkinSyncResult::Skipped {
                reason: format!(
                    "incomplete sync ({} pending, {} failed); existing library retained",
                    report.pending.len(),
                    report.failed
                ),
            })
        } else {
            Err(SkinSyncError::InvalidResponse(format!(
                "skin sync incomplete ({} pending, {} failed)",
                report.pending.len(),
                report.failed
            )))
        }
    }
}

pub fn check_extract_limits_stub() -> ExtractLimits {
    ExtractLimits::default()
}

#[cfg(test)]
mod tests;
