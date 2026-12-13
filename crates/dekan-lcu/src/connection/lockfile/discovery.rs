use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use dekan_platform::process::{ProcessEntry, ProcessFinder};
use tracing::{debug, warn};

use super::{Lockfile, clear_report, warn_once};
use crate::error::LcuError;

static SEEN_LOCKFILE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

#[must_use]
pub fn seen_lockfile_dir() -> Option<PathBuf> {
    SEEN_LOCKFILE_DIR
        .lock()
        .ok()
        .and_then(|guard| guard.clone())
}

pub fn remember_lockfile_dir(lockfile_path: &Path) {
    if let Some(parent) = lockfile_path.parent()
        && let Ok(mut guard) = SEEN_LOCKFILE_DIR.lock()
    {
        *guard = Some(parent.to_path_buf());
    }
}

fn is_client_exe_name(name: &str) -> bool {
    dekan_platform::game_version::CLIENT_EXES
        .iter()
        .any(|exe| name.eq_ignore_ascii_case(exe))
}

fn is_ux_exe_name(name: &str) -> bool {
    dekan_platform::game_version::CLIENT_EXES
        .iter()
        .any(|exe| name.eq_ignore_ascii_case(exe) && exe.to_ascii_lowercase().contains("ux"))
}

pub(crate) fn is_lockfile_candidate(path: &Path, snapshot: Option<&[ProcessEntry]>) -> bool {
    if !path.is_file() {
        return false;
    }
    let Ok(content) = std::fs::read_to_string(path) else {
        return false;
    };
    let Ok(data) = Lockfile::parse(&content) else {
        return true;
    };
    if data.pid == 0 {
        return false;
    }
    let Some(processes) = snapshot else {
        return true;
    };
    if let Some(proc_entry) = processes.iter().find(|p| p.pid == data.pid) {
        return is_client_exe_name(&proc_entry.name);
    }
    false
}

fn candidate_lockfiles_in_dir(dir: &Path) -> [PathBuf; 3] {
    [
        dir.join("lockfile"),
        dir.join("LeagueClient").join("lockfile"),
        dir.join("Contents/LoL/lockfile"),
    ]
}

fn find_in_dir(dir: &Path, snapshot: Option<&[ProcessEntry]>, source: &str) -> Option<PathBuf> {
    for candidate in candidate_lockfiles_in_dir(dir) {
        if is_lockfile_candidate(&candidate, snapshot) {
            debug!(path = %candidate.display(), source, "Lockfile located");
            return Some(candidate);
        }
    }
    None
}

pub fn find_lockfile_path_with(
    explicit_path: Option<&Path>,
    seen_dir: Option<&Path>,
) -> Option<PathBuf> {
    if let Some(p) = explicit_path {
        if p.is_file() {
            debug!(path = %p.display(), source = "explicit", "Lockfile located");
            return Some(p.to_path_buf());
        }
        warn_once!(
            &format!("configured:{}", p.display()),
            path = %p.display(),
            "Configured lockfile path does not exist; falling back to discovery"
        );
    }

    if let Ok(env_val) = std::env::var("LCU_LOCKFILE") {
        let env_path = PathBuf::from(env_val);
        if env_path.is_file() {
            debug!(path = %env_path.display(), source = "LCU_LOCKFILE", "Lockfile located");
            return Some(env_path);
        }
        warn_once!(
            &format!("env:{}", env_path.display()),
            path = %env_path.display(),
            "LCU_LOCKFILE is set but points nowhere"
        );
    }

    let snapshot = ProcessFinder::running_processes().ok();
    let snap_ref = snapshot.as_deref();

    if let Some(dir) = seen_dir
        && let Some(found) = find_in_dir(dir, snap_ref, "seen-dir")
    {
        return Some(found);
    }

    for install in dekan_platform::paths::riot_league_installs() {
        if let Some(found) = find_in_dir(&install, snap_ref, "riot-client-installs") {
            return Some(found);
        }
    }

    if let Some(processes) = snap_ref {
        for proc_entry in processes.iter().filter(|p| is_client_exe_name(&p.name)) {
            match ProcessFinder::get_process_path(proc_entry.pid) {
                Ok(Some(exe_path)) => {
                    for ancestor in exe_path.ancestors().skip(1).take(7) {
                        if let Some(found) =
                            find_in_dir(ancestor, snap_ref, proc_entry.name.as_str())
                        {
                            return Some(found);
                        }
                    }
                    warn_once!(
                        &format!("beside:{}", exe_path.display()),
                        process = %proc_entry.name,
                        exe = %exe_path.display(),
                        "Client process is running but no lockfile was found beside it"
                    );
                }
                Ok(None) => {}
                Err(e) => {
                    warn_once!(
                        &format!("inspect:{}:{e}", proc_entry.name),
                        process = %proc_entry.name,
                        error = %e,
                        "Could not inspect processes while looking for the client"
                    );
                }
            }
        }
    }

    debug!("No lockfile found by any resolution step");
    None
}

