use std::path::Path;

use dekan_wad::WadFile;
use dekan_wad::prop::tree::{self, Field, Value};
use dekan_wad::prop::{PropEntry, PropFile, parse_prop_file, serialize_prop_file};
use dekan_wad::writer::{WadWriter, optimal_raw};
use index::fnv1a_32;

use super::*;

fn raw_string(s: &str) -> Value {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(2 + b.len());
    out.extend_from_slice(&(b.len() as u16).to_le_bytes());
    out.extend_from_slice(b);
    Value::Raw {
        kind: 16,
        bytes: out,
    }
}

fn raw_u32(kind: u8, v: u32) -> Value {
    Value::Raw {
        kind,
        bytes: v.to_le_bytes().to_vec(),
    }
}
fn raw_u64(kind: u8, v: u64) -> Value {
    Value::Raw {
        kind,
        bytes: v.to_le_bytes().to_vec(),
    }
}

fn make_item_struct(event_name: &str, matrix_first: f32) -> Value {
    let mut mtx = [0.0f32; 16];
    mtx[0] = matrix_first;
    mtx[15] = 1.0;
    let mut mtx_bytes = Vec::with_capacity(64);
    for f in mtx {
        mtx_bytes.extend_from_slice(&f.to_le_bytes());
    }
    Value::Struct {
        kind: 0x82,
        class: 0x1111_2222,
        fields: vec![
            Field {
                name: fnv1a_32("eventname"),
                value: raw_string(event_name),
            },
            Field {
                name: fnv1a_32("transform"),
                value: Value::Raw {
                    kind: 14,
                    bytes: mtx_bytes,
                },
            },
        ],
    }
}

fn write_game_map11(game_dir: &Path) {
    let wad_path = game_dir
        .join("DATA")
        .join("FINAL")
        .join("Maps")
        .join("Shipping")
        .join("Map11.wad.client");
    std::fs::create_dir_all(wad_path.parent().expect("parent")).expect("mkdir");

    let map_skin_body = tree::write_fields(&[
        Field {
            name: fnv1a_32("mmapcontainerlink"),
            value: raw_string("Maps/MapGeometry/Map11/Milkshake_SRS"),
        },
        Field {
            name: fnv1a_32("mgrasstinttexture"),
            value: raw_u64(18, index::path_hash_u64("old_grass.tex")),
        },
        Field {
            name: fnv1a_32("mresourceresolvers"),
            value: Value::List {
                kind: 0x80,
                element: 0x84,
                items: vec![raw_u32(0x84, fnv1a_32("old/res"))],
            },
        },
    ])
    .expect("skin body");

    let map11_prop = PropFile {
        version: 3,
        links: vec![],
        entries: vec![PropEntry {
            class_hash: 0xAAAA_0001,
            key_hash: fnv1a_32("maps/shipping/map11/mapskins/milkshake_srs"),
            body: map_skin_body,
        }],
    };

    let base_shop_body = tree::write_fields(&[Field {
        name: fnv1a_32("items"),
        value: Value::Map {
            key: 17,
            value: 0x82,
            entries: vec![],
        },
    }])
    .expect("shop body");
    let base_srx_prop = PropFile {
        version: 3,
        links: vec![],
        entries: vec![PropEntry {
            class_hash: 0xBBBB_0001,
            key_hash: fnv1a_32("maps/mapgeometry/map11/chunks/srs_shop"),
            body: base_shop_body,
        }],
    };

    let winter_item_key = 0x28da_2da5u32;
    let winter_src_body = tree::write_fields(&[Field {
        name: fnv1a_32("items"),
        value: Value::Map {
            key: 17,
            value: 0x82,
            entries: vec![(
                raw_u32(17, winter_item_key),
                make_item_struct("Play_Winter_Ambience", 1.0),
            )],
        },
    }])
    .expect("winter src");
    let winter_prop = PropFile {
        version: 3,
        links: vec![],
        entries: vec![PropEntry {
            class_hash: 0xBBBB_0001,
            key_hash: 0x0a31_530c,
            body: winter_src_body,
        }],
    };

    let mut writer = WadWriter::default();
    writer.insert(
        index::path_hash_u64("data/maps/shipping/map11/map11.bin"),
        optimal_raw(serialize_prop_file(&map11_prop).expect("ser map11")).expect("opt"),
    );
    writer.insert(
        index::path_hash_u64("data/maps/mapgeometry/map11/base_srx.materials.bin"),
        optimal_raw(serialize_prop_file(&base_srx_prop).expect("ser base")).expect("opt"),
    );
    writer.insert(
        index::path_hash_u64("data/maps/mapgeometry/map11/milkshake_srs.materials.bin"),
        optimal_raw(serialize_prop_file(&winter_prop).expect("ser winter")).expect("opt"),
    );
    writer
        .write_to_file(&wad_path, &|| false)
        .expect("write wad");
}

