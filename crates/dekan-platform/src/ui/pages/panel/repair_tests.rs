use super::*;
use crate::i18n::Language;
use i_slint_backend_testing::ElementHandle;

fn empty_snapshot(repair: PanelRepair) -> PanelSnapshot {
    PanelSnapshot {
        status: "Ready".into(),
        party_line: String::new(),
        in_room: false,
        party_members: Vec::new(),
        auto_accept: false,
        injection: true,
        random_skin: false,
        light_loading: false,
        in_client_ui: false,
        autostart: false,
        reduce_motion: false,
        notifications: true,
        update_line: None,
        ltk_update_line: None,
        checks: Vec::new(),
        stats: PanelStats::default(),
        repair,
    }
}

#[test]
fn repair_buttons_show_loading_state_disable_clicks_and_render_result_banner() {
    i_slint_backend_testing::init_no_event_loop();
    let window = ControlPanel::new().expect("panel");
    window
        .window()
        .set_size(slint::LogicalSize::new(460.0, 1600.0));
    let text = Language::Turkish.text();
    window.set_labels(labels(text));
    window.set_tab(3);

    let fired = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let sink = fired.clone();
    window.on_action(move |action| sink.borrow_mut().push(action));

    render(
        &window,
        &empty_snapshot(PanelRepair {
            skins_busy: true,
            client_busy: false,
            state: 1,
            message: text.panel_repair_skins_running.into(),
        }),
    );
    assert!(window.get_repair_skins_busy());
    assert!(!window.get_repair_client_busy());
    assert_eq!(window.get_repair_state(), 1);
    assert_eq!(
        window.get_repair_message().as_str(),
        text.panel_repair_skins_running
    );
    let busy_btn = ElementHandle::find_by_accessible_label(&window, text.panel_repair_running)
        .next()
        .expect("busy repair button");
    busy_btn.invoke_accessible_default_action();
    assert!(
        fired.borrow().is_empty(),
        "disabled repair button must ignore duplicate clicks"
    );

    render(
        &window,
        &empty_snapshot(PanelRepair {
            skins_busy: false,
            client_busy: false,
            state: 2,
            message: "Cliente corrigido".into(),
        }),
    );
    assert!(!window.get_repair_skins_busy());
    assert_eq!(window.get_repair_state(), 2);
    assert_eq!(window.get_repair_message(), "Cliente corrigido");
    ElementHandle::find_by_accessible_label(&window, text.panel_repair_client)
        .next()
        .expect("client repair button re-enabled")
        .invoke_accessible_default_action();
    assert_eq!(*fired.borrow(), vec![PanelAction::RepairClient]);

    render(
        &window,
        &PanelSnapshot {
            ltk_update_line: Some("LTK Manager 1.34 disponível".into()),
            ..empty_snapshot(PanelRepair::default())
        },
    );
    window.set_tab(0);
    ElementHandle::find_by_accessible_label(&window, text.ltk_update_download)
        .next()
        .expect("ltk update action button")
        .invoke_accessible_default_action();
    assert_eq!(fired.borrow().last(), Some(&PanelAction::OpenLtkRelease));

    let picked_lang = std::rc::Rc::new(std::cell::RefCell::new(String::new()));
    let sink_lang = picked_lang.clone();
    window.on_select_language(move |code| *sink_lang.borrow_mut() = code.into());
    window.set_lang_code("TR".into());
    let pill_label = format!("{} TR", text.panel_language_label);
    ElementHandle::find_by_accessible_label(&window, &pill_label)
        .next()
        .expect("language pill button")
        .invoke_accessible_default_action();
    assert!(window.get_lang_open());
    assert!(
        ElementHandle::find_by_accessible_label(&window, "JA")
            .next()
            .is_none()
    );
    assert!(
        ElementHandle::find_by_accessible_label(&window, "PT")
            .next()
            .is_none()
    );
    ElementHandle::find_by_accessible_label(&window, "EN")
        .next()
        .expect("EN language chip")
        .invoke_accessible_default_action();
    assert_eq!(picked_lang.borrow().as_str(), "EN");
    assert!(!window.get_lang_open());
}

#[test]
fn every_language_fills_every_label() {
    for language in Language::ALL {
        let labels = labels(language.text());
        for (name, value) in [
            ("home", &labels.tab_home),
            ("options", &labels.tab_options),
            ("party", &labels.tab_party),
            ("help", &labels.tab_help),
            ("all clear", &labels.all_clear),
            ("attention", &labels.attention),
            ("see diagnostics", &labels.see_diagnostics),
            ("stats reset", &labels.stats_reset),
            ("party online", &labels.party_online),
            ("party hint", &labels.party_hint),
            ("folders", &labels.section_folders),
            ("diagnostics", &labels.section_diagnostics),
            ("injection", &labels.injection),
            ("random", &labels.random_skin),
            ("light", &labels.light_loading),
            ("in client", &labels.in_client_ui),
            ("mode title", &labels.mode_title),
            ("mode window", &labels.mode_window),
            ("mode client", &labels.mode_client),
            ("accept", &labels.auto_accept),
            ("autostart", &labels.autostart),
            ("create", &labels.party_create),
            ("join", &labels.party_join),
            ("leave", &labels.party_leave),
            ("about", &labels.about),
            ("open project", &labels.open_project),
            ("project star hint", &labels.project_star_hint),
            ("quit", &labels.quit),
            ("mark", &labels.mark_problem),
            ("export", &labels.export_diagnostics),
            ("repair skins", &labels.repair_skins),
            ("repair client", &labels.repair_client),
            ("repair running", &labels.repair_running),
            ("language label", &labels.language_label),
            ("pick ltk", &labels.pick_ltk),
            ("reduce motion", &labels.reduce_motion),
            ("reset defaults", &labels.reset_defaults),
        ] {
            assert!(!value.is_empty(), "{language:?} {name}");
        }
    }
}
