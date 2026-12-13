use super::*;

#[test]
fn test_parse_valid_lockfile() {
    let lf = Lockfile::parse("LeagueClient:12345:55667:supersecrettoken:https\n").unwrap();
    assert_eq!(
        (lf.process_name.as_str(), lf.pid, lf.port),
        ("LeagueClient", 12345, 55667)
    );
    assert_eq!(
        (lf.auth_token.as_str(), lf.protocol.as_str()),
        ("supersecrettoken", "https")
    );
    assert_eq!(
        (lf.base_url(), lf.ws_url()),
        (
            "https://127.0.0.1:55667".into(),
            "wss://127.0.0.1:55667".into()
        )
    );
    let raw_b64 = &lf.basic_auth_header()["Basic ".len()..];
    assert_eq!(
        String::from_utf8(BASE64.decode(raw_b64).unwrap()).unwrap(),
        "riot:supersecrettoken"
    );
}

#[test]
fn test_rejects_malformed_lockfiles() {
    assert!(
        matches!(Lockfile::parse("LeagueClient:12345:55667:token").unwrap_err(), LcuError::InvalidLockfile(m) if m.contains("expected 5"))
    );
    assert!(
        matches!(Lockfile::parse("LeagueClient:12345:notaport:token:https").unwrap_err(), LcuError::InvalidLockfile(m) if m.contains("invalid port"))
    );
    assert!(
        matches!(Lockfile::parse("LeagueClient:12345:55667::https").unwrap_err(), LcuError::InvalidLockfile(m) if m.contains("token is empty"))
    );
}

#[test]
fn test_parse_ux_cmdline_regional() {
    let cmd = r#""D:\WeGame\LeagueClientUx.exe" --app-port=54321 --remoting-auth-token="cn-token_99" --region=CN"#;
    let lf = Lockfile::parse_ux_cmdline(cmd, 8888).expect("regional cmdline");
    assert_eq!(
        (
            lf.pid,
            lf.port,
            lf.auth_token.as_str(),
            lf.protocol.as_str()
        ),
        (8888, 54321, "cn-token_99", "https")
    );
    let spaced =
        r#""D:\WeGame\LeagueClientUx.exe" --app-port 61111 --remoting-auth-token "spaced-tok""#;
    let lf2 = Lockfile::parse_ux_cmdline(spaced, 9999).expect("space-separated cmdline");
    assert_eq!(
        (lf2.pid, lf2.port, lf2.auth_token.as_str()),
        (9999, 61111, "spaced-tok")
    );
    assert!(Lockfile::parse_ux_cmdline("--app-port=0 --remoting-auth-token=x", 1).is_none());
}

#[test]
fn test_find_lockfile_path_explicit() {
    let dir = std::env::temp_dir().join(format!("dekan_test_lock_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir); // ignore-ok: test temp dir
    let lock_path = dir.join("lockfile");
    let live_pid = std::process::id();
    std::fs::write(
        &lock_path,
        format!("LeagueClient:{live_pid}:456:secret:https"),
    )
    .unwrap();
    assert_eq!(
        Lockfile::find_lockfile_path(Some(&lock_path)),
        Some(lock_path.clone())
    );
    let lock = Lockfile::discover(Some(&lock_path)).unwrap();
    assert_eq!(
        (lock.pid, lock.port, lock.auth_token.as_str()),
        (live_pid, 456, "secret")
    );
    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: test temp dir teardown
}

#[test]
fn test_candidate_validation_accepts_client_or_empty_and_rejects_stale() {
    let dir = std::env::temp_dir().join(format!("dekan_test_cand_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir); // ignore-ok: test temp dir
    let lock_path = dir.join("lockfile");
    let snap = vec![dekan_platform::process::ProcessEntry {
        pid: 4242,
        name: "LeagueClient.exe".to_owned(),
    }];

    std::fs::write(&lock_path, "LeagueClient:4242:1234:tok:https").unwrap();
    assert!(discovery::is_lockfile_candidate(&lock_path, Some(&snap)));

    std::fs::write(&lock_path, "LeagueClient:9999:1234:tok:https").unwrap();
    assert!(!discovery::is_lockfile_candidate(&lock_path, Some(&snap)));

    std::fs::write(&lock_path, "").unwrap();
    assert!(discovery::is_lockfile_candidate(&lock_path, Some(&snap)));

    std::fs::write(&lock_path, "LeagueClient:9999:1234:tok:https").unwrap();
    assert!(discovery::is_lockfile_candidate(&lock_path, None));

    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: test temp dir teardown
}

#[test]
fn test_lockfile_folders_deduplicates_existing_directories() {
    let dir = std::env::temp_dir().join(format!("dekan_test_folders_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir); // ignore-ok: test temp dir
    let explicit = dir.join("lockfile");
    let folders = lockfile_folders(Some(&explicit), Some(&dir));
    let count = folders.iter().filter(|f| f == &&dir).count();
    assert_eq!(count, 1);
    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: test temp dir teardown
}