#[must_use]
pub fn lockfile_folders(explicit_path: Option<&Path>, seen_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(p) = explicit_path
        && let Some(parent) = p.parent()
    {
        candidates.push(parent.to_path_buf());
    }
    if let Ok(env_val) = std::env::var("LCU_LOCKFILE")
        && let Some(parent) = Path::new(&env_val).parent()
    {
        candidates.push(parent.to_path_buf());
    }
    if let Some(dir) = seen_dir.map(Path::to_path_buf).or_else(seen_lockfile_dir) {
        candidates.push(dir);
    }
    for install in dekan_platform::paths::riot_league_installs() {
        let macos_sub = install.join("Contents/LoL");
        candidates.push(install);
        candidates.push(macos_sub);
    }

    let mut seen_keys = HashSet::new();
    let mut folders = Vec::new();
    for folder in candidates {
        if !folder.is_dir() {
            continue;
        }
        let key = folder
            .canonicalize()
            .unwrap_or_else(|_| folder.clone())
            .to_string_lossy()
            .to_ascii_lowercase();
        if seen_keys.insert(key) {
            folders.push(folder);
        }
    }
    folders
}

pub(crate) fn discover_with_seen(
    explicit_path: Option<&Path>,
    seen_dir: Option<&Path>,
) -> Result<Lockfile, LcuError> {
    if let Some(path) = find_lockfile_path_with(explicit_path, seen_dir) {
        remember_lockfile_dir(&path);
        if let Ok(lockfile) = Lockfile::from_file(&path) {
            if lockfile.is_client_alive() {
                clear_report();
                return Ok(lockfile);
            }
            warn_once!(
                &format!("stale:{}:{}", path.display(), lockfile.pid),
                path = %path.display(),
                pid = lockfile.pid,
                port = lockfile.port,
                "Stale lockfile: the client process is gone. Not connecting"
            );
        }
    }

    let snapshot = ProcessFinder::running_processes().ok();
    if let Some(processes) = snapshot {
        let mut ux_seen = 0usize;
        let mut unreadable = 0usize;
        let mut without_credentials = 0usize;
        for proc_entry in processes.iter().filter(|p| is_ux_exe_name(&p.name)) {
            ux_seen += 1;
            let Some(cmd) = dekan_platform::process::query_process_cmdline(proc_entry.pid) else {
                unreadable += 1;
                continue;
            };
            let Some(found) = Lockfile::parse_ux_cmdline(&cmd, proc_entry.pid) else {
                without_credentials += 1;
                continue;
            };
            debug!(
                pid = found.pid,
                port = found.port,
                token_len = found.auth_token.len(),
                "LCU credentials recovered from LeagueClientUx command line"
            );
            clear_report();
            return Ok(found);
        }
        if ux_seen > 0 {
            warn_once!(
                &format!("cmdline:{ux_seen}:{unreadable}:{without_credentials}"),
                ux_seen,
                unreadable,
                without_credentials,
                "LeagueClientUx is running but its command line gave no LCU credentials"
            );
        }
    }
    Err(LcuError::LockfileNotFound)
}
