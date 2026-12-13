use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use dekan_core::mods::{
    ModCategory, ModRoot, ModSelection, ModSelectionView, ModSource, scan_catalog,
};

use super::arm_key::{WantedSkin, wanted_skin};
use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "dekan_trigger_extreme_{tag}_{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&path); // ignore-ok: fixture cleanup
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0); // ignore-ok: fixture cleanup
    }
}

fn write_dir_mod(dir: &Path, wad_name: &str, extra_info: &str) {
    std::fs::create_dir_all(dir.join("META")).expect("meta");
    std::fs::write(dir.join("META/info.json"), extra_info).expect("info");
    std::fs::create_dir_all(dir.join("WAD")).expect("wad");
    std::fs::write(dir.join("WAD").join(wad_name), b"wad-payload").expect("wad file");
}

fn write_fantome_mod(path: &Path, wad_entry: &str, info_json: &str) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("parent");
    }
    let file = std::fs::File::create(path).expect("fantome");
    let mut writer = zip::ZipWriter::new(file);
    let opts = zip::write::SimpleFileOptions::default();
    writer.start_file("META/info.json", opts).expect("meta");
    std::io::Write::write_all(&mut writer, info_json.as_bytes()).expect("meta bytes");
    writer.start_file(wad_entry, opts).expect("wad");
    std::io::Write::write_all(&mut writer, b"fantome-wad").expect("wad bytes");
    writer.finish().expect("finish");
}

