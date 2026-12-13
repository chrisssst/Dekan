use super::recovery::{applied_json_path, clear_recovery_state, scan_unrestored};
use super::*;
use crate::build::wadalign::patch::WadAlignPatch;
use crate::build::wadalign::plan::Placement;
use dekan_wad::align::{align_zstd_chunk, slots_from_wad};
use dekan_wad::writer::Payload;
use dekan_wad::{WadFile, WadWriter, WriterEntry};
use std::sync::Arc;

static PATCH_SEQUENCE: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn one_patch_at_a_time() -> std::sync::MutexGuard<'static, ()> {
    PATCH_SEQUENCE
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn temp_wad(bytes: &[u8]) -> PathBuf {
    let name = format!(
        "dekan-wadalign-{}-{}.wad.client",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    );
    let path = std::env::temp_dir().join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn one_zstd_wad(payload: &[u8]) -> (PathBuf, u64) {
    let frame = zstd::bulk::compress(payload, 3).unwrap();
    let hash = 0xA1B2_C3D4_E5F6_0789u64;
    let mut writer = WadWriter::default();
    writer.insert(
        hash,
        WriterEntry {
            kind: 3,
            subchunk_count: 0,
            first_subchunk: 0,
            uncompressed_size: payload.len() as u64,
            checksum: dekan_wad::hash::content_checksum(&frame),
            payload: Payload::Memory(Arc::from(frame)),
        },
    );
    let bytes = writer.to_bytes().unwrap();
    (temp_wad(&bytes), hash)
}

#[test]
fn apply_then_restore_round_trips_a_slot_in_place() {
    let _sequence = one_patch_at_a_time();
    let original_payload: Vec<u8> = (0..5000u32)
        .map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8)
        .collect();
    let (wad_path, hash) = one_zstd_wad(&original_payload);

    let (data_offset, csz, usz, checksum) = {
        let wad = WadFile::open(&wad_path).unwrap();
        let slot = slots_from_wad(&wad)
            .into_iter()
            .find(|s| s.path_hash == hash)
            .unwrap();
        (
            slot.data_offset,
            slot.spec.csz,
            slot.spec.usz,
            slot.spec.checksum,
        )
    };

    let new_mod = vec![0x5Au8; 1000];
    let chunk = align_zstd_chunk(&new_mod, csz, usz, checksum).unwrap();
    let placement = Placement {
        wad_path: wad_path.clone(),
        data_offset,
        checksum,
        chunk,
    };
    let built = build_wad_patches(vec![placement]).unwrap();
    let mut patch = WadAlignPatch {
        key: 0x1001,
        ..WadAlignPatch::default()
    };
    for (p, slots) in built {
        patch.wads.insert(p, slots);
    }

    let game_dir = wad_path.parent().unwrap().to_path_buf();
    assert_eq!(apply(&game_dir, &patch).unwrap(), 1);

    {
        let wad = WadFile::open(&wad_path).unwrap();
        let entry = wad.entry(hash).unwrap();
        assert_eq!(entry.checksum, checksum, "TOC checksum must be unchanged");
        assert_eq!(entry.compressed_size, csz, "slot size must be unchanged");
        let raw = wad.read_raw(entry).unwrap();
        assert_eq!(
            zstd::decode_all(&raw[..]).unwrap(),
            new_mod,
            "game reads the mod"
        );
    }

    assert_eq!(restore(&game_dir, &patch).unwrap(), 1);
    {
        let wad = WadFile::open(&wad_path).unwrap();
        let entry = wad.entry(hash).unwrap();
        let raw = wad.read_raw(entry).unwrap();
        assert_eq!(
            zstd::decode_all(&raw[..]).unwrap(),
            original_payload,
            "original restored"
        );
    }
    let _ = std::fs::remove_file(&wad_path); // ignore-ok: test temp cleanup, failure is harmless
}

#[test]
fn scan_unrestored_no_state_file_returns_empty() {
    let _sequence = one_patch_at_a_time();
    if let Some(p) = applied_json_path() {
        let _ = std::fs::remove_file(p); // ignore-ok: test temp cleanup, failure is harmless
    }
    assert!(scan_unrestored(std::path::Path::new("/nonexistent")).is_empty());
}

