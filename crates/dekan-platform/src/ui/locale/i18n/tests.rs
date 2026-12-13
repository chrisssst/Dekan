use super::*;
#[test]
fn only_dekan_languages_round_trip() {
    assert_eq!(Language::ALL, [Language::Turkish, Language::English]);
    for lang in Language::ALL {
        assert_eq!(Language::from_code(lang.code()), Some(lang));
    }
    assert_eq!(Language::from_locale("tr_TR"), Some(Language::Turkish));
    assert_eq!(Language::from_locale("en-GB"), Some(Language::English));
    assert_eq!(Language::from_code("PT"), None);
    assert_eq!(Language::from_locale("ja_JP"), None);
    assert_eq!(Language::from_locale(""), None);
}
#[cfg(windows)]
#[test]
fn unsupported_windows_languages_fall_back_to_turkish() {
    assert_eq!(Language::from_primary_lang_id(0x09), Language::English);
    assert_eq!(Language::from_primary_lang_id(0x1f), Language::Turkish);
    assert_eq!(Language::from_primary_lang_id(0x16), Language::Turkish);
}
#[test]
fn templates_are_filled_and_every_dictionary_keeps_its_placeholders() {
    for lang in Language::ALL {
        let text = lang.text();
        assert!(fill(text.party_in_room, "n", "3").contains('3'));
        for (template, key) in [
            (text.party_in_room, "n"),
            (text.star_gate_missing_star, "user"),
            (text.star_gate_unreachable, "error"),
            (text.party_copy_failed_body, "code"),
            (text.party_unavailable_body, "reason"),
            (text.import_refused, "reason"),
            (text.import_not_a_mod, "error"),
            (text.import_io_error, "error"),
            (text.party_invalid_code, "error"),
            (text.party_join_clipboard_error, "error"),
            (text.update_available_title, "version"),
            (text.update_offer_title, "version"),
            (text.update_offer_body, "version"),
            (text.panel_update_line, "version"),
            (text.panel_update_line, "current"),
            (text.overlay_no_results_sub, "term"),
            (text.overlay_no_library_big, "champion"),
            (text.overlay_skin_many, "count"),
            (text.overlay_no_mods_match, "term"),
            (text.detail_custom_mods, "repaired"),
            (text.detail_custom_mods, "refused"),
            (text.custom_mods_repaired_body, "n"),
            (text.custom_mods_refused_body, "n"),
            (text.custom_mods_restored_body, "n"),
            (text.custom_mods_restore_failed, "error"),
            (text.manager_outdated_body, "found"),
            (text.manager_outdated_body, "dekan"),
            (text.manager_outdated_body, "required"),
            (text.detail_manager_outdated, "found"),
            (text.detail_manager_outdated, "required"),
            (text.ltk_update_title, "latest"),
            (text.ltk_update_body, "latest"),
            (text.ltk_update_body, "installed"),
            (text.panel_ltk_update_line, "latest"),
            (text.panel_ltk_update_line, "installed"),
            (text.detail_manager_update, "installed"),
            (text.detail_manager_update, "latest"),
            (text.panel_pick_ltk_saved, "path"),
            (text.panel_diagnostics_exported, "file"),
            (text.panel_diagnostics_failed, "error"),
        ] {
            assert!(
                template.contains(&format!("{{{key}}}")),
                "{lang:?}: {template:?} must keep {{{key}}}"
            );
        }
    }
}

fn check_clean_text(origin: &str, text: &str) {
    assert!(
        !text
            .chars()
            .any(|c| matches!(u32::from(c), 0x2190..=0x2BFF | 0xFE0F | 0x1F000..=0x1FFFF)),
        "{origin}: {text:?} draws a symbol; icons are vector paths in the interface"
    );
    let letters: Vec<char> = text.chars().filter(|c| c.is_alphabetic()).collect();
    assert!(
        !(letters.len() > 4 && letters.iter().all(|c| c.is_uppercase())),
        "{origin}: {text:?} is written in capitals; the interface uses sentence case"
    );
}

const PORTUGUESE_ONLY: [&str; 1] = ["welcome_quote"];

