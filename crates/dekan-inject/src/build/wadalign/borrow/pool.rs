use crate::build::wadalign::host_index::HostIndex;
use dekan_wad::CompressionType;
use dekan_wad::align::SlotSpec;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

const GLOBAL_WAD: &str = "global.wad.client";

#[must_use]
pub fn is_global_wad(wad: &Path) -> bool {
    wad.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.to_ascii_lowercase() == GLOBAL_WAD)
}

#[derive(Debug, Clone)]
pub struct BorrowSlot {
    pub wad_path: PathBuf,
    pub path_hash: u64,
    pub path: Option<String>,
    pub data_offset: u64,
    pub spec: SlotSpec,
}

#[derive(Debug)]
pub struct HostNeed<'a> {
    pub wad: Option<&'a Path>,
    pub payload_len: usize,
    pub prefer_ext: Option<&'a str>,
}

impl BorrowSlot {
    fn extension(&self) -> Option<&str> {
        self.path
            .as_deref()
            .and_then(|path| path.rsplit_once('.'))
            .map(|(_, ext)| ext)
    }

    fn can_host(&self, need: &HostNeed<'_>) -> bool {
        if let Some(wad) = need.wad {
            if self.wad_path != wad {
                return false;
            }
        }
        self.spec.can_host_zstd(need.payload_len)
    }
}

#[derive(Debug, Default, Clone)]
pub struct CandidatePool {
    slots: Vec<BorrowSlot>,
}

pub const UNLOADED_DONOR_PATHS: [&str; 40] = [
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_MasterYi_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Vladimir_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Ornn_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Bard_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Draven_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_AurelionSol_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_TwistedFate_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_TahmKench_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_LeeSin_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Caitlyn_2048.tex",
    "ASSETS/Maps/Particles/TFT/Booms/UnboundLeblanc_Coven/PetStyleTwoLeblanc_Coven_Boom_AlterEgo.skn",
    "ASSETS/Maps/Particles/TFT/Booms/Chibi_Leesin_DragonFist/PetChibiLeeSin_DragonFist_Boom_ANM2.skn",
    "ASSETS/Maps/Particles/TFT/Zooms/Portal2_Worlds2025/TFT_Portal2_Worlds2025_Yunara_Ani_ZoomArrive.skn",
    "ASSETS/Loot/Companions/Ghosty/Loot_Ghosty_Sentinel_Sentinel1_Tier1.tex",
    "ASSETS/Loot/Companions/Buglet/Loot_Buglet_Sentinel_Sentinel1_Tier1.tex",
    "ASSETS/Loot/Companions/Gargoyle/Loot_Gargoyle_Sentinel_Sentinel1_Tier1.tex",
    "ASSETS/Loot/Companions/SGPig/Loot_SGPig_Lovestruck_Tier3.tex",
    "ASSETS/Loot/Companions/SGPig/Loot_SGPig_Firecracker_Tier3.tex",
    "ASSETS/Loot/Companions/SGPig/Loot_SGPig_Fuwa_Tier3.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Urf_2048.tex",
    "ASSETS/UX/TFT/Mograph/Playbooks/Champions/Legend_FullScreen_Pengu_2048.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ChibiOfficeAatrox/Chibi_Salaryman_Aatrox-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/PenguBirthday/Rotational_Shop_Mythic_Chibi_PenguBirthday_Mobile.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/Portal2026Worlds/Mythic_Portal_T1-Worlds-2026-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/PortalIreliasUnfoldingTales/Mythic_Portal_IreliasUnfoldingTales-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ChibiShyvannaImmortalJourney/Chibi_Immortal-Journey-Shyvana-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomTangerineBurst/MythicStore_TangerineBurst_Boom.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ChibiHighNoonAshe/Chibi_HighNoonAshe-1x-Mobile.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/PortalBattleBoss/Portal_BattleBoss_PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/Set5HarmonyArena/MythicStore_RealmOfHarmony_Arena.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomViCeaseAndDesist/MythicStore_CeaseAndDesist_BaseVi_Tier1.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomGetJinxed/MythicStore_MegaDeathRocket_BaseJinx.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ArenaShimmerstone/MythicStore_ShimmerstoneFields_Arena.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ArenaPrancieRetreat/MythicStore_PranciesRetreat_Arena.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomT1HerosEntrance/Mythic_Boom_T1_Galio_Boom-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomMorganaSoulShackles/MythicStore_SoulShackles_BaseMorgana.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomUnboundSpiritBlossomAphelios/Mythic_Boom_Unbound_SpiritBlossom-Aphelios-2x-PC.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomArcaneVi/MythicStore_CeaseAndDesist_Arcane_Vi.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/BoomSeismicShard/MythicStore_SeismicShard_BaseMalphite.tex",
    "ASSETS/UX/TFT/RotationalShop/Content/ArenaCelebrationTomorrow/MythicStore_CelebrationOfTomorrow_Arena.tex",
];

