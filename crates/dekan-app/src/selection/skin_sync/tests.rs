use super::download::{
    DOWNLOAD_PROBE_MIN_FILES, DOWNLOAD_PROBE_WORKERS, DOWNLOAD_SAMPLE_FILES, DOWNLOAD_SAMPLE_S,
    DOWNLOAD_WORKERS, DownloadConcurrency,
};
use super::manifest::{compute_blob_sha, parse_manifest};
use super::*;
use std::io::{Cursor, Read, Write};
use std::time::{Duration, Instant};
use zip::ZipArchive;
use zip::write::SimpleFileOptions;

#[test]
fn test_sync_is_off_unless_a_repository_is_named() {
    for off in [
        None,
        Some(""),
        Some("1"),
        Some("true"),
        Some("owner"),
        Some("/repo"),
    ] {
        assert!(SkinSyncConfig::from_env_value(off).is_none(), "{off:?}");
    }
    for bad in [
        "../repo",
        "owner/..",
        "own er/repo",
        "owner/re/po",
        "owner/repo?x=1",
    ] {
        assert!(SkinSyncConfig::from_env_value(Some(bad)).is_none(), "{bad}");
    }
    let config = SkinSyncConfig::from_env_value(Some(" someone/skin-library ")).expect("valid");
    assert_eq!(
        config.api_base,
        "https://api.github.com/repos/someone/skin-library"
    );
    assert_eq!(
        config.zip_url,
        "https://github.com/someone/skin-library/archive/refs/heads/main.zip"
    );
    assert_eq!(
        config.manifest_url,
        "https://raw.githubusercontent.com/someone/skin-library/manifest/manifest.json"
    );
}

fn temp_test_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("dekan_test_skins_{name}_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir); // ignore-ok: best effort test cleanup
    let _ = std::fs::create_dir_all(&dir); // ignore-ok: test setup
    dir
}

#[test]
fn test_dir_has_skins_detects_numeric_folders() {
    let temp = temp_test_dir("numeric");
    assert!(!dir_has_skins(&temp));

    std::fs::write(temp.join(".skin_version"), "abc123").unwrap();
    assert!(!dir_has_skins(&temp));

    std::fs::create_dir(temp.join("238")).unwrap();
    assert!(dir_has_skins(&temp));

    let _ = std::fs::remove_dir_all(&temp); // ignore-ok: cleanup
}

#[test]
fn test_local_sha_roundtrip() {
    let temp = temp_test_dir("sha");
    assert_eq!(get_local_sha(&temp), None);

    save_local_sha(&temp, "deadbeef12345678").unwrap();
    assert_eq!(get_local_sha(&temp), Some("deadbeef12345678".to_string()));

    let _ = std::fs::remove_dir_all(&temp); // ignore-ok: cleanup
}

#[test]
fn test_safe_extraction_strips_repo_prefix() {
    let temp = temp_test_dir("extract");
    let zip_path = temp.join("test_skins.zip");

    {
        let file = std::fs::File::create(&zip_path).unwrap();
        let mut zip = zip::ZipWriter::new(file);
        let options = SimpleFileOptions::default();

        zip.start_file("skin-library-main/skins/238/238001/238001.fantome", options)
            .unwrap();
        zip.write_all(b"mock_skin_content").unwrap();

        zip.finish().unwrap();
    }

    let zip_bytes = std::fs::read(&zip_path).unwrap();
    let cursor = Cursor::new(zip_bytes);
    let mut archive = ZipArchive::new(cursor).unwrap();
    let target_dir = temp.join("library");
    std::fs::create_dir_all(&target_dir).unwrap();

    let _limits = check_extract_limits_stub();
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).unwrap();
        let raw_name = entry.name().unwrap().into_owned();
        if let Some(idx) = raw_name.find("/skins/") {
            let rel = &raw_name[idx + "/skins/".len()..];
            let validated = validate_archive_path(Path::new(rel)).unwrap();
            let dest = target_dir.join(&validated);
            let mut buf = Vec::new();
            entry.read_to_end(&mut buf).unwrap();
            atomic_write(&dest, &buf, false).unwrap();
        }
    }

    let extracted_file = target_dir.join("238").join("238001").join("238001.fantome");
    assert!(extracted_file.is_file());
    assert_eq!(std::fs::read(extracted_file).unwrap(), b"mock_skin_content");

    let _ = std::fs::remove_dir_all(&temp); // ignore-ok: cleanup
}

