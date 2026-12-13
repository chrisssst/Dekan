use anyhow::Result;
use dekan_platform::sealed_client::client_is_sealed;
use tracing::{info, warn};

const RELAUNCHED: &str = "--sealed-client-relaunch";

pub fn relaunch_for_sealed_client(args: &[String]) -> Result<bool> {
    if args.iter().any(|a| a == RELAUNCHED) {
        info!("Already relaunched for a sealed client; staying in this process");
        return Ok(false);
    }
    let Some(lockfile) = dekan_lcu::lockfile::Lockfile::find_lockfile_path(None) else {
        return Ok(false);
    };
    let client_pid = dekan_platform::process::ProcessFinder::find_any_process(
        &dekan_platform::game_version::CLIENT_EXES,
    )
    .ok()
    .flatten();
    let sealed = client_is_sealed(&lockfile, client_pid);
    if !sealed.needs_elevation() {
        return Ok(false);
    }
    let Ok(exe) = std::env::current_exe() else {
        warn!("A sealed client needs elevation, but this executable's path is unknown");
        return Ok(false);
    };
    warn!(
        lockfile = %lockfile.display(),
        tencent = sealed.is_tencent(),
        "The client keeps its lockfile unreadable; asking Windows to relaunch Dekan with the rights to read it"
    );
    match dekan_platform::elevation::run_elevated(&exe, RELAUNCHED) {
        Ok(dekan_platform::elevation::ElevatedRun::Declined) => {
            warn!(
                "Elevation declined; skins cannot load while the client holds its lockfile unreadable"
            );
            Ok(false)
        }
        Ok(_) => {
            info!("Relaunched with elevation for a sealed client; this process is done");
            Ok(true)
        }
        Err(e) => {
            warn!(error = %e, "Could not relaunch for a sealed client");
            Ok(false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dekan_platform::sealed_client::SealedClient;

    #[test]
    fn a_process_that_already_relaunched_never_asks_again() {
        let args = vec!["dekan.exe".to_owned(), RELAUNCHED.to_owned()];
        assert!(!relaunch_for_sealed_client(&args).expect("no error"));
    }

    #[test]
    fn an_open_client_is_left_alone() {
        assert_eq!(
            client_is_sealed(std::path::Path::new("Z:/no/such/lockfile"), None),
            SealedClient::Open
        );
    }
}
