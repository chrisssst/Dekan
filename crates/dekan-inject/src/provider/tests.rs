use super::*;
use dekan_core::state::InjectionStatus;
use std::path::PathBuf;
use std::time::Duration;

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "dekan_provider_{name}_{}_{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: clear previous test fixture
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn test_mock_provider() {
    let mock = MockProvider::default();
    assert_eq!(mock.name(), "mock");
    let status = mock.check_compatibility(&PathBuf::from("a"), &PathBuf::from("b"));
    assert_eq!(status, ProviderStatus::Ready);
}

#[tokio::test]
async fn test_mock_provider_execute() {
    let mock = MockProvider {
        status_to_return: Some(InjectionStatus::Confirmed),
    };
    let config = PipelineConfig {
        provider_kind: ProviderKind::Mock,
        native_host_exe: None,
        native_dll_path: None,
        native_target: None,
        overlay_config: crate::overlay::OverlayConfig {
            overlay_dir: PathBuf::from("overlay"),
            mods_dir: PathBuf::from("mods"),
            game_dir: PathBuf::from("game"),
        },
        hook_timeout: Duration::from_secs(5),
        build_timeout: Duration::from_secs(5),
        late_budget: Duration::from_secs(5),
    };

    let outcome = mock.execute(&config, &[], 1234).await.expect("execute");
    assert_eq!(outcome.status, InjectionStatus::Confirmed);
}

#[test]
fn test_native_provider_compatibility_missing_binaries() {
    let provider = DekanNativeProvider::new();
    assert_eq!(provider.name(), "dekan-native");
    let status = provider.check_compatibility(
        &PathBuf::from(r"C:\NonExistent\host.exe"),
        &PathBuf::from(r"C:\NonExistent\dll.dll"),
    );
    assert!(matches!(status, ProviderStatus::Unsupported { .. }));
}

#[test]
fn test_native_provider_compatibility_present_binaries() {
    let dir = temp_dir("native_compat");
    let host = dir.join("host.exe");
    let dll = dir.join("dll.dll");
    std::fs::write(&host, b"host").expect("write host");
    std::fs::write(&dll, b"dll").expect("write dll");

    let provider = DekanNativeProvider::new();
    let status = provider.check_compatibility(&host, &dll);
    assert!(matches!(status, ProviderStatus::LaboratoryOnly { .. }));

    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
}

#[tokio::test]
async fn test_native_provider_refuses_fake_confirmed_execution() {
    let provider = DekanNativeProvider::new();
    let config = PipelineConfig {
        provider_kind: ProviderKind::Mock,
        native_host_exe: None,
        native_dll_path: None,
        native_target: None,
        overlay_config: crate::overlay::OverlayConfig {
            overlay_dir: PathBuf::from("overlay"),
            mods_dir: PathBuf::from("mods"),
            game_dir: PathBuf::from("game"),
        },
        hook_timeout: Duration::from_secs(5),
        build_timeout: Duration::from_secs(5),
        late_budget: Duration::from_secs(5),
    };

    let result = provider.execute(&config, &[], 9999).await;
    assert!(result.is_err());
    match result {
        Err(InjectError::Process(msg)) => assert!(msg.contains("NATIVE_GAME_TARGET_MISSING")),
        Err(other) => panic!("Expected InjectError::Process, got {other}"),
        Ok(_) => panic!("Expected error, got Ok outcome"),
    }
}

#[test]
fn selector_falls_back_to_ltk_standalone_when_ltf_unlinked_or_missing_manager() {
    let dir = temp_dir("fallback_standalone");
    std::fs::write(dir.join(STANDALONE_HOST_EXE), b"host").expect("host");
    std::fs::write(dir.join(STANDALONE_DLL_FILE), b"clean standalone dll").expect("dll");

    let ctx = ProviderSelectionContext {
        tools_dirs: vec![dir.clone()],
        game_dir: dir.clone(),
        policy: ProviderPolicy::Auto,
        check_system_standalone: false,
        ltf_linked: false,
        manager_state: Some(crate::ltf::ManagerInstallState::Missing),
    };
    let sel = ProviderSelector::resolve(&ctx);
    let chosen = sel.chosen.expect("standalone fallback chosen");
    assert_eq!(chosen.kind, ProviderKind::LtkStandalone);
    assert!(chosen.capabilities.builds_own_overlay);

    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
}

