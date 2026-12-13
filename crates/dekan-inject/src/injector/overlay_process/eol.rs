use std::path::Path;

use crate::error::InjectError;

pub const HOST_LOCK_MARK: &[u8] = b"host verification failed";
pub const HOST_LOCK_CODE: &str = "VRF00000008";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StandaloneDllReport {
    pub dll_timestamp: Option<u32>,
    pub dll_build_limit: Option<u32>,
    pub game_timestamp: Option<u32>,
    pub refuses_other_hosts: bool,
}

#[must_use]
pub fn dll_refuses_other_hosts(bytes: &[u8]) -> bool {
    bytes
        .windows(HOST_LOCK_MARK.len())
        .any(|window| window == HOST_LOCK_MARK)
        || bytes
            .windows(HOST_LOCK_CODE.len())
            .any(|window| window == HOST_LOCK_CODE.as_bytes())
}

#[must_use]
pub fn pe_timestamp(bytes: &[u8]) -> Option<u32> {
    if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
        return None;
    }
    let pe_offset = u32::from_le_bytes(bytes.get(0x3C..0x40)?.try_into().ok()?) as usize;
    let sig = bytes.get(pe_offset..pe_offset.checked_add(4)?)?;
    if sig != b"PE\0\0" {
        return None;
    }
    let ts_start = pe_offset.checked_add(8)?;
    let ts_end = ts_start.checked_add(4)?;
    Some(u32::from_le_bytes(
        bytes.get(ts_start..ts_end)?.try_into().ok()?,
    ))
}

#[must_use]
pub fn file_pe_timestamp(path: &Path) -> Option<u32> {
    let bytes = std::fs::read(path).ok()?;
    pe_timestamp(&bytes)
}

#[must_use]
pub fn dll_build_limit(bytes: &[u8]) -> Option<u32> {
    const MIN_VALID_UNIX: u32 = 0x5E00_0000;
    const MAX_VALID_UNIX: u32 = 0x7FFF_FFFF;
    let mut i = 0usize;
    while i + 7 <= bytes.len() {
        if bytes[i] == 0x3D && bytes[i + 5] == 0x0F && bytes[i + 6] == 0x86 {
            let candidate =
                u32::from_le_bytes([bytes[i + 1], bytes[i + 2], bytes[i + 3], bytes[i + 4]]);
            if (MIN_VALID_UNIX..=MAX_VALID_UNIX).contains(&candidate) {
                return Some(candidate);
            }
        }
        i += 1;
    }
    None
}

pub fn inspect_standalone_dll(
    dll_path: &Path,
    game_dir: &Path,
) -> Result<StandaloneDllReport, InjectError> {
    let bytes = std::fs::read(dll_path)?;
    let refuses_other_hosts = dll_refuses_other_hosts(&bytes);
    let dll_timestamp = pe_timestamp(&bytes);
    let dll_build_limit = dll_build_limit(&bytes);
    let game_exe = game_dir.join("League of Legends.exe");
    let game_timestamp = file_pe_timestamp(&game_exe);

    if refuses_other_hosts {
        return Err(InjectError::HostRefused {
            code: HOST_LOCK_CODE.to_string(),
        });
    }
    if let (Some(limit), Some(game_ts)) = (dll_build_limit, game_timestamp)
        && game_ts > limit
    {
        return Err(InjectError::DllEolExpired {
            dll_limit: limit,
            game_timestamp: game_ts,
        });
    }

    Ok(StandaloneDllReport {
        dll_timestamp,
        dll_build_limit,
        game_timestamp,
        refuses_other_hosts,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn minimal_pe_with_timestamp(ts: u32) -> Vec<u8> {
        let mut buf = vec![0u8; 0x100];
        buf[0..2].copy_from_slice(b"MZ");
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x88..0x8C].copy_from_slice(&ts.to_le_bytes());
        buf
    }

    #[test]
    fn pe_timestamp_reads_valid_header_and_rejects_short_buffers() {
        assert_eq!(pe_timestamp(b"short"), None);
        assert_eq!(pe_timestamp(&vec![0u8; 0x100]), None);
        let pe = minimal_pe_with_timestamp(0x6AC6_6A91);
        assert_eq!(pe_timestamp(&pe), Some(0x6AC6_6A91));
    }

    #[test]
    fn dll_host_lock_and_build_limit_are_detected() {
        let mut payload = minimal_pe_with_timestamp(0x6AC6_6A91);
        payload.extend_from_slice(&[
            0x3D, 0x91, 0x6A, 0xC6, 0x6A, 0x0F, 0x86, 0x10, 0x00, 0x00, 0x00,
        ]);
        assert!(!dll_refuses_other_hosts(&payload));
        assert_eq!(dll_build_limit(&payload), Some(0x6AC6_6A91));

        payload.extend_from_slice(b"ERROR host verification failed [VRF00000008]");
        assert!(dll_refuses_other_hosts(&payload));
    }

    #[test]
    fn inspect_standalone_dll_rejects_expired_and_host_locked() {
        let dir = std::env::temp_dir().join(format!(
            "dekan_eol_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir); // ignore-ok: clear previous test fixture
        std::fs::create_dir_all(&dir).expect("mkdir");

        let game_exe = dir.join("League of Legends.exe");
        std::fs::write(&game_exe, minimal_pe_with_timestamp(0x6B00_0000)).expect("write game");

        let mut expired = minimal_pe_with_timestamp(0x6A00_0000);
        expired.extend_from_slice(&[0x3D, 0x00, 0x00, 0xF0, 0x6A, 0x0F, 0x86]);
        let dll = dir.join("ltk_patcher_dll.dll");
        std::fs::write(&dll, &expired).expect("write expired dll");
        assert!(matches!(
            inspect_standalone_dll(&dll, &dir),
            Err(InjectError::DllEolExpired { .. })
        ));

        let mut locked = minimal_pe_with_timestamp(0x6B10_0000);
        locked.extend_from_slice(b"host verification failed");
        std::fs::write(&dll, &locked).expect("write locked dll");
        assert!(matches!(
            inspect_standalone_dll(&dll, &dir),
            Err(InjectError::HostRefused { .. })
        ));

        let mut valid = minimal_pe_with_timestamp(0x6B10_0000);
        valid.extend_from_slice(&[0x3D, 0xFF, 0xFF, 0x20, 0x6B, 0x0F, 0x86]);
        std::fs::write(&dll, &valid).expect("write valid dll");
        let report = inspect_standalone_dll(&dll, &dir).expect("valid standalone dll");
        assert_eq!(report.dll_build_limit, Some(0x6B20_FFFF));
        assert!(!report.refuses_other_hosts);

        let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
    }
}
