use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use super::WatchOutcome;

#[derive(Clone)]
pub struct WatchWaker {
    woken: Arc<AtomicBool>,
}

impl WatchWaker {
    pub fn wake(&self) {
        self.woken.store(true, Ordering::SeqCst);
    }
}

pub struct FolderWatch {
    woken: Arc<AtomicBool>,
}

impl Default for FolderWatch {
    fn default() -> Self {
        Self::new()
    }
}

impl FolderWatch {
    #[must_use]
    pub fn new() -> Self {
        Self {
            woken: Arc::new(AtomicBool::new(false)),
        }
    }

    #[must_use]
    pub fn waker(&self) -> WatchWaker {
        WatchWaker {
            woken: Arc::clone(&self.woken),
        }
    }

    pub fn wake(&self) {
        self.waker().wake();
    }

    pub fn wait(
        &self,
        _folders: &[PathBuf],
        _timeout: Duration,
        mut ready: impl FnMut() -> bool,
    ) -> Option<WatchOutcome> {
        if self.woken.load(Ordering::SeqCst) {
            return Some(WatchOutcome::Woken);
        }
        if ready() {
            return Some(WatchOutcome::Ready);
        }
        None
    }
}