#[test]
fn materializes_gamedata_layers_merges_packed_wad_strips_manifest_and_caches() {
    let root = std::env::temp_dir().join(format!("dekan_gd_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // ignore-ok: fixture cleanup
    let game_dir = root.join("game");
    let mods_dir = root.join("mods");
    let mod_dir = mods_dir.join("cm_default_sr");
    write_game_map11(&game_dir);

    std::fs::create_dir_all(mod_dir.join("META")).expect("meta");
    std::fs::create_dir_all(mod_dir.join("WAD")).expect("wad");

    let existing_hash = index::path_hash_u64("assets/maps/custom/kept_texture.dds");
    let mut mod_wad = WadWriter::default();
    mod_wad.insert(
        existing_hash,
        optimal_raw(b"DDS_KEPT".to_vec()).expect("opt"),
    );
    mod_wad
        .write_to_file(&mod_dir.join("WAD/Map11.wad.client"), &|| false)
        .expect("write mod wad");

    let info_json: serde_json::Value = serde_json::from_str(
        r#"{"Name":"Default Summoner Rift","Version":"16.23.2","Layers":{
            "base":{"Name":"base","Priority":0,"GameData":{"version":1,"modules":[
                {"target":"data/maps/shipping/map11/map11.bin","edits":[
                    {"Maps/Shipping/Map11/MapSkins/Milkshake_SRS":{
                        "mMapContainerLink":"Maps/MapGeometry/Map11/Base_SRX",
                        "mGrassTintTexture":"assets/maps/info/map11/grasstint_srx.tex"}}]},
                {"target":"data/maps/mapgeometry/map11/base_srx.materials.bin","edits":[
                    {"Maps/MapGeometry/Map11/Chunks/SRS_Shop":{"+items":{"0x28da2da5":{"ref":"0x0a31530c:items{685387173}"}}}},
                    {"Maps/MapGeometry/Map11/Chunks/SRS_Shop":{
                        "items{685387173}.EventName":"",
                        "items{685387173}.transform":[2.5,0,0,0,0,1,0,0,0,0,1,0,0,-20000,0,1]}}]}]}},
            "snow":{"Name":"snow","Priority":3,"GameData":{"version":1,"modules":[
                {"target":"data/maps/shipping/map11/map11.bin","edits":[
                    {"Maps/Shipping/Map11/MapSkins/Milkshake_SRS":{
                        "mResourceResolvers":["Maps/Shipping/Map11/MapSkins/Default/Resources"]}}]}]}}}}"#,
    )
    .expect("json");
    std::fs::write(
        mod_dir.join("META/info.json"),
        serde_json::to_vec_pretty(&info_json).expect("ser info"),
    )
    .expect("write info");

    let game_index = get_or_index_game(&game_dir).expect("index");
    assert!(materialize_one_mod(&mod_dir, &game_index).expect("materialize"));
    assert!(
        !materialize_one_mod(&mod_dir, &game_index).expect("cached"),
        "second run must hit stamp cache"
    );

    let stripped: serde_json::Value =
        serde_json::from_slice(&std::fs::read(mod_dir.join("META/info.json")).expect("read"))
            .expect("json");
    assert!(!has_gamedata_layers(&stripped));

    let merged = WadFile::open(&mod_dir.join("WAD/Map11.wad.client")).expect("open merged");
    assert_eq!(
        merged.read(existing_hash).expect("read kept").as_deref(),
        Some(&b"DDS_KEPT"[..]),
        "original mod WAD chunks must be preserved"
    );

    let map11_bytes = merged
        .read(index::path_hash_u64("data/maps/shipping/map11/map11.bin"))
        .expect("read map11")
        .expect("compiled map11");
    let map11 = parse_prop_file(&map11_bytes).expect("parse map11");
    let map11_fields = tree::parse_fields(&map11.entries[0].body).expect("fields");
    assert_eq!(
        tree::field(&map11_fields, fnv1a_32("mmapcontainerlink")),
        Some(&raw_string("Maps/MapGeometry/Map11/Base_SRX"))
    );
    assert_eq!(
        tree::field(&map11_fields, fnv1a_32("mgrasstinttexture")),
        Some(&raw_u64(
            18,
            index::path_hash_u64("assets/maps/info/map11/grasstint_srx.tex")
        ))
    );
    assert_eq!(
        tree::field(&map11_fields, fnv1a_32("mresourceresolvers")),
        Some(&Value::List {
            kind: 0x80,
            element: 0x84,
            items: vec![raw_u32(
                0x84,
                fnv1a_32("maps/shipping/map11/mapskins/default/resources")
            )],
        })
    );

    let base_bytes = merged
        .read(index::path_hash_u64(
            "data/maps/mapgeometry/map11/base_srx.materials.bin",
        ))
        .expect("read base")
        .expect("compiled base");
    let base = parse_prop_file(&base_bytes).expect("parse base");
    let shop_fields = tree::parse_fields(&base.entries[0].body).expect("shop fields");
    let Some(Value::Map { entries, .. }) = tree::field(&shop_fields, fnv1a_32("items")) else {
        panic!("expected items map");
    };
    assert_eq!(entries.len(), 1);
    let Value::Struct { fields: item_f, .. } = &entries[0].1 else {
        panic!("expected struct item");
    };
    assert_eq!(
        tree::field(item_f, fnv1a_32("eventname")),
        Some(&raw_string(""))
    );
    let Some(Value::Raw { kind: 14, bytes }) = tree::field(item_f, fnv1a_32("transform")) else {
        panic!("expected mtx44 transform");
    };
    assert_eq!(
        f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]),
        2.5
    );
    assert_eq!(
        f32::from_le_bytes([bytes[52], bytes[53], bytes[54], bytes[55]]),
        -20000.0
    );

    let _ = std::fs::remove_dir_all(&root); // ignore-ok: fixture cleanup
}