#[must_use]
pub fn unloaded_donors() -> HashMap<u64, String> {
    UNLOADED_DONOR_PATHS
        .iter()
        .map(|path| (dekan_wad::hash::wad_path_hash(path), (*path).to_string()))
        .collect()
}

impl CandidatePool {
    pub fn from_index(
        hosts: &HostIndex,
        paths: &HashMap<u64, String>,
        donors: &HashMap<u64, String>,
    ) -> Self {
        let mut slots = Vec::new();
        for host_slots in hosts.values() {
            for slot in host_slots {
                if slot.shared || !is_global_wad(slot.wad_path.as_path()) {
                    continue;
                }
                let Some(donor_path) = donors.get(&slot.path_hash) else {
                    continue;
                };
                if slot.spec.kind != CompressionType::Zstd {
                    continue;
                }
                slots.push(BorrowSlot {
                    wad_path: slot.wad_path.clone(),
                    path_hash: slot.path_hash,
                    path: Some(paths.get(&slot.path_hash).unwrap_or(donor_path).clone()),
                    data_offset: slot.data_offset,
                    spec: slot.spec,
                });
            }
        }
        slots.sort_by_key(|s| (s.spec.usz, s.spec.csz, s.path_hash, s.data_offset));
        Self { slots }
    }

    pub fn exclude_hashes(&mut self, hashes: &HashSet<u64>) {
        self.slots.retain(|s| !hashes.contains(&s.path_hash));
    }

    pub fn exclude_slots(&mut self, used: &HashSet<(PathBuf, u64)>) {
        self.slots
            .retain(|s| !used.contains(&(s.wad_path.clone(), s.data_offset)));
    }

    pub fn len(&self) -> usize {
        self.slots.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slots.is_empty()
    }

    pub fn release(&mut self, slot: BorrowSlot) {
        let key = (
            slot.spec.usz,
            slot.spec.csz,
            slot.path_hash,
            slot.data_offset,
        );
        let at = self
            .slots
            .partition_point(|s| (s.spec.usz, s.spec.csz, s.path_hash, s.data_offset) < key);
        self.slots.insert(at, slot);
    }

    pub fn take_fitting(&mut self, min_usz: usize, min_csz: usize) -> Option<BorrowSlot> {
        let index = self.slots.iter().position(|slot| {
            slot.spec.kind == CompressionType::Zstd
                && slot.spec.usz >= min_usz
                && slot.spec.csz >= min_csz
        })?;
        Some(self.slots.remove(index))
    }

    pub fn take_host(&mut self, need: &HostNeed<'_>) -> Option<BorrowSlot> {
        if let Some(ext) = need.prefer_ext {
            if let Some(index) = self
                .slots
                .iter()
                .position(|s| s.can_host(need) && s.extension() == Some(ext))
            {
                return Some(self.slots.remove(index));
            }
        }
        let index = self.slots.iter().position(|s| s.can_host(need))?;
        Some(self.slots.remove(index))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::build::wadalign::host_index::HostSlot;

    fn spec(csz: usize, usz: usize, kind: CompressionType) -> SlotSpec {
        SlotSpec {
            csz,
            usz,
            checksum: 0,
            kind,
        }
    }

    fn host(path_hash: u64, shared: bool, spec: SlotSpec) -> HostSlot {
        HostSlot {
            wad_path: PathBuf::from("Global.wad.client"),
            path_hash,
            data_offset: path_hash,
            spec,
            shared,
        }
    }

    fn allow(hashes: &[u64]) -> HashMap<u64, String> {
        hashes
            .iter()
            .map(|h| (*h, format!("data/donor_{h}.tex")))
            .collect()
    }

    fn index(slots: Vec<HostSlot>) -> HostIndex {
        let mut index = HostIndex::new();
        index.insert("Global".to_string(), slots);
        index
    }

    #[test]
    fn a_slot_outside_the_donor_list_never_enters_the_pool() {
        let slots = vec![host(1, false, spec(4096, 65536, CompressionType::Zstd))];
        let pool = CandidatePool::from_index(&index(slots), &HashMap::new(), &HashMap::new());
        assert!(
            pool.is_empty(),
            "with no proven-unloaded donor the pool must stay closed"
        );
        assert_eq!(
            unloaded_donors().len(),
            UNLOADED_DONOR_PATHS.len(),
            "only the curated unloaded assets may ever lend a slot"
        );
    }

    #[test]
    fn pool_excludes_shared_slots_and_keeps_pathless_ones() {
        let slots = vec![
            host(1, false, spec(4096, 65536, CompressionType::Zstd)),
            host(2, true, spec(4096, 65536, CompressionType::Zstd)),
            host(3, false, spec(4096, 65536, CompressionType::Zstd)),
        ];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/a.tex".to_string());
        paths.insert(2u64, "data/b.tex".to_string());
        let pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        assert_eq!(pool.len(), 2);
    }

    fn need(payload_len: usize, prefer_ext: Option<&str>) -> HostNeed<'_> {
        HostNeed {
            wad: None,
            payload_len,
            prefer_ext,
        }
    }

