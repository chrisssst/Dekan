use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use tracing::debug;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FindCloseChangeNotification,
    FindFirstChangeNotificationW,
};
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForMultipleObjects};
use windows::core::HSTRING;

use super::WatchOutcome;

struct WakeEvent(HANDLE);

unsafe impl Send for WakeEvent {}
unsafe impl Sync for WakeEvent {}

impl Drop for WakeEvent {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            unsafe {
                let _ = CloseHandle(self.0); // ignore-ok: manual-reset event released on drop
            }
        }
    }
}

#[derive(Clone)]
pub struct WatchWaker {
    event: Option<Arc<WakeEvent>>,
}

impl WatchWaker {
    pub fn wake(&self) {
        if let Some(event) = &self.event {
            unsafe {
                let _ = SetEvent(event.0); // ignore-ok: setting our own wake event fails only if already invalid
            }
        }
    }
}

struct ChangeHandles(Vec<HANDLE>);

impl Drop for ChangeHandles {
    fn drop(&mut self) {
        for handle in self.0.drain(..) {
            unsafe {
                let _ = FindCloseChangeNotification(handle); // ignore-ok: closing folder change notification on teardown
            }
        }
    }
}

pub struct FolderWatch {
    event: Option<Arc<WakeEvent>>,
}

impl Default for FolderWatch {
    fn default() -> Self {
        Self::new()
    }
}

impl FolderWatch {
    #[must_use]
    pub fn new() -> Self {
        let handle = unsafe { CreateEventW(None, true, false, None) };
        let event = match handle {
            Ok(h) if !h.is_invalid() => Some(Arc::new(WakeEvent(h))),
            Ok(_) => None,
            Err(e) => {
                debug!(error = %e, "Could not create FolderWatch wake event");
                None
            }
        };
        Self { event }
    }

    #[must_use]
    pub fn waker(&self) -> WatchWaker {
        WatchWaker {
            event: self.event.as_ref().map(Arc::clone),
        }
    }

    pub fn wake(&self) {
        self.waker().wake();
    }

    pub fn wait(
        &self,
        folders: &[PathBuf],
        timeout: Duration,
        mut ready: impl FnMut() -> bool,
    ) -> Option<WatchOutcome> {
        let wake = self.event.as_ref()?;
        let flags = FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE;
        let mut handles = ChangeHandles(Vec::with_capacity(folders.len()));

        for folder in folders {
            let wide = HSTRING::from(folder.as_os_str());
            match unsafe { FindFirstChangeNotificationW(&wide, false, flags) } {
                Ok(h) if h != INVALID_HANDLE_VALUE && !h.is_invalid() => {
                    handles.0.push(h);
                }
                Ok(_) => {
                    debug!(folder = %folder.display(), "Cannot watch folder (invalid handle)");
                }
                Err(e) => {
                    debug!(folder = %folder.display(), error = %e, "Cannot watch folder");
                }
            }
        }

        if handles.0.is_empty() {
            return None;
        }
        if ready() {
            return Some(WatchOutcome::Ready);
        }

        let mut objects = Vec::with_capacity(1 + handles.0.len());
        objects.push(wake.0);
        objects.extend_from_slice(&handles.0);
        let wait_ms = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX);
        let result = unsafe { WaitForMultipleObjects(&objects, false, wait_ms) };
        if result == WAIT_OBJECT_0 {
            return Some(WatchOutcome::Woken);
        }
        if result.0 > WAIT_OBJECT_0.0 && result.0 < WAIT_OBJECT_0.0 + objects.len() as u32 {
            return Some(WatchOutcome::Changed);
        }
        if result == WAIT_TIMEOUT {
            return Some(WatchOutcome::Timeout);
        }
        debug!(
            code = result.0,
            error = %windows::core::Error::from_thread(),
            "FolderWatch wait failed"
        );
        None
    }
}