#[test]
fn compiles_real_default_summoner_rift_mod_against_installed_map11_when_present() {
    let game_dir = std::path::PathBuf::from("D:/Riot Games/League of Legends/Game");
    let fantome = std::path::PathBuf::from(
        "C:/Users/Dekan/AppData/Local/Dekan/custom_mods/maps/DefaultSummonerRift_16.23.2.fantome",
    );
    if !game_dir
        .join("DATA/FINAL/Maps/Shipping/Map11.wad.client")
        .is_file()
        || !fantome.is_file()
    {
        return;
    }
    let root = std::env::temp_dir().join(format!("dekan_gd_real_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root); // ignore-ok: fixture cleanup
    let copy_dir = root.join("cm_real_sr");
    let file = std::fs::File::open(&fantome).expect("open fantome");
    dekan_platform::fs::safe_extract_zip(
        std::io::BufReader::new(file),
        &copy_dir,
        &dekan_platform::fs::ExtractLimits::default(),
    )
    .expect("extract fantome");

    let game_index = get_or_index_game(&game_dir).expect("index real game");
    assert!(
        materialize_one_mod(&copy_dir, &game_index).expect("compile real mod"),
        "real DefaultSummonerRift must materialize"
    );
    let info: serde_json::Value =
        serde_json::from_slice(&std::fs::read(copy_dir.join("META/info.json")).expect("read"))
            .expect("json");
    assert!(!has_gamedata_layers(&info), "GameData must be stripped");

    let wad = WadFile::open(&copy_dir.join("WAD/Map11.wad.client")).expect("open merged wad");
    assert!(wad.entries().count() >= 39, "37 original + 2 compiled bins");
    let m11_bytes = wad
        .read(index::path_hash_u64("data/maps/shipping/map11/map11.bin"))
        .expect("read map11")
        .expect("map11 present");
    let m11 = parse_prop_file(&m11_bytes).expect("valid map11 PROP");
    let ms = m11
        .entries
        .iter()
        .find(|e| e.key_hash == fnv1a_32("maps/shipping/map11/mapskins/milkshake_srs"))
        .expect("Milkshake_SRS");
    let ms_f = tree::parse_fields(&ms.body).expect("Milkshake_SRS fields");
    assert_eq!(
        tree::field(&ms_f, fnv1a_32("mmapcontainerlink")),
        Some(&raw_string("Maps/MapGeometry/Map11/Base_SRX"))
    );

    let base_bytes = wad
        .read(index::path_hash_u64(
            "data/maps/mapgeometry/map11/base_srx.materials.bin",
        ))
        .expect("read base_srx")
        .expect("base_srx present");
    let base = parse_prop_file(&base_bytes).expect("valid base_srx PROP");
    let shop = base
        .entries
        .iter()
        .find(|e| e.key_hash == fnv1a_32("maps/mapgeometry/map11/chunks/srs_shop"))
        .expect("SRS_Shop");
    let shop_f = tree::parse_fields(&shop.body).expect("SRS_Shop fields");
    let Some(Value::Map { entries, .. }) = tree::field(&shop_f, fnv1a_32("items")) else {
        panic!("expected SRS_Shop items map");
    };
    assert!(entries.len() >= 2500, "got {}", entries.len());
    let _ = std::fs::remove_dir_all(&root); // ignore-ok: fixture cleanup
}
