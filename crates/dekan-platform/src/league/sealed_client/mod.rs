use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SealedClient {
    Open,
    Sealed { tencent: bool },
}

impl SealedClient {
    #[must_use]
    pub fn needs_elevation(self) -> bool {
        matches!(self, Self::Sealed { .. })
    }

    #[must_use]
    pub fn is_tencent(self) -> bool {
        matches!(self, Self::Sealed { tencent: true })
    }
}

#[must_use]
pub fn looks_tencent(path: &Path) -> bool {
    let text = path.to_string_lossy().to_ascii_lowercase();
    text.contains("wegame") || text.contains("tencent")
}

#[must_use]
pub fn classify(
    lockfile: &Path,
    client_elevated: Option<bool>,
    lockfile_usable: bool,
) -> SealedClient {
    if lockfile_usable || client_elevated != Some(true) {
        return SealedClient::Open;
    }
    SealedClient::Sealed {
        tencent: looks_tencent(lockfile),
    }
}

#[must_use]
pub fn client_is_sealed(lockfile: &Path, client_pid: Option<u32>) -> SealedClient {
    let Some(pid) = client_pid else {
        return SealedClient::Open;
    };
    let usable = std::fs::read(lockfile).is_ok_and(|b| !b.is_empty());
    classify(lockfile, crate::elevation::is_process_elevated(pid), usable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn tencent() -> PathBuf {
        PathBuf::from(r"D:\WeGameApps\LeagueClient\lockfile")
    }

    #[test]
    fn only_an_elevated_client_with_an_unusable_lockfile_is_sealed() {
        assert_eq!(
            classify(&tencent(), Some(true), false),
            SealedClient::Sealed { tencent: true }
        );
        let riot = PathBuf::from(r"C:\Riot Games\League of Legends\lockfile");
        assert_eq!(
            classify(&riot, Some(true), false),
            SealedClient::Sealed { tencent: false }
        );
    }

    #[test]
    fn an_empty_lockfile_the_client_is_still_writing_is_never_sealed() {
        assert_eq!(classify(&tencent(), Some(false), false), SealedClient::Open);
        assert_eq!(classify(&tencent(), None, false), SealedClient::Open);
    }

    #[test]
    fn an_elevated_client_whose_lockfile_reads_fine_is_left_alone() {
        assert_eq!(classify(&tencent(), Some(true), true), SealedClient::Open);
    }

    #[test]
    fn a_client_that_is_not_running_is_never_sealed() {
        assert_eq!(client_is_sealed(&tencent(), None), SealedClient::Open);
    }

    #[test]
    fn the_tencent_install_is_recognised_by_path_alone() {
        assert!(looks_tencent(Path::new(r"D:\WeGameApps\LeagueClient")));
        assert!(looks_tencent(Path::new(r"C:\Tencent\LOL")));
        assert!(!looks_tencent(Path::new(
            r"C:\Riot Games\League of Legends"
        )));
    }
}