fn populate_all_ten_categories(root: &Path) {
    write_fantome_mod(
        &root.join("skins/24/Jax_Sahur.fantome"),
        "WAD/Jax.wad.client",
        r#"{"Name":"Jax Sahur"}"#,
    );
    write_fantome_mod(
        &root.join("maps/DefaultSummonerRift.fantome"),
        "WAD/Map11.wad.client",
        r#"{"Name":"SR","Layers":{"base":{"GameData":{"version":1}}}}"#,
    );
    write_dir_mod(
        &root.join("fonts/KoreanFont"),
        "Global.wad.client",
        r#"{"Name":"Font"}"#,
    );
    write_fantome_mod(
        &root.join("announcers/KR_Announcer.fantome"),
        "WAD/Global.wad.client",
        r#"{"Name":"Announcer"}"#,
    );
    for (folder, name, wad) in [
        ("ui", "CleanHUD", "UI.wad.client"),
        ("voiceover", "JP_VO", "Global.wad.client"),
        ("loading_screen", "DarkLoad", "Global.wad.client"),
        ("vfx", "NeonVFX", "Map11.wad.client"),
        ("sfx", "RetroSFX", "Global.wad.client"),
        ("others", "CursorPack", "Global.wad.client"),
    ] {
        write_dir_mod(&root.join(folder).join(name), wad, r#"{"Name":"Extra"}"#);
    }
}

fn full_nine_global_selection(catalog: &dekan_core::mods::ModCatalog) -> ModSelection {
    let view = ModSelectionView {
        skin: None,
        map: Some(catalog.map[0].id.clone()),
        font: Some(catalog.font[0].id.clone()),
        announcer: Some(catalog.announcer[0].id.clone()),
        others: catalog.others.iter().map(|m| m.id.clone()).collect(),
    };
    let (sel, rejected) = catalog.apply_request(&ModSelection::default(), Some(238), &view);
    assert!(rejected.is_empty(), "unexpected rejections: {rejected:?}");
    sel
}

#[test]
fn extreme_native_skin_plus_all_nine_custom_categories_and_party_coexist_cleanly() {
    let root = TempDir::new("all9_root");
    let staging = TempDir::new("all9_staging");
    populate_all_ten_categories(&root.0);
    std::fs::create_dir_all(staging.0.join("std_zed_4")).expect("native skin dir");
    std::fs::create_dir_all(staging.0.join("std_ahri_15")).expect("party skin dir");

    let roots = [ModRoot {
        path: root.0.clone(),
        source: ModSource::Dekan,
    }];
    let catalog = scan_catalog(&roots, Some(238), &|_| true);
    assert_eq!(catalog.map.len(), 1);
    assert_eq!(catalog.font.len(), 1);
    assert_eq!(catalog.announcer.len(), 1);
    assert_eq!(catalog.others.len(), 6);

    let selection = full_nine_global_selection(&catalog);
    let staged = dekan_app::mods_store::stage_selected(&catalog, &selection, Some(238), &staging.0);
    assert_eq!(
        staged.len(),
        9,
        "all 9 non-skin custom categories must stage"
    );
    let unique: BTreeSet<&String> = staged.iter().collect();
    assert_eq!(
        unique.len(),
        9,
        "every staged custom mod needs a unique cm_ folder"
    );
    assert!(staging.0.join("std_zed_4").is_dir());
    assert!(staging.0.join("std_ahri_15").is_dir());

    let mut state = champ_select_state(
        Some(238),
        Some(dekan_core::overlay::OverlayTarget {
            champion_id: 238,
            skin_id: 238_001,
            chroma_id: Some(238_004),
        }),
    );
    state.mods = selection.clone();
    state.local_puuid = Some("me".into());
    state.team = vec![
        dekan_core::party::TeamMember {
            puuid: "me".into(),
            champion_id: 238,
        },
        dekan_core::party::TeamMember {
            puuid: "ally".into(),
            champion_id: 103,
        },
    ];
    state.party_peers = vec![dekan_core::party::PartyPeer {
        member_id: 7,
        puuid: "ally".into(),
        display_name: "Ally".into(),
        champion_id: 103,
        skin_id: 103_015,
        chroma_id: None,
        identity: None,
    }];

    let WantedSkin::Skin(key) = wanted_skin(&state) else {
        panic!("native chroma + 9 custom mods + party must arm");
    };
    assert_eq!(key.champ_id, 238);
    assert_eq!(key.entry_id, Some(238_004));
    assert_ne!(key.mods, 0);
    assert_ne!(key.party, 0);

    let mut without_one_other = state.clone();
    without_one_other.mods.others.pop();
    let WantedSkin::Skin(changed) = wanted_skin(&without_one_other) else {
        panic!("still arms with 8 custom mods");
    };
    assert_ne!(key.mods, changed.mods);
    assert!(should_disarm(WantedSkin::Skin(changed), key));
    assert!(matches!(
        arm_decision(WantedSkin::Skin(changed), Some(key)),
        ArmDecision::Schedule(_)
    ));

    let mut without_map = state.clone();
    without_map.mods.map = None;
    assert_ne!(wanted_skin(&without_map), WantedSkin::Skin(key));
}

#[test]
fn extreme_custom_champion_skin_coexists_with_all_global_mods_without_native_collision() {
    let root = TempDir::new("custom_skin_root");
    let staging = TempDir::new("custom_skin_staging");
    populate_all_ten_categories(&root.0);

    let roots = [ModRoot {
        path: root.0.clone(),
        source: ModSource::Dekan,
    }];
    let catalog = scan_catalog(&roots, Some(24), &|_| true);
    assert_eq!(catalog.skin.len(), 1);

    let mut selection = full_nine_global_selection(&catalog);
    selection.skin.insert(24, catalog.skin[0].id.clone());

    let staged = dekan_app::mods_store::stage_selected(&catalog, &selection, Some(24), &staging.0);
    assert_eq!(
        staged.len(),
        10,
        "1 custom skin + 9 global mods must stage together"
    );

    let mut state = champ_select_state(Some(24), None);
    state.mods = selection;

    let WantedSkin::Skin(key) = wanted_skin(&state) else {
        panic!("custom champion skin + 9 global mods must arm without overlay_target");
    };
    assert_eq!(key.champ_id, 24);
    assert_eq!(key.entry_id, None);
    assert_ne!(key.mods, 0);
    assert!(
        key.entry_id.is_none()
            && !is_classic(key.champ_id)
            && !key.lobby
            && state.mods.skin.contains_key(&key.champ_id),
        "custom champion skin must trigger base-skin LCU registration"
    );

    let custom_skin_champs: std::collections::HashSet<u32> =
        state.mods.skin.keys().copied().collect();
    assert!(custom_skin_champs.contains(&24));
    assert!(!custom_skin_champs.contains(&238));
}

#[test]
fn extreme_swiftplay_lobby_combines_custom_skin_on_champ_one_and_native_on_champ_two() {
    let root = TempDir::new("swiftplay_root");
    let staging = TempDir::new("swiftplay_staging");
    populate_all_ten_categories(&root.0);
    let roots = [ModRoot {
        path: root.0.clone(),
        source: ModSource::Dekan,
    }];
    let catalog_jax = scan_catalog(&roots, Some(24), &|_| true);
    let mut selection = full_nine_global_selection(&catalog_jax);
    selection.skin.insert(24, catalog_jax.skin[0].id.clone());

    let lobby = dekan_core::lobby::LobbyPicks {
        slots: vec![
            dekan_core::lobby::LobbySlot {
                champion_id: 24,
                skin_id: 24_000,
            },
            dekan_core::lobby::LobbySlot {
                champion_id: 238,
                skin_id: 238_000,
            },
        ],
        targets: vec![target(238, 238_001)],
    };
    let state = dekan_core::state::AppState {
        phase: GamePhase::Matchmaking,
        champion_id: Some(24),
        lobby: Some(lobby),
        mods: selection.clone(),
        ..Default::default()
    };

    let WantedSkin::Skin(key) = wanted_skin(&state) else {
        panic!("swiftplay with custom skin + native skin + 9 global mods must arm");
    };
    assert!(key.lobby);
    assert_ne!(key.mods, 0);

    let mut all_staged = Vec::new();
    for champ in [24u32, 238u32] {
        let cat = scan_catalog(&roots, Some(champ), &|_| true);
        for name in dekan_app::mods_store::stage_selected(&cat, &selection, Some(champ), &staging.0)
        {
            if !all_staged.contains(&name) {
                all_staged.push(name);
            }
        }
    }
    assert_eq!(all_staged.len(), 10);
    assert_eq!(ModCategory::ALL.len(), 10);
}
