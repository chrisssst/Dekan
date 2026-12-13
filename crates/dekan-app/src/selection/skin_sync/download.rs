use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use dekan_platform::fs::atomic_write;
use futures_util::stream::{FuturesUnordered, StreamExt};
use reqwest::header::USER_AGENT;
use tracing::{debug, info, warn};

use super::manifest::{Manifest, encode_repo_path};
use super::{APP_USER_AGENT, FileRecord, SyncState, file_mtime_ns};

pub const DOWNLOAD_WORKERS: usize = 4;
pub const DOWNLOAD_PROBE_WORKERS: usize = 6;
pub const DOWNLOAD_SAMPLE_S: f64 = 5.0;
pub const DOWNLOAD_SAMPLE_FILES: usize = 32;
pub const DOWNLOAD_PROBE_MIN_FILES: usize = 128;
pub const DOWNLOAD_PROBE_GAIN: f64 = 1.15;
pub const DOWNLOAD_ATTEMPTS: usize = 3;
pub const STATE_FLUSH_S: Duration = Duration::from_secs(2);

#[derive(Debug, Clone)]
pub struct DownloadConcurrency {
    pub base: usize,
    pub limit: usize,
    pub maximum: usize,
    pub enabled: bool,
    baseline: Option<f64>,
    start: Instant,
    bytes: u64,
    files: usize,
}

impl DownloadConcurrency {
    #[must_use]
    pub fn new(workers: usize, count: usize, now: Instant) -> Self {
        let maximum = if workers == DOWNLOAD_WORKERS && count >= DOWNLOAD_PROBE_MIN_FILES {
            DOWNLOAD_PROBE_WORKERS
        } else {
            workers
        };
        Self {
            base: workers,
            limit: workers,
            maximum,
            enabled: maximum != workers,
            baseline: None,
            start: now,
            bytes: 0,
            files: 0,
        }
    }

    pub fn observe(
        &mut self,
        now: Instant,
        size: u64,
        files: usize,
        had_error: bool,
        remaining: usize,
    ) {
        if !self.enabled {
            return;
        }
        if had_error {
            self.limit = self.base;
            self.enabled = false;
            return;
        }
        self.bytes = self.bytes.saturating_add(size);
        self.files = self.files.saturating_add(files);
        let elapsed = now.duration_since(self.start).as_secs_f64();
        if elapsed < DOWNLOAD_SAMPLE_S || self.files < DOWNLOAD_SAMPLE_FILES {
            return;
        }
        let rate = self.bytes as f64 / elapsed;
        match self.baseline {
            None => {
                if remaining < DOWNLOAD_SAMPLE_FILES || rate <= 0.0 {
                    self.enabled = false;
                    return;
                }
                self.baseline = Some(rate);
                self.limit = self.maximum;
            }
            Some(base_rate) => {
                if rate < base_rate * DOWNLOAD_PROBE_GAIN {
                    self.limit = self.base;
                    self.enabled = false;
                }
            }
        }
        self.start = now;
        self.bytes = 0;
        self.files = 0;
    }
}

#[derive(Debug, Clone)]
pub(super) struct TodoFile {
    pub repo_path: String,
    pub local_path: PathBuf,
    pub sha: String,
    pub size: u64,
}

#[derive(Debug, Default)]
pub(super) struct DownloadReport {
    pub complete: bool,
    pub downloaded: usize,
    pub failed: usize,
    pub throttled: bool,
    pub pending: Vec<String>,
}

enum FileOutcome {
    Ok,
    Throttled(String),
    Failed(String),
    Skipped,
}

fn candidate_urls(raw_base: &str, commit: Option<&str>, repo_path: &str) -> Vec<String> {
    let quoted = encode_repo_path(repo_path);
    let mut urls = Vec::with_capacity(2);
    if let Some(sha) = commit {
        urls.push(format!("{raw_base}/{sha}/{quoted}"));
    }
    urls.push(format!("{raw_base}/main/{quoted}"));
    urls
}