    #[test]
    fn take_host_prefers_extension_then_smallest() {
        let slots = vec![
            host(1, false, spec(8192, 262144, CompressionType::Zstd)),
            host(2, false, spec(4096, 262144, CompressionType::Zstd)),
        ];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/model.dds".to_string());
        paths.insert(2u64, "data/other.bin".to_string());
        let mut pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        let picked = pool.take_host(&need(1024, Some("dds"))).expect("dds host");
        assert_eq!(picked.path.as_deref(), Some("data/model.dds"));
        assert_eq!(pool.len(), 1);
    }

    #[test]
    fn take_host_returns_none_when_nothing_fits() {
        let slots = vec![host(1, false, spec(64, 128, CompressionType::Zstd))];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/a.tex".to_string());
        let mut pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        assert!(pool.take_host(&need(1_000_000, None)).is_none());
    }

    #[test]
    fn released_slot_is_offered_again() {
        let slots = vec![host(1, false, spec(4096, 262144, CompressionType::Zstd))];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/a.tex".to_string());
        let mut pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        let taken = pool.take_host(&need(1024, None)).expect("host");
        assert!(pool.is_empty());
        pool.release(taken);
        assert_eq!(pool.len(), 1);
        assert!(pool.take_host(&need(1024, None)).is_some());
    }

    #[test]
    fn excluded_hashes_and_slots_never_lend() {
        let slots = vec![
            host(1, false, spec(4096, 262144, CompressionType::Zstd)),
            host(2, false, spec(4096, 262144, CompressionType::Zstd)),
        ];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/a.tex".to_string());
        paths.insert(2u64, "data/b.tex".to_string());
        let mut pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        let mut hashes = HashSet::new();
        hashes.insert(1u64);
        pool.exclude_hashes(&hashes);
        let mut used = HashSet::new();
        used.insert((PathBuf::from("Global.wad.client"), 2u64));
        pool.exclude_slots(&used);
        assert!(pool.is_empty());
    }

    #[test]
    fn take_host_honours_the_wanted_wad() {
        let slots = vec![host(1, false, spec(4096, 262144, CompressionType::Zstd))];
        let mut paths = HashMap::new();
        paths.insert(1u64, "data/a.tex".to_string());
        let mut pool = CandidatePool::from_index(&index(slots), &paths, &allow(&[1, 2, 3]));
        let other = PathBuf::from("Other.wad.client");
        assert!(
            pool.take_host(&HostNeed {
                wad: Some(&other),
                payload_len: 1024,
                prefer_ext: None,
            })
            .is_none()
        );
        let same = PathBuf::from("Global.wad.client");
        assert!(
            pool.take_host(&HostNeed {
                wad: Some(&same),
                payload_len: 1024,
                prefer_ext: None,
            })
            .is_some()
        );
    }

    #[test]
    #[ignore = "reads the installed game; set DEKAN_GAME_DIR"]
    fn global_donor_slots_exist_in_the_installed_game() {
        let Ok(game_dir) = std::env::var("DEKAN_GAME_DIR") else {
            panic!("set DEKAN_GAME_DIR to the League of Legends folder");
        };
        let wad = std::path::Path::new(&game_dir)
            .join("Game")
            .join("DATA")
            .join("FINAL")
            .join("Global.wad.client");
        let file = dekan_wad::WadFile::open_toc_only(&wad).expect("open Global.wad.client");
        let mut offsets: HashMap<usize, usize> = HashMap::new();
        for entry in file.toc() {
            *offsets.entry(entry.offset).or_default() += 1;
        }
        let by_hash: HashMap<u64, &dekan_wad::wad::WadEntry> =
            file.toc().map(|e| (e.path_hash, e)).collect();
        let mut present = 0usize;
        for path in UNLOADED_DONOR_PATHS {
            let hash = dekan_wad::hash::wad_path_hash(path);
            match by_hash.get(&hash) {
                Some(e) => {
                    present += 1;
                    println!(
                        "PRESENT {hash:016x} kind={:?} usz={} csz={} subchunks={} shared={} {path}",
                        e.compression,
                        e.uncompressed_size,
                        e.compressed_size,
                        e.subchunk_count,
                        offsets.get(&e.offset).copied().unwrap_or(0) > 1,
                    );
                }
                None => println!("ABSENT  {hash:016x} {path}"),
            }
        }
        println!(
            "donors present {present}/{} in {}",
            UNLOADED_DONOR_PATHS.len(),
            wad.display()
        );
    }
}
