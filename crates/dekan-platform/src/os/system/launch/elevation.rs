use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use tracing::debug;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_CANCELLED, ERROR_NO_MORE_ITEMS, HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Security::{
    DuplicateTokenEx, GetTokenInformation, SecurityImpersonation, TOKEN_ACCESS_MASK,
    TOKEN_ADJUST_DEFAULT, TOKEN_ADJUST_SESSIONID, TOKEN_ASSIGN_PRIMARY, TOKEN_DUPLICATE,
    TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation, TokenPrimary,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_SZ, RegCloseKey,
    RegDeleteValueW, RegEnumValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::Win32::System::Threading::{
    CREATE_PROCESS_LOGON_FLAGS, CREATE_UNICODE_ENVIRONMENT, CreateProcessWithTokenW,
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_INFORMATION,
    PROCESS_QUERY_INFORMATION, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
    WaitForSingleObject,
};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::{GetShellWindow, GetWindowThreadProcessId, SW_HIDE};
use windows::core::{HRESULT, HSTRING, PCWSTR, PWSTR, w};

use crate::error::PlatformError;

const ELEVATED_WAIT_MS: u32 = 120_000;

pub use super::ElevatedRun;

pub fn run_elevated(exe: &Path, parameters: &str) -> Result<ElevatedRun, PlatformError> {
    let file = HSTRING::from(exe.as_os_str());
    let parameters = HSTRING::from(parameters);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(parameters.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    if let Err(e) = unsafe { ShellExecuteExW(&mut info) } {
        if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
            return Ok(ElevatedRun::Declined);
        }
        return Err(e.into());
    }
    let waited = unsafe { WaitForSingleObject(info.hProcess, ELEVATED_WAIT_MS) };
    let result = if waited == WAIT_OBJECT_0 {
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(info.hProcess, &mut code) }
            .map(|()| code)
            .map_err(PlatformError::from)
    } else if waited == WAIT_TIMEOUT {
        Err(PlatformError::Io {
            context: format!(
                "the elevated process did not finish within {} s",
                ELEVATED_WAIT_MS / 1000
            ),
            source: std::io::ErrorKind::TimedOut.into(),
        })
    } else {
        Err(PlatformError::Win32(windows::core::Error::from_thread()))
    };
    let _ = unsafe { CloseHandle(info.hProcess) }; // ignore-ok: the handle is released whether the elevated process finished or not
    result.map(ElevatedRun::Finished)
}

pub fn is_elevated() -> bool {
    unsafe {
        let mut token = HANDLE::default();
        if let Err(e) = OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) {
            debug!(error = %e, "Own process token unavailable; assuming not elevated");
            return false;
        }

        let mut elevation = TOKEN_ELEVATION::default();
        let mut return_length = 0u32;
        let success = GetTokenInformation(
            token,
            TokenElevation,
            Some(&mut elevation as *mut _ as *mut _),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut return_length,
        );

        let _ = CloseHandle(token); // ignore-ok: token handle released

        if let Err(e) = &success {
            debug!(error = %e, "Token elevation unreadable; assuming not elevated");
        }
        success.is_ok() && elevation.TokenIsElevated != 0
    }
}

#[must_use]
pub fn is_process_elevated(pid: u32) -> Option<bool> {
    if pid == 0 {
        return None;
    }
    unsafe {
        let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut token = HANDLE::default();
        let opened = OpenProcessToken(proc, TOKEN_QUERY, &mut token);
        let _ = CloseHandle(proc); // ignore-ok: process handle released after token open
        opened.ok()?;
        let mut elevation = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elevation as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        );
        let _ = CloseHandle(token); // ignore-ok: token handle released after query
        ok.ok().map(|()| elevation.TokenIsElevated != 0)
    }
}

fn is_riot_or_league_exe_key(path_key: &str) -> bool {
    let lower = path_key.replace('/', "\\").to_ascii_lowercase();
    [
        "\\riotclientservices.exe",
        "\\riot client.exe",
        "\\riotclientelectron.exe",
        "\\leagueclient.exe",
        "\\leagueclientux.exe",
        "\\league of legends.exe",
    ]
    .iter()
    .any(|suffix| lower.ends_with(suffix))
}