async fn download_one(
    client: &reqwest::Client,
    raw_base: &str,
    commit: Option<&str>,
    entry: &TodoFile,
    stop: &AtomicBool,
) -> (FileOutcome, bool) {
    let mut detail = String::new();
    let mut retried = false;

    for url in candidate_urls(raw_base, commit, &entry.repo_path) {
        for attempt in 0..DOWNLOAD_ATTEMPTS {
            if stop.load(Ordering::Relaxed) {
                return (FileOutcome::Skipped, retried);
            }
            let sent = client
                .get(&url)
                .header(USER_AGENT, APP_USER_AGENT)
                .send()
                .await;
            let mut resp = match sent {
                Ok(r) => r,
                Err(e) => {
                    detail = e.to_string();
                    if attempt + 1 < DOWNLOAD_ATTEMPTS {
                        retried = true;
                        let secs = (1u64 << attempt).min(4);
                        tokio::time::sleep(Duration::from_secs(secs)).await;
                    }
                    continue;
                }
            };

            let status = resp.status();
            if matches!(status.as_u16(), 403 | 429) {
                stop.store(true, Ordering::Relaxed);
                return (
                    FileOutcome::Throttled(format!("HTTP {}", status.as_u16())),
                    retried,
                );
            }
            if status == reqwest::StatusCode::NOT_FOUND {
                detail = "HTTP 404".to_owned();
                break;
            }
            if !status.is_success() {
                detail = format!("HTTP {}", status.as_u16());
                if attempt + 1 < DOWNLOAD_ATTEMPTS {
                    retried = true;
                    let secs = (1u64 << attempt).min(4);
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
                continue;
            }

            let mut ctx = ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY);
            ctx.update(format!("blob {}\0", entry.size).as_bytes());
            let mut buf = Vec::with_capacity(
                usize::try_from(entry.size)
                    .unwrap_or(0)
                    .min(8 * 1024 * 1024),
            );
            let mut read_err = None;
            loop {
                match resp.chunk().await {
                    Ok(Some(chunk)) => {
                        ctx.update(&chunk);
                        buf.extend_from_slice(&chunk);
                    }
                    Ok(None) => break,
                    Err(e) => {
                        read_err = Some(e.to_string());
                        break;
                    }
                }
            }
            if let Some(err) = read_err {
                detail = err;
                if attempt + 1 < DOWNLOAD_ATTEMPTS {
                    retried = true;
                    let secs = (1u64 << attempt).min(4);
                    tokio::time::sleep(Duration::from_secs(secs)).await;
                }
                continue;
            }

            let got_sha: String = ctx
                .finish()
                .as_ref()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            if got_sha != entry.sha {
                detail = "content differs from the manifest".to_owned();
                break;
            }

            let dest = entry.local_path.clone();
            let write_res = tokio::task::spawn_blocking(move || atomic_write(&dest, &buf, false))
                .await
                .map_err(|e| e.to_string())
                .and_then(|r| r.map_err(|e| e.to_string()));
            match write_res {
                Ok(()) => return (FileOutcome::Ok, retried),
                Err(e) => {
                    detail = e;
                    if attempt + 1 < DOWNLOAD_ATTEMPTS {
                        retried = true;
                        let secs = (1u64 << attempt).min(4);
                        tokio::time::sleep(Duration::from_secs(secs)).await;
                    }
                }
            }
        }
    }
    (FileOutcome::Failed(detail), retried)
}

pub(super) async fn download_missing(
    client: &reqwest::Client,
    raw_base: &str,
    manifest: &Manifest,
    state: &mut SyncState,
    state_path: &Path,
    todo: Vec<TodoFile>,
) -> DownloadReport {
    let mut report = DownloadReport::default();
    if todo.is_empty() {
        report.complete = true;
        return report;
    }

    let total_bytes: u64 = todo.iter().map(|t| t.size).sum::<u64>().max(1);
    info!(
        files = todo.len(),
        bytes = total_bytes,
        "Downloading skin library files"
    );

    let stop = Arc::new(AtomicBool::new(false));
    let mut last_flush = Instant::now();
    let mut concurrency = DownloadConcurrency::new(DOWNLOAD_WORKERS, todo.len(), last_flush);
    let mut iter = todo.into_iter().peekable();
    let mut in_flight = FuturesUnordered::new();

    loop {
        while in_flight.len() < concurrency.limit && !stop.load(Ordering::Relaxed) {
            let Some(entry) = iter.next() else {
                break;
            };
            let c = client.clone();
            let base = raw_base.to_owned();
            let commit = manifest.commit.clone();
            let stop_ref = Arc::clone(&stop);
            in_flight.push(async move {
                let (outcome, retried) =
                    download_one(&c, &base, commit.as_deref(), &entry, &stop_ref).await;
                (entry, outcome, retried)
            });
        }

        let Some((entry, outcome, retried)) = in_flight.next().await else {
            break;
        };

        let mut verified_bytes = 0u64;
        let mut verified_files = 0usize;
        let mut had_error = retried;

        match outcome {
            FileOutcome::Ok => {
                verified_bytes = entry.size;
                verified_files = 1;
                report.downloaded += 1;
                if let Ok(meta) = std::fs::metadata(&entry.local_path) {
                    state.files.insert(
                        entry.repo_path,
                        FileRecord(entry.sha, meta.len(), file_mtime_ns(&meta)),
                    );
                }
            }
            FileOutcome::Failed(detail) => {
                had_error = true;
                report.failed += 1;
                report.pending.push(entry.repo_path.clone());
                warn!(path = %entry.repo_path, detail = %detail, "Could not download skin file");
            }
            FileOutcome::Throttled(detail) => {
                had_error = true;
                report.pending.push(entry.repo_path);
                if !report.throttled {
                    stop.store(true, Ordering::Relaxed);
                    report.throttled = true;
                    warn!(detail = %detail, "GitHub is throttling skin downloads; remaining files resume on next start");
                }
            }
            FileOutcome::Skipped => {
                had_error = true;
                report.pending.push(entry.repo_path);
            }
        }

        if last_flush.elapsed() >= STATE_FLUSH_S {
            super::save_sync_state(state_path, state);
            last_flush = Instant::now();
        }

        let remaining_count = in_flight.len() + iter.size_hint().0;
        let previous_limit = concurrency.limit;
        concurrency.observe(
            Instant::now(),
            verified_bytes,
            verified_files,
            had_error,
            remaining_count,
        );
        if concurrency.limit != previous_limit && !stop.load(Ordering::Relaxed) {
            debug!(
                from = previous_limit,
                to = concurrency.limit,
                "Download concurrency adjusted"
            );
        }
    }

    for rest in iter {
        report.pending.push(rest.repo_path);
    }
    report.complete = report.pending.is_empty();
    report
}
