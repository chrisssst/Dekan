use std::path::{Path, PathBuf};
use std::sync::Mutex;

use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use dekan_platform::process::ProcessFinder;
use tracing::{debug, warn};

use crate::error::LcuError;

mod discovery;

pub use discovery::{
    find_lockfile_path_with, lockfile_folders, remember_lockfile_dir, seen_lockfile_dir,
};

static LAST_PROBLEM: Mutex<Option<String>> = Mutex::new(None);

pub(crate) fn first_report(key: &str) -> bool {
    match LAST_PROBLEM.lock() {
        Ok(last) if last.as_deref() == Some(key) => false,
        Ok(mut last) => {
            *last = Some(key.to_owned());
            true
        }
        Err(_) => true,
    }
}

pub(crate) fn clear_report() {
    if let Ok(mut last) = LAST_PROBLEM.lock() {
        *last = None;
    }
}

macro_rules! warn_once {
    ($key:expr, $($arg:tt)+) => {
        if crate::lockfile::first_report($key) {
            warn!($($arg)+)
        } else {
            debug!($($arg)+)
        }
    };
}
pub(crate) use warn_once;

#[derive(Clone, PartialEq, Eq)]
pub struct Lockfile {
    pub process_name: String,
    pub pid: u32,
    pub port: u16,
    pub auth_token: String,
    pub protocol: String,
}

impl std::fmt::Debug for Lockfile {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Lockfile")
            .field("process_name", &self.process_name)
            .field("pid", &self.pid)
            .field("port", &self.port)
            .field("auth_token", &"<redacted>")
            .field("protocol", &self.protocol)
            .finish()
    }
}

impl Lockfile {
    pub fn parse(content: &str) -> Result<Self, LcuError> {
        let trimmed = content.trim();
        let parts: Vec<&str> = trimmed.split(':').collect();

        if parts.len() != 5 {
            return Err(LcuError::InvalidLockfile(format!(
                "expected 5 colon-separated fields, got {}",
                parts.len()
            )));
        }

        let process_name = parts[0].to_string();
        let pid = parts[1]
            .parse::<u32>()
            .map_err(|e| LcuError::InvalidLockfile(format!("invalid PID '{}': {e}", parts[1])))?;
        let port = parts[2]
            .parse::<u16>()
            .map_err(|e| LcuError::InvalidLockfile(format!("invalid port '{}': {e}", parts[2])))?;
        let auth_token = parts[3].to_string();
        let protocol = parts[4].to_string();

        if auth_token.is_empty() {
            return Err(LcuError::InvalidLockfile("auth token is empty".into()));
        }
        if port == 0 {
            return Err(LcuError::InvalidLockfile("port 0".into()));
        }

        Ok(Self {
            process_name,
            pid,
            port,
            auth_token,
            protocol,
        })
    }

    pub fn from_file(path: &Path) -> Result<Self, LcuError> {
        if !path.exists() {
            debug!(path = %path.display(), "Lockfile path does not exist");
            return Err(LcuError::LockfileNotFound);
        }

        let content = match std::fs::read_to_string(path) {
            Ok(content) => content,
            Err(e) => {
                warn_once!(
                    &format!("read:{}:{:?}", path.display(), e.kind()),
                    path = %path.display(),
                    error = %e,
                    kind = ?e.kind(),
                    "Lockfile exists but could not be read"
                );
                return Err(e.into());
            }
        };

        match Self::parse(&content) {
            Ok(lockfile) => {
                debug!(
                    path = %path.display(),
                    process = %lockfile.process_name,
                    pid = lockfile.pid,
                    port = lockfile.port,
                    protocol = %lockfile.protocol,
                    token_len = lockfile.auth_token.len(),
                    "Lockfile parsed"
                );
                Ok(lockfile)
            }
            Err(e) => {
                warn_once!(
                    &format!("malformed:{}:{e}", path.display()),
                    path = %path.display(),
                    error = %e,
                    bytes = content.len(),
                    "Lockfile is present but malformed"
                );
                Err(e)
            }
        }
    }

    pub fn find_lockfile_path(explicit_path: Option<&Path>) -> Option<PathBuf> {
        find_lockfile_path_with(explicit_path, seen_lockfile_dir().as_deref())
    }

    #[must_use]
    pub fn is_client_alive(&self) -> bool {
        match ProcessFinder::find_first_thread_id(self.pid) {
            Ok(Some(_)) => true,
            Ok(None) => false,
            Err(e) => {
                warn_once!(
                    &format!("alive:{}:{e}", self.pid),
                    pid = self.pid,
                    error = %e,
                    "Could not verify whether the client process is alive; assuming it is"
                );
                true
            }
        }
    }

    #[must_use]
    pub fn parse_ux_cmdline(cmdline: &str, pid: u32) -> Option<Self> {
        let args = split_cmdline_args(cmdline);
        let mut port_text = None;
        let mut auth_token = None;
        for (index, arg) in args.iter().enumerate() {
            let (key, val) = match arg.split_once('=') {
                Some((k, v)) => (k, Some(v)),
                None => (arg.as_str(), args.get(index + 1).map(String::as_str)),
            };
            match key {
                "--app-port" => port_text = val.map(|v| v.trim_matches('"').to_owned()),
                "--remoting-auth-token" => auth_token = val.map(|v| v.trim_matches('"').to_owned()),
                _ => {}
            }
        }
        let port = port_text?.parse::<u16>().ok().filter(|&p| p > 0)?;
        let auth_token = auth_token.filter(|t| !t.is_empty())?;
        Some(Self {
            process_name: "LeagueClientUx".to_owned(),
            pid,
            port,
            auth_token,
            protocol: "https".to_owned(),
        })
    }

    pub fn discover(explicit_path: Option<&Path>) -> Result<Self, LcuError> {
        discovery::discover_with_seen(explicit_path, seen_lockfile_dir().as_deref())
    }

    pub fn discover_with_seen(
        explicit_path: Option<&Path>,
        seen_dir: Option<&Path>,
    ) -> Result<Self, LcuError> {
        discovery::discover_with_seen(explicit_path, seen_dir)
    }

    #[must_use]
    pub fn basic_auth_header(&self) -> String {
        let credentials = format!("riot:{}", self.auth_token);
        let encoded = BASE64.encode(credentials.as_bytes());
        format!("Basic {encoded}")
    }

    #[must_use]
    pub fn base_url(&self) -> String {
        format!("https://127.0.0.1:{}", self.port)
    }

    #[must_use]
    pub fn ws_url(&self) -> String {
        format!("wss://127.0.0.1:{}", self.port)
    }
}

fn split_cmdline_args(cmdline: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut current = String::new();
    let mut in_quotes = false;
    let mut has_token = false;
    for ch in cmdline.chars() {
        match ch {
            '"' => {
                in_quotes = !in_quotes;
                has_token = true;
            }
            c if c.is_whitespace() && !in_quotes => {
                if has_token {
                    args.push(std::mem::take(&mut current));
                    has_token = false;
                }
            }
            c => {
                current.push(c);
                has_token = true;
            }
        }
    }
    if has_token {
        args.push(current);
    }
    args
}

#[cfg(test)]
mod tests;
