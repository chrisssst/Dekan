use super::*;

#[test]
fn the_shipped_tools_are_the_native_engine_files_dekan_loads() {
    assert_eq!(
        SHIPPED_TOOLS,
        [
            "dekan_launcher.exe",
            "dekan_bridge.dll",
            "bullet_bridge.dll",
            "bullet_launcher.exe"
        ]
    );
}

#[test]
fn rebuilding_removes_legacy_license_files_and_preserves_user_library() {
    let root = std::env::temp_dir().join(format!("dekan_dist_notices_{}", std::process::id()));
    std::fs::create_dir_all(root.join("licenses")).expect("old license directory");
    std::fs::create_dir_all(root.join("library")).expect("user library");
    std::fs::create_dir_all(root.join("tools")).expect("tools");
    std::fs::write(root.join("LICENSE.txt"), b"old notice").expect("old file");
    std::fs::write(root.join("licenses/Bullet-MIT.txt"), b"old notice").expect("old file");
    std::fs::write(root.join("library/user-mod.fantome"), b"user content").expect("user mod");
    std::fs::write(root.join("tools/tool.exe"), b"tool").expect("tool");
    clean_dist(&root);
    assert!(!root.join("LICENSE.txt").exists());
    assert!(!root.join("licenses").exists());
    assert_eq!(
        std::fs::read(root.join("library/user-mod.fantome")).expect("preserved mod"),
        b"user content"
    );
    assert!(root.join("tools/tool.exe").exists());
    let _ = std::fs::remove_dir_all(root); // ignore-ok: temporary distribution fixture cleanup
}
