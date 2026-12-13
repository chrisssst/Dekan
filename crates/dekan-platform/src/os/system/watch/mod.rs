#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchOutcome {
    Changed,
    Ready,
    Woken,
    Timeout,
}

#[cfg(windows)]
pub use windows::{FolderWatch, WatchWaker};

#[cfg(target_os = "macos")]
pub use macos::{FolderWatch, WatchWaker};

pub fn wait_in_folders(
    watch: &FolderWatch,
    folders: &[PathBuf],
    timeout: Duration,
    ready: impl FnMut() -> bool,
) -> Option<WatchOutcome> {
    watch.wait(folders, timeout, ready)
}

#[cfg(test)]
mod tests;
