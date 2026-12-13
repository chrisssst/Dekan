use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;

use windows::Win32::Foundation::{CloseHandle, ERROR_NO_MORE_FILES, FILETIME};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetProcessTimes, OpenProcess, PROCESS_NAME_FORMAT,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW, SetThreadPriority,
    THREAD_MODE_BACKGROUND_BEGIN, THREAD_MODE_BACKGROUND_END,
};
use windows::core::{HRESULT, PWSTR};

pub use super::desktop::{
    is_default_desktop, process_desktop, query_process_cmdline, terminate_process,
};

use tracing::debug;

use crate::error::PlatformError;

const FILETIME_UNIX_OFFSET_SECS: u64 = 11_644_473_600;

#[must_use = "the thread leaves background mode when this is dropped"]
pub struct BackgroundThread(());

impl BackgroundThread {
    pub fn enter() -> Option<Self> {
        match unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) } {
            Ok(()) => Some(Self(())),
            Err(e) => {
                debug!(error = %e, "Background thread mode unavailable; the work runs at normal priority");
                None
            }
        }
    }
}

impl Drop for BackgroundThread {
    fn drop(&mut self) {
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) }; // ignore-ok: the thread is ending its background work; a failure only leaves it at low priority
    }
}
pub(crate) fn is_end_of_list(error: &windows::core::Error) -> bool {
    error.code() == HRESULT::from_win32(ERROR_NO_MORE_FILES.0)
}

const FILETIME_TICKS_PER_SEC: u64 = 10_000_000;

#[must_use]
pub fn filetime_age(created_ticks: u64, now: std::time::SystemTime) -> Option<std::time::Duration> {
    let since_unix = now.duration_since(std::time::UNIX_EPOCH).ok()?;
    let now_ticks = since_unix
        .as_secs()
        .checked_add(FILETIME_UNIX_OFFSET_SECS)?
        .checked_mul(FILETIME_TICKS_PER_SEC)?
        .checked_add(u64::from(since_unix.subsec_nanos()) / 100)?;
    let ticks = now_ticks.checked_sub(created_ticks)?;
    Some(std::time::Duration::from_nanos(ticks.saturating_mul(100)))
}