const TABLES: [(&str, &str); 2] = [("en", include_str!("en.rs")), ("tr", include_str!("tr.rs"))];

fn is_field(name: &str) -> bool {
    !name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn unescape(body: &str) -> String {
    let mut out = String::new();
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('u') => {
                let hex: String = chars.by_ref().skip(1).take_while(|c| *c != '}').collect();
                let code = u32::from_str_radix(&hex, 16).expect("hex escape");
                out.push(char::from_u32(code).expect("unicode escape"));
            }
            Some('\r' | '\n') => while chars.next_if(|c| c.is_whitespace()).is_some() {},
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

fn literal_end(body: &str) -> usize {
    let mut escaped = false;
    for (i, c) in body.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == '"' {
            return i;
        }
    }
    body.len()
}

fn entries(source: &str) -> Vec<(&str, String)> {
    let mut found = Vec::new();
    let mut rest = source;
    while let Some(start) = rest.find("\n    ") {
        rest = &rest[start + 5..];
        let Some((name, after)) = rest.split_once(':') else {
            break;
        };
        if !is_field(name) {
            continue;
        }
        let Some(body) = after.trim_start().strip_prefix('"') else {
            continue;
        };
        let end = literal_end(body);
        found.push((name, unescape(&body[..end])));
        rest = &body[end..];
    }
    found
}

fn placeholders(text: &str) -> Vec<&str> {
    let mut found: Vec<&str> = text
        .split('{')
        .skip(1)
        .filter_map(|part| part.split_once('}'))
        .map(|(name, _)| name)
        .filter(|name| !name.is_empty() && name.chars().all(|c| c.is_ascii_lowercase() || c == '_'))
        .collect();
    found.sort_unstable();
    found.dedup();
    found
}

#[test]
fn no_text_carries_emoji_symbols_or_shouting_capitals() {
    for (code, source) in TABLES {
        for (_, text) in entries(source) {
            check_clean_text(code, &text);
        }
    }
    for lang in Language::ALL {
        let t = lang.text();
        for sample in [
            t.status_waiting_league,
            t.panel_tab_home,
            t.panel_mode_title,
            t.panel_repair_skins,
            t.panel_repair_client,
            t.panel_pick_ltk,
            t.panel_language_label,
            t.notice_btn_ok,
            t.ltk_update_title,
            t.star_gate_title,
            t.star_gate_copied,
        ] {
            assert!(!sample.is_empty(), "{lang:?} has empty core label");
            check_clean_text(lang.code(), sample);
        }
    }
}

#[test]
fn every_language_has_its_own_table() {
    assert_eq!(TABLES.len(), Language::ALL.len());
    for lang in Language::ALL {
        assert!(
            TABLES
                .iter()
                .any(|(code, _)| code.eq_ignore_ascii_case(lang.code())),
            "{lang:?} has no table in the tests"
        );
    }
}

#[test]
fn every_table_fills_every_text() {
    let mut fields: Vec<&str> = entries(TABLES[0].1).into_iter().map(|(n, _)| n).collect();
    assert!(
        fields.len() > 200,
        "en.rs fields not found: {}",
        fields.len()
    );
    fields.sort_unstable();
    for (code, source) in TABLES {
        let table = entries(source);
        let mut names: Vec<&str> = table.iter().map(|(n, _)| *n).collect();
        names.sort_unstable();
        assert_eq!(names, fields, "{code}: fields differ from en.rs");
        for (name, value) in &table {
            let optional = PORTUGUESE_ONLY.contains(name) && code != "pt";
            assert!(
                optional || !value.trim().is_empty(),
                "{code}: {name} is empty"
            );
        }
    }
}

#[test]
fn every_table_keeps_the_english_placeholders() {
    let english: std::collections::HashMap<&str, String> =
        entries(TABLES[0].1).into_iter().collect();
    for (code, source) in TABLES {
        for (name, value) in entries(source) {
            assert_eq!(
                placeholders(&value),
                placeholders(&english[name]),
                "{code}: {name} = {value:?}"
            );
        }
    }
}