#[test]
fn recovery_tests_never_use_the_installed_user_profile() {
    let state = applied_json_path().expect("test state path");
    assert!(state.starts_with(std::env::temp_dir()));
    assert!(
        state
            .parent()
            .expect("parent")
            .file_name()
            .expect("name")
            .to_string_lossy()
            .starts_with("dekan-wadalign-tests-")
    );
}

#[test]
fn a_slot_that_already_holds_a_patch_is_never_saved_as_the_original() {
    let _sequence = one_patch_at_a_time();
    let original_payload: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
    let (wad_path, hash) = one_zstd_wad(&original_payload);
    let (data_offset, csz, usz, checksum) = {
        let wad = WadFile::open(&wad_path).expect("open");
        let slot = slots_from_wad(&wad)
            .into_iter()
            .find(|s| s.path_hash == hash)
            .expect("slot");
        (
            slot.data_offset,
            slot.spec.csz,
            slot.spec.usz,
            slot.spec.checksum,
        )
    };
    let chunk = align_zstd_chunk(&vec![0x11u8; 900], csz, usz, checksum).expect("align");
    let built = build_wad_patches(vec![Placement {
        wad_path: wad_path.clone(),
        data_offset,
        checksum,
        chunk: chunk.clone(),
    }])
    .expect("first build");
    let mut patch = WadAlignPatch {
        key: 0x1002,
        ..WadAlignPatch::default()
    };
    for (p, slots) in built {
        patch.wads.insert(p, slots);
    }
    let game_dir = wad_path.parent().expect("parent").to_path_buf();
    assert_eq!(apply(&game_dir, &patch).expect("apply"), 1);

    let second = build_wad_patches(vec![Placement {
        wad_path: wad_path.clone(),
        data_offset,
        checksum,
        chunk,
    }]);
    let error = second.expect_err("a patched slot must not be saved as an original");
    let text = error.to_string();
    assert!(text.contains("already holds a Dekan patch"), "got: {text}");
    assert!(
        text.contains("repair"),
        "the message tells the user how to recover"
    );

    assert_eq!(restore(&game_dir, &patch).expect("restore"), 1);
    let _ = std::fs::remove_file(&wad_path); // ignore-ok: test temp cleanup, failure is harmless
}

#[test]
fn global_is_written_first_and_champion_wads_last() {
    let mut patch = WadAlignPatch {
        key: 0x1003,
        ..WadAlignPatch::default()
    };
    for wad in [
        "Champions/Ahri.wad.client",
        "DATA/FINAL/Global.wad.client",
        "Maps/Shipping/Map11.wad.client",
    ] {
        patch.wads.insert(PathBuf::from(wad), Vec::new());
    }
    let order: Vec<String> = write_order(&patch)
        .into_iter()
        .map(|(wad, _)| wad.to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        order,
        vec![
            "DATA/FINAL/Global.wad.client".to_string(),
            "Maps/Shipping/Map11.wad.client".to_string(),
            "Champions/Ahri.wad.client".to_string(),
        ]
    );
}

#[test]
fn a_patch_a_newer_one_replaced_is_not_undone() {
    let _sequence = one_patch_at_a_time();
    let payload: Vec<u8> = (0..4000u32).map(|i| (i % 251) as u8).collect();
    let (wad_path, hash) = one_zstd_wad(&payload);
    let (data_offset, csz, usz, checksum) = {
        let wad = WadFile::open(&wad_path).unwrap();
        let slot = slots_from_wad(&wad)
            .into_iter()
            .find(|s| s.path_hash == hash)
            .unwrap();
        (
            slot.data_offset,
            slot.spec.csz,
            slot.spec.usz,
            slot.spec.checksum,
        )
    };
    let chunk = align_zstd_chunk(&vec![0x5Au8; 1000], csz, usz, checksum).unwrap();
    let placement = Placement {
        wad_path: wad_path.clone(),
        data_offset,
        checksum,
        chunk,
    };
    let mut patch = WadAlignPatch {
        key: 0xAAAA,
        ..WadAlignPatch::default()
    };
    for (p, slots) in build_wad_patches(vec![placement]).unwrap() {
        patch.wads.insert(p, slots);
    }
    let game_dir = wad_path.parent().unwrap().to_path_buf();
    assert_eq!(apply(&game_dir, &patch).unwrap(), 1);

    let newer = WadAlignPatch {
        key: 0xBBBB,
        ..WadAlignPatch::default()
    };
    apply(&game_dir, &newer).unwrap();

    assert_eq!(
        restore(&game_dir, &patch).unwrap(),
        0,
        "a patch the game's files no longer hold must never be undone"
    );
    restore(&game_dir, &newer).unwrap();
    let _ = std::fs::remove_file(&wad_path); // ignore-ok: test temp file, failure is harmless
}