#[test]
fn selector_rejects_host_locked_standalone_dll() {
    let dir = temp_dir("locked_standalone");
    std::fs::write(dir.join(STANDALONE_HOST_EXE), b"host").expect("host");
    std::fs::write(
        dir.join(STANDALONE_DLL_FILE),
        b"ERROR host verification failed [VRF00000008]",
    )
    .expect("locked dll");

    let ctx = ProviderSelectionContext {
        tools_dirs: vec![dir.clone()],
        game_dir: dir.clone(),
        policy: ProviderPolicy::Force(ProviderKind::LtkStandalone),
        check_system_standalone: false,
        ltf_linked: false,
        manager_state: Some(crate::ltf::ManagerInstallState::Missing),
    };
    let sel = ProviderSelector::resolve(&ctx);
    assert!(sel.chosen.is_none());
    assert!(sel.summary().contains("VRF00000008"));

    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
}

#[test]
fn selector_prefers_ltf_when_linked_and_manager_ready() {
    let dir = temp_dir("prefer_ltf");
    std::fs::write(dir.join(LTF_LAUNCHER_EXE), b"launcher").expect("launcher");
    std::fs::write(dir.join(LTF_BRIDGE_DLL), b"bridge").expect("bridge");
    std::fs::write(dir.join(STANDALONE_HOST_EXE), b"host").expect("host");
    std::fs::write(dir.join(STANDALONE_DLL_FILE), b"dll").expect("dll");

    let ctx = ProviderSelectionContext {
        tools_dirs: vec![dir.clone()],
        game_dir: dir.clone(),
        policy: ProviderPolicy::Auto,
        check_system_standalone: false,
        ltf_linked: true,
        manager_state: Some(crate::ltf::ManagerInstallState::Ready {
            path: dir.join("ltk-manager.exe"),
            version: Some((1, 33, 0)),
        }),
    };
    let sel = ProviderSelector::resolve(&ctx);
    let chosen = sel.chosen.expect("ltf chosen");
    assert_eq!(chosen.kind, ProviderKind::Ltf);
    assert!(!chosen.capabilities.builds_own_overlay);

    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
}

#[test]
fn parse_policy_supports_all_modes() {
    assert_eq!(selector::parse_policy("auto"), ProviderPolicy::Auto);
    assert_eq!(
        selector::parse_policy("ltk-standalone"),
        ProviderPolicy::Force(ProviderKind::LtkStandalone)
    );
    assert_eq!(
        selector::parse_policy("ltf"),
        ProviderPolicy::Force(ProviderKind::Ltf)
    );
    assert_eq!(
        selector::parse_policy("native"),
        ProviderPolicy::Force(ProviderKind::Native)
    );
}

#[test]
fn parse_policy_ondisk() {
    assert_eq!(
        selector::parse_policy("ondisk"),
        ProviderPolicy::Force(ProviderKind::OnDisk)
    );
    assert_eq!(
        selector::parse_policy("on-disk"),
        ProviderPolicy::Force(ProviderKind::OnDisk)
    );
    assert_eq!(
        selector::parse_policy("wadalign"),
        ProviderPolicy::Force(ProviderKind::OnDisk)
    );
}

#[test]
fn on_disk_validate_binaries_ok() {
    let config = PipelineConfig {
        provider_kind: ProviderKind::OnDisk,
        native_host_exe: None,
        native_dll_path: None,
        native_target: None,
        overlay_config: crate::overlay::OverlayConfig {
            overlay_dir: PathBuf::from("overlay"),
            mods_dir: PathBuf::from("mods"),
            game_dir: PathBuf::from("game"),
        },
        hook_timeout: Duration::from_secs(5),
        build_timeout: Duration::from_secs(5),
        late_budget: Duration::from_secs(5),
    };
    assert!(InjectionProvider::OnDisk.validate_binaries(&config).is_ok());
}

#[test]
fn probe_on_disk_missing_dir_is_unavailable() {
    let ctx = ProviderSelectionContext {
        tools_dirs: vec![],
        game_dir: PathBuf::from("/nonexistent/game/dir/wontexist"),
        policy: ProviderPolicy::Force(ProviderKind::OnDisk),
        check_system_standalone: false,
        ltf_linked: false,
        manager_state: None,
    };
    let selection = ProviderSelector::resolve(&ctx);
    assert!(
        selection.chosen.is_none(),
        "should be unavailable when game dir missing"
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn auto_order_on_windows_starts_with_ondisk() {
    let ctx = ProviderSelectionContext {
        tools_dirs: vec![],
        game_dir: PathBuf::from("/nonexistent"),
        policy: ProviderPolicy::Auto,
        check_system_standalone: false,
        ltf_linked: false,
        manager_state: None,
    };
    let selection = ProviderSelector::resolve(&ctx);
    let first_health = selection
        .diagnostics
        .first()
        .expect("at least one diagnostic");
    let first_kind = match first_health {
        ProviderHealth::Ready(d) | ProviderHealth::Degraded { descriptor: d, .. } => d.kind,
        ProviderHealth::Unavailable { kind, .. } => *kind,
    };
    assert_eq!(first_kind, ProviderKind::OnDisk);
}