pub type ProcessInstance = (u32, u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcessEntry {
    pub pid: u32,
    pub name: String,
}

pub struct ProcessFinder;

impl ProcessFinder {
    #[must_use]
    pub fn process_creation_ticks(pid: u32) -> Option<u64> {
        let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
        let mut created = FILETIME::default();
        let mut exited = FILETIME::default();
        let mut kernel = FILETIME::default();
        let mut user = FILETIME::default();
        let times =
            unsafe { GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) };
        unsafe {
            let _ = CloseHandle(handle); // ignore-ok: handle released after the query; nothing to recover from
        };
        times.ok()?;
        Some((u64::from(created.dwHighDateTime) << 32) | u64::from(created.dwLowDateTime))
    }

    #[must_use]
    pub fn process_age(pid: u32) -> Option<std::time::Duration> {
        let ticks = Self::process_creation_ticks(pid)?;
        filetime_age(ticks, std::time::SystemTime::now())
    }

    pub fn running_processes() -> Result<Vec<ProcessEntry>, PlatformError> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut step = unsafe { Process32FirstW(snapshot, &mut entry) };
        let mut processes = Vec::new();
        let mut failure = None;
        loop {
            if let Err(e) = step {
                if !is_end_of_list(&e) {
                    failure = Some(e);
                }
                break;
            }
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name_os = OsString::from_wide(&entry.szExeFile[..len]);
            if let Some(name) = name_os.to_str() {
                processes.push(ProcessEntry {
                    pid: entry.th32ProcessID,
                    name: name.to_owned(),
                });
            }
            step = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        unsafe {
            let _ = CloseHandle(snapshot); // ignore-ok: snapshot handle released
        };
        match failure {
            Some(e) => Err(e.into()),
            None => Ok(processes),
        }
    }

    pub fn find_running_game_instances(
        exe_names: &[&str],
    ) -> Result<Vec<ProcessInstance>, PlatformError> {
        let matches = Self::find_all_processes(exe_names)?;
        Ok(matches
            .into_iter()
            .map(|(_, pid)| (pid, Self::process_creation_ticks(pid).unwrap_or(0)))
            .collect())
    }

    pub fn get_process_path(pid: u32) -> Result<Option<PathBuf>, PlatformError> {
        let handle = match unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) } {
            Ok(h) => h,
            Err(e) => {
                debug!(pid, error = %e, "Process not openable for its image path");
                return Ok(None);
            }
        };

        let mut buffer = vec![0u16; 32_768];
        let mut size = buffer.len() as u32;

        let res = unsafe {
            QueryFullProcessImageNameW(
                handle,
                PROCESS_NAME_FORMAT(0),
                PWSTR(buffer.as_mut_ptr()),
                &mut size,
            )
        };

        unsafe {
            let _ = CloseHandle(handle); // ignore-ok: handle released at teardown; nothing to recover from
        };

        match res {
            Ok(()) if size > 0 => {
                let path_os = OsString::from_wide(&buffer[..size as usize]);
                Ok(Some(PathBuf::from(path_os)))
            }
            Ok(()) => {
                debug!(pid, "The process reported an empty image path");
                Ok(None)
            }
            Err(e) => {
                debug!(pid, error = %e, "Process image path unavailable");
                Ok(None)
            }
        }
    }

    pub fn find_process_path(exe_name: &str) -> Result<Option<PathBuf>, PlatformError> {
        if let Some(pid) = Self::find_process_by_name(exe_name)? {
            Self::get_process_path(pid)
        } else {
            Ok(None)
        }
    }
    pub fn find_process_by_name(exe_name: &str) -> Result<Option<u32>, PlatformError> {
        Self::find_any_process(&[exe_name])
    }

    pub fn find_any_process(exe_names: &[&str]) -> Result<Option<u32>, PlatformError> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;

        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };

        let mut step = unsafe { Process32FirstW(snapshot, &mut entry) };

        let mut found_pid = None;
        let mut failure = None;
        loop {
            if let Err(e) = step {
                if !is_end_of_list(&e) {
                    failure = Some(e);
                }
                break;
            }
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name_os = OsString::from_wide(&entry.szExeFile[..len]);

            if let Some(name_str) = name_os.to_str() {
                if exe_names
                    .iter()
                    .any(|exe| name_str.eq_ignore_ascii_case(exe))
                {
                    found_pid = Some(entry.th32ProcessID);
                    break;
                }
            }

            step = unsafe { Process32NextW(snapshot, &mut entry) };
        }

        unsafe {
            let _ = CloseHandle(snapshot); // ignore-ok: the snapshot is released either way
        };

        match failure {
            Some(e) => Err(e.into()),
            None => Ok(found_pid),
        }
    }

    pub fn find_all_processes(exe_names: &[&str]) -> Result<Vec<(String, u32)>, PlatformError> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut step = unsafe { Process32FirstW(snapshot, &mut entry) };
        let mut matches = Vec::new();
        let mut failure = None;
        loop {
            if let Err(e) = step {
                if !is_end_of_list(&e) {
                    failure = Some(e);
                }
                break;
            }
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name_os = OsString::from_wide(&entry.szExeFile[..len]);
            if let Some(name_str) = name_os.to_str()
                && exe_names
                    .iter()
                    .any(|exe| name_str.eq_ignore_ascii_case(exe))
            {
                matches.push((name_str.to_owned(), entry.th32ProcessID));
            }
            step = unsafe { Process32NextW(snapshot, &mut entry) };
        }
        unsafe {
            let _ = CloseHandle(snapshot); // ignore-ok: snapshot handle released
        };
        match failure {
            Some(e) => Err(e.into()),
            None => Ok(matches),
        }
    }

    pub fn find_first_thread_id(pid: u32) -> Result<Option<u32>, PlatformError> {
        let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) }?;

        let mut entry = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };

        let mut step = unsafe { Thread32First(snapshot, &mut entry) };

        let mut found_tid = None;
        let mut failure = None;
        loop {
            if let Err(e) = step {
                if !is_end_of_list(&e) {
                    failure = Some(e);
                }
                break;
            }
            if entry.th32OwnerProcessID == pid {
                found_tid = Some(entry.th32ThreadID);
                break;
            }

            step = unsafe { Thread32Next(snapshot, &mut entry) };
        }

        unsafe {
            let _ = CloseHandle(snapshot); // ignore-ok: the snapshot is released either way
        };

        if let Some(e) = failure {
            return Err(e.into());
        }

        if found_tid.is_none() {
            debug!(pid, "No thread found for this PID; the process is gone");
        }

        Ok(found_tid)
    }
}

#[cfg(test)]
mod tests;