#[test]
fn test_manifest_parsing_and_blob_sha_verification() {
    let sha = "a".repeat(40);
    let valid = serde_json::json!({
        "version": 1,
        "commit": "0123456789abcdef",
        "files": [
            ["skins/238/238001/238001.fantome", sha, 17],
            ["README.md", "b".repeat(40), 10]
        ]
    });
    let parsed = parse_manifest(&valid, Some("\"etag1\"".into())).expect("valid manifest");
    assert_eq!(parsed.files.len(), 1);
    assert_eq!(parsed.commit.as_deref(), Some("0123456789abcdef"));

    let empty = serde_json::json!({
        "version": 1,
        "commit": "abc",
        "files": [["classic/a.bin", "b".repeat(40), 10]]
    });
    assert!(parse_manifest(&empty, None).is_none());

    let temp = temp_test_dir("blobsha");
    let file = temp.join("hello.txt");
    std::fs::write(&file, b"hello world\n").unwrap();
    let digest = compute_blob_sha(&file).unwrap();
    assert_eq!(digest, "3b18e512dba79e4c8300dd08aeb37f8e728b8dad");
    let _ = std::fs::remove_dir_all(&temp); // ignore-ok: cleanup
}

#[test]
fn test_adaptive_download_concurrency_probes_and_reverts_like_rose() {
    let start = Instant::now();
    let mut ctrl = DownloadConcurrency::new(DOWNLOAD_WORKERS, DOWNLOAD_PROBE_MIN_FILES, start);
    assert_eq!(ctrl.limit, DOWNLOAD_WORKERS);
    assert!(ctrl.enabled);

    let t1 = start + Duration::from_secs_f64(DOWNLOAD_SAMPLE_S + 0.1);
    ctrl.observe(t1, 510_000, DOWNLOAD_SAMPLE_FILES, false, 96);
    assert_eq!(ctrl.limit, DOWNLOAD_PROBE_WORKERS);

    let t2 = t1 + Duration::from_secs_f64(DOWNLOAD_SAMPLE_S + 0.1);
    ctrl.observe(t2, 800_000, DOWNLOAD_SAMPLE_FILES, false, 64);
    assert_eq!(ctrl.limit, DOWNLOAD_PROBE_WORKERS);

    let t3 = t2 + Duration::from_secs_f64(DOWNLOAD_SAMPLE_S + 0.1);
    ctrl.observe(t3, 400_000, DOWNLOAD_SAMPLE_FILES, false, 32);
    assert_eq!(ctrl.limit, DOWNLOAD_WORKERS);
    assert!(!ctrl.enabled);

    let mut on_err = DownloadConcurrency::new(DOWNLOAD_WORKERS, DOWNLOAD_PROBE_MIN_FILES, start);
    on_err.observe(t1, 510_000, DOWNLOAD_SAMPLE_FILES, false, 96);
    assert_eq!(on_err.limit, DOWNLOAD_PROBE_WORKERS);
    on_err.observe(t1 + Duration::from_millis(100), 0, 1, true, 95);
    assert_eq!(on_err.limit, DOWNLOAD_WORKERS);
    assert!(!on_err.enabled);
}

#[test]
fn test_plan_and_finish_sync_retire_only_unmodified_obsolete_files() {
    let temp = temp_test_dir("retire");
    let skin_dir = temp.join("238").join("238001");
    std::fs::create_dir_all(&skin_dir).unwrap();
    let kept = skin_dir.join("238001.fantome");
    let obsolete = temp.join("238").join("238002").join("238002.fantome");
    let user_mod = temp.join("238").join("238003").join("238003.fantome");
    std::fs::create_dir_all(obsolete.parent().unwrap()).unwrap();
    std::fs::create_dir_all(user_mod.parent().unwrap()).unwrap();
    std::fs::write(&kept, b"kept").unwrap();
    std::fs::write(&obsolete, b"old").unwrap();
    std::fs::write(&user_mod, b"user-edited").unwrap();

    let kept_sha = compute_blob_sha(&kept).unwrap();
    let obs_sha = compute_blob_sha(&obsolete).unwrap();
    let mut state = SyncState {
        files: BTreeMap::from([
            (
                "skins/238/238001/238001.fantome".to_owned(),
                FileRecord(kept_sha.clone(), 4, 1),
            ),
            (
                "skins/238/238002/238002.fantome".to_owned(),
                FileRecord(obs_sha, 3, 1),
            ),
            (
                "skins/238/238003/238003.fantome".to_owned(),
                FileRecord("0".repeat(40), 11, 1),
            ),
        ]),
        ..Default::default()
    };

    let manifest = Manifest {
        commit: Some("abc".into()),
        files: BTreeMap::from([("skins/238/238001/238001.fantome".to_owned(), (kept_sha, 4))]),
        etag: None,
        source: "manifest",
    };

    let scan = scan_disk(&temp);
    let todo = plan_downloads(&temp, &manifest, &mut state, &scan.files);
    assert!(todo.is_empty());

    let removed = finish_sync(&temp, &manifest, &mut state, scan.empty_dirs);
    assert_eq!(removed, 1);
    assert!(kept.is_file());
    assert!(!obsolete.exists());
    assert!(user_mod.is_file());

    let _ = std::fs::remove_dir_all(&temp); // ignore-ok: cleanup
}
