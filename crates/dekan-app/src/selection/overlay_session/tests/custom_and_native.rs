use std::path::PathBuf;

use dekan_core::mods::{
    ModCategory, ModRoot, ModSelection, ModSelectionView, ModSource, scan_catalog,
};
use dekan_core::overlay::{OverlayCommand, OverlayTarget};

use super::choice::handle_command;
use super::*;

struct TempDir(PathBuf);

impl TempDir {
    fn new(tag: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "dekan_session_extreme_{tag}_{}",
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

fn make_mod(dir: &std::path::Path, wad: &str) {
    std::fs::create_dir_all(dir.join("META")).expect("meta");
    std::fs::write(dir.join("META/info.json"), r#"{"Name":"Test"}"#).expect("info");
    std::fs::create_dir_all(dir.join("WAD")).expect("wad");
    std::fs::write(dir.join("WAD").join(wad), b"wad").expect("wad bytes");
}

#[test]
fn extreme_all_ten_categories_roundtrip_and_mutual_exclusion_preserves_globals() {
    let root = TempDir::new("ten_cats");
    let state_dir = TempDir::new("ten_cats_state");

    for cat in ModCategory::ALL {
        let folder = OverlaySession::resolve_mods_folder(&root.0, Some(cat));
        assert_eq!(folder, root.0.join(cat.folder()));
        std::fs::create_dir_all(&folder).expect("cat dir");
    }
    assert_eq!(OverlaySession::resolve_mods_folder(&root.0, None), root.0);

    make_mod(&root.0.join("skins/238/NeonZed"), "Zed.wad.client");
    make_mod(&root.0.join("skins/24/JaxSahur"), "Jax.wad.client");
    make_mod(&root.0.join("maps/WinterSR"), "Map11.wad.client");
    make_mod(&root.0.join("fonts/KRFont"), "Global.wad.client");
    make_mod(&root.0.join("announcers/KRAnnouncer"), "Global.wad.client");
    for (folder, name) in [
        ("ui", "MinimalUI"),
        ("voiceover", "JP_VO"),
        ("loading_screen", "DarkCard"),
        ("vfx", "ArcaneVFX"),
        ("sfx", "ClassicSFX"),
        ("others", "LegacyCursor"),
    ] {
        make_mod(&root.0.join(folder).join(name), "Global.wad.client");
    }

    let roots = [ModRoot {
        path: root.0.clone(),
        source: ModSource::Dekan,
    }];
    let zed_cat = scan_catalog(&roots, Some(238), &|_| true);
    let jax_cat = scan_catalog(&roots, Some(24), &|_| true);
    assert_eq!(zed_cat.skin.len(), 1);
    assert_eq!(jax_cat.skin.len(), 1);
    assert_eq!(zed_cat.others.len(), 6);

    let (tx, rx) = dekan_core::state::new_state_channel();
    let catalog = zed_catalog();

    let all_globals = ModSelectionView {
        skin: None,
        map: Some(zed_cat.map[0].id.clone()),
        font: Some(zed_cat.font[0].id.clone()),
        announcer: Some(zed_cat.announcer[0].id.clone()),
        others: zed_cat.others.iter().map(|m| m.id.clone()).collect(),
    };
    let (sel_globals, rejected) =
        zed_cat.apply_request(&ModSelection::default(), Some(238), &all_globals);
    assert!(rejected.is_empty(), "{rejected:?}");
    set_mod_selection(&tx, sel_globals.clone());

    handle_command(&tx, OverlayCommand::Select { id: 238_004 }, Some(&catalog));
    assert_eq!(
        rx.borrow().overlay_target,
        Some(OverlayTarget {
            champion_id: 238,
            skin_id: 238_001,
            chroma_id: Some(238_004),
        })
    );
    assert_eq!(rx.borrow().mods.others.len(), 6);
    assert!(rx.borrow().mods.map.is_some());
    assert!(rx.borrow().mods.font.is_some());
    assert!(rx.borrow().mods.announcer.is_some());

    let with_custom_skin = ModSelectionView {
        skin: Some(zed_cat.skin[0].id.clone()),
        ..all_globals.clone()
    };
    let (sel_custom, rejected) = zed_cat.apply_request(&sel_globals, Some(238), &with_custom_skin);
    assert!(rejected.is_empty(), "{rejected:?}");
    set_mod_selection(&tx, sel_custom.clone());
    clear_overlay_target(&tx);

    assert!(rx.borrow().overlay_target.is_none());
    assert_eq!(
        rx.borrow().mods.skin.get(&238).map(String::as_str),
        Some("dekan:skins/238/NeonZed")
    );
    assert_eq!(rx.borrow().mods.map, sel_globals.map);
    assert_eq!(rx.borrow().mods.font, sel_globals.font);
    assert_eq!(rx.borrow().mods.announcer, sel_globals.announcer);
    assert_eq!(rx.borrow().mods.others.len(), 6);

    let jax_view = rx.borrow().mods.view(Some(24));
    assert_eq!(
        jax_view.skin, None,
        "Zed custom skin must never leak to Jax"
    );
    assert_eq!(jax_view.map, sel_globals.map);
    assert_eq!(jax_view.font, sel_globals.font);
    assert_eq!(jax_view.announcer, sel_globals.announcer);
    assert_eq!(jax_view.others.len(), 6);

    mods_store::save_selection(&state_dir.0, &sel_custom);
    let reloaded = mods_store::load_selection(&state_dir.0);
    assert_eq!(reloaded, sel_custom);

    let mut back_to_native = reloaded;
    back_to_native.skin.remove(&238);
    set_mod_selection(&tx, back_to_native.clone());
    handle_command(&tx, OverlayCommand::Select { id: 238_001 }, Some(&catalog));
    assert_eq!(
        rx.borrow().overlay_target.as_ref().map(|t| t.skin_id),
        Some(238_001)
    );
    assert!(!rx.borrow().mods.skin.contains_key(&238));
    assert_eq!(rx.borrow().mods.map, sel_globals.map);
    assert_eq!(rx.borrow().mods.font, sel_globals.font);
    assert_eq!(rx.borrow().mods.announcer, sel_globals.announcer);
    assert_eq!(rx.borrow().mods.others.len(), 6);
}