#[test]
fn a_slot_the_recovery_pack_cannot_account_for_keeps_the_state_file() {
    let payload: Vec<u8> = (0..4500u32).map(|i| (i % 241) as u8).collect();
    let (wad_path, hash) = one_zstd_wad(&payload);
    let (data_offset, csz, usz, checksum) = {
        let wad = WadFile::open(&wad_path).expect("open");
        let slot = slots_from_wad(&wad)
            .into_iter()
            .find(|s| s.path_hash == hash)
            .expect("slot");
        (
            slot.data_offset,
            slot.spec.csz,
            slot.spec.usz,
            slot.spec.checksum,
        )
    };
    let chunk = align_zstd_chunk(&vec![0x7Eu8; 900], csz, usz, checksum).expect("align");

    let json_p = applied_json_path().expect("state path");
    let pack_p = json_p.with_file_name("wadalign_originals.pack");
    let game_dir = wad_path.parent().expect("parent").to_path_buf();

    let original = {
        let mut file = std::fs::File::open(&wad_path).expect("open wad");
        file.seek(SeekFrom::Start(data_offset)).expect("seek");
        let mut buf = vec![0u8; chunk.len()];
        file.read_exact(&mut buf).expect("read original");
        buf
    };

    let unmatched = xxh3_64(&chunk) ^ 1;
    let manifest = serde_json::json!([{
        "wad": wad_path.to_string_lossy(),
        "slots": [{
            "offset": data_offset,
            "len": chunk.len(),
            "pack_at": 0,
            "checksum": unmatched,
        }],
    }]);

    {
        let _serialized = hold_patch_lock();
        std::fs::create_dir_all(json_p.parent().expect("state dir")).expect("create state dir");
        std::fs::write(&pack_p, &original).expect("write pack");
        std::fs::write(&json_p, serde_json::to_vec(&manifest).expect("encode"))
            .expect("write json");
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .open(&wad_path)
            .expect("open wad to patch");
        file.seek(SeekFrom::Start(data_offset)).expect("seek");
        file.write_all(&chunk).expect("write patch");
        file.flush().expect("flush");
    }

    assert_eq!(
        restore_from_disk(&game_dir).expect("restore from disk"),
        0,
        "a slot whose bytes the pack cannot account for is never rewritten"
    );
    assert!(
        json_p.exists(),
        "the recovery state must survive an unaccounted slot so the next run can try again"
    );
    assert!(
        pack_p.exists(),
        "the original bytes must survive an unaccounted slot"
    );

    clear_recovery_state();
    let _ = std::fs::remove_file(&wad_path); // ignore-ok: test temp file, failure is harmless
}

#[test]
fn an_empty_restore_never_erases_the_manifest_of_a_patch_still_on_disk() {
    let _sequence = one_patch_at_a_time();
    let Some(state) = applied_json_path() else {
        return;
    };
    if let Some(dir) = state.parent() {
        std::fs::create_dir_all(dir).expect("state dir");
    }
    let kept = serde_json::json!([{
        "wad": "D:/Game/DATA/FINAL/Global.wad.client",
        "slots": [{ "offset": 4096u64, "len": 8u64, "pack_at": 0u64, "checksum": 1u64 }]
    }]);
    std::fs::write(&state, serde_json::to_vec(&kept).expect("json")).expect("write");
    let nothing = WadAlignPatch::default();
    assert_eq!(
        restore(std::path::Path::new("D:/Game"), &nothing).expect("restore"),
        0
    );
    assert!(
        state.exists(),
        "a restore that undid nothing must leave the earlier patch its way back"
    );
    let _ = std::fs::remove_file(&state); // ignore-ok: test cleanup
}