fn strip_runas_tokens(value: &str) -> Option<String> {
    let mut had_runas = false;
    let mut kept = Vec::new();
    for tok in value.split_whitespace() {
        if tok.eq_ignore_ascii_case("RUNASADMIN") {
            had_runas = true;
        } else {
            kept.push(tok);
        }
    }
    if !had_runas {
        return None;
    }
    let non_tilde: Vec<&str> = kept.iter().copied().filter(|t| *t != "~").collect();
    if non_tilde.is_empty() {
        Some(String::new())
    } else {
        Some(kept.join(" "))
    }
}

fn clear_layers_hive(hive: HKEY) -> usize {
    let sub: Vec<u16> = "Software\\Microsoft\\Windows NT\\CurrentVersion\\AppCompatFlags\\Layers\0"
        .encode_utf16()
        .collect();
    let mut key = HKEY::default();
    if unsafe {
        RegOpenKeyExW(
            hive,
            PCWSTR(sub.as_ptr()),
            Some(0),
            KEY_READ | KEY_SET_VALUE,
            &mut key,
        )
    }
    .is_err()
    {
        return 0;
    }
    let mut updates: Vec<(String, String)> = Vec::new();
    let mut idx = 0u32;
    loop {
        let mut name_buf = vec![0u16; 1024];
        let mut name_len = name_buf.len() as u32;
        let mut data_buf = vec![0u8; 2048];
        let mut data_len = data_buf.len() as u32;
        let mut kind = 0u32;
        let status = unsafe {
            RegEnumValueW(
                key,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut kind),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        idx += 1;
        if status.is_err() || kind != REG_SZ.0 {
            continue;
        }
        let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
        if !is_riot_or_league_exe_key(&name) {
            continue;
        }
        let u16_len = (data_len as usize) / 2;
        let wide: Vec<u16> = data_buf[..u16_len * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .take_while(|&c| c != 0)
            .collect();
        let val = String::from_utf16_lossy(&wide);
        if let Some(cleaned) = strip_runas_tokens(&val) {
            updates.push((name, cleaned));
        }
    }
    let mut fixed = 0usize;
    for (name, cleaned) in updates {
        let name_w: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
        let ok = if cleaned.is_empty() {
            unsafe { RegDeleteValueW(key, PCWSTR(name_w.as_ptr())) }.is_ok()
        } else {
            let val_w: Vec<u16> = cleaned.encode_utf16().chain(std::iter::once(0)).collect();
            let raw =
                unsafe { std::slice::from_raw_parts(val_w.as_ptr().cast::<u8>(), val_w.len() * 2) };
            unsafe { RegSetValueExW(key, PCWSTR(name_w.as_ptr()), Some(0), REG_SZ, Some(raw)) }
                .is_ok()
        };
        if ok {
            fixed += 1;
        }
    }
    let _ = unsafe { RegCloseKey(key) }; // ignore-ok: close layers registry key
    fixed
}

pub fn clear_riot_runas_compat_flags() -> usize {
    clear_layers_hive(HKEY_CURRENT_USER) + clear_layers_hive(HKEY_LOCAL_MACHINE)
}

fn wide_null(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

pub fn spawn_unelevated(exe: &Path, args: &[&str]) -> Result<(), PlatformError> {
    if !is_elevated() {
        let mut cmd = std::process::Command::new(exe);
        cmd.args(args);
        if let Some(dir) = exe.parent() {
            cmd.current_dir(dir);
        }
        cmd.spawn().map_err(|source| PlatformError::Io {
            context: format!("spawning {}", exe.display()),
            source,
        })?;
        return Ok(());
    }
    unsafe {
        let shell = GetShellWindow();
        let mut shell_pid = 0u32;
        if !shell.0.is_null() {
            GetWindowThreadProcessId(shell, Some(&mut shell_pid));
        }
        if shell_pid == 0 {
            if let Ok(Some(pid)) =
                super::process::ProcessFinder::find_process_by_name("explorer.exe")
            {
                shell_pid = pid;
            }
        }
        let proc = OpenProcess(PROCESS_QUERY_INFORMATION, false, shell_pid)?;
        let mut tok = HANDLE::default();
        let opened = OpenProcessToken(proc, TOKEN_DUPLICATE, &mut tok);
        let _ = CloseHandle(proc); // ignore-ok: shell process handle released
        opened?;
        let desired = TOKEN_ACCESS_MASK(
            TOKEN_QUERY.0
                | TOKEN_ASSIGN_PRIMARY.0
                | TOKEN_DUPLICATE.0
                | TOKEN_ADJUST_DEFAULT.0
                | TOKEN_ADJUST_SESSIONID.0,
        );
        let mut primary = HANDLE::default();
        let dup = DuplicateTokenEx(
            tok,
            desired,
            None,
            SecurityImpersonation,
            TokenPrimary,
            &mut primary,
        );
        let _ = CloseHandle(tok); // ignore-ok: shell token handle released
        dup?;

        let mut env_block: Vec<u16> = Vec::new();
        for (k, v) in std::env::vars_os() {
            if k.to_string_lossy().eq_ignore_ascii_case("__COMPAT_LAYER") {
                continue;
            }
            env_block.extend(k.encode_wide());
            env_block.push(u16::from(b'='));
            env_block.extend(v.encode_wide());
            env_block.push(0);
        }
        env_block.extend("__COMPAT_LAYER=RunAsInvoker".encode_utf16());
        env_block.push(0);
        env_block.push(0);

        let mut cmd_str = format!("\"{}\"", exe.display());
        for a in args {
            cmd_str.push(' ');
            cmd_str.push_str(a);
        }
        let mut cmd_w: Vec<u16> = cmd_str.encode_utf16().chain(std::iter::once(0)).collect();
        let exe_w = wide_null(exe.as_os_str());
        let work_w = exe.parent().map(|p| wide_null(p.as_os_str()));
        let mut desk_w: Vec<u16> = "Winsta0\\Default\0".encode_utf16().collect();
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            lpDesktop: PWSTR(desk_w.as_mut_ptr()),
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        let res = CreateProcessWithTokenW(
            primary,
            CREATE_PROCESS_LOGON_FLAGS(0),
            PCWSTR(exe_w.as_ptr()),
            Some(PWSTR(cmd_w.as_mut_ptr())),
            CREATE_UNICODE_ENVIRONMENT,
            Some(env_block.as_ptr().cast()),
            work_w
                .as_ref()
                .map_or(PCWSTR::null(), |w| PCWSTR(w.as_ptr())),
            &si,
            &mut pi,
        );
        let _ = CloseHandle(primary); // ignore-ok: primary token handle released
        res?;
        let _ = CloseHandle(pi.hThread); // ignore-ok: child thread handle released
        let _ = CloseHandle(pi.hProcess); // ignore-ok: child process handle released
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_is_elevated_and_process_elevation_query() {
        let own = is_elevated();
        assert_eq!(is_process_elevated(std::process::id()), Some(own));
        assert_eq!(is_process_elevated(0), None);
    }

    #[test]
    fn test_strip_runas_tokens_preserves_other_layers() {
        assert_eq!(strip_runas_tokens("~ RUNASADMIN"), Some(String::new()));
        assert_eq!(
            strip_runas_tokens("~ RUNASADMIN WIN8RTM"),
            Some("~ WIN8RTM".into())
        );
        assert_eq!(strip_runas_tokens("~ WIN8RTM"), None);
        assert!(is_riot_or_league_exe_key(
            r"D:\Riot Games\Riot Client\RiotClientServices.exe"
        ));
        assert!(!is_riot_or_league_exe_key(
            r"C:\Program Files\Rose\Rose.exe"
        ));
    }
}
