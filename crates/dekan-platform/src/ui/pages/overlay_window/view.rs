use super::*;

pub(super) fn create(
    commands: UnboundedSender<OverlayCommand>,
) -> Result<views::OverlayWindow, String> {
    let view = views::OverlayWindow::new().map_err(|e| format!("overlay window: {e}"))?;
    view.global::<views::Theme>()
        .set_reduced_motion(crate::preferences::REDUCE_MOTION.is_enabled());
    super::super::themes::follow(&view, |view, mode| {
        view.global::<views::Theme>().set_mode(mode);
    });
    runtime::repaint_on_expose(&view, |v| v.set_expose_flip(!v.get_expose_flip()));
    wire(&view);
    view.show().map_err(|e| format!("overlay window: {e}"))?;
    let mut overlay = Overlay::new(view.clone_strong(), commands);
    overlay.apply_language();
    overlay.render_all();
    OVERLAY.with_borrow_mut(|slot| *slot = Some(overlay));
    Ok(view)
}

pub(super) fn finish(view: &views::OverlayWindow, hwnd: isize) {
    native::prepare(view.window(), hwnd);
    view.window().on_winit_window_event(|_, event| {
        if let winit::event::WindowEvent::Resized(size) = event {
            let (width, height) = (size.width as i32, size.height as i32);
            if width > 0 && height > 0 {
                OVERLAY_SIZE.0.store(width, Ordering::Relaxed);
                OVERLAY_SIZE.1.store(height, Ordering::Relaxed);
            }
        }
        slint::winit_030::EventResult::Propagate
    });
    with_overlay(|overlay| overlay.hwnd = hwnd);
}

pub(super) fn wire(view: &views::OverlayWindow) {
    view.on_search_edited(|search| {
        with_overlay(|overlay| {
            overlay.search = search.to_string();
            overlay.render_list();
        });
    });
    view.on_search_focused(|| {
        with_overlay(|overlay| crate::client_window::take_foreground(overlay.hwnd));
    });
    view.on_search_done(crate::client_window::return_foreground_to_client);
    view.on_choose(|id| match u32::try_from(id) {
        Ok(id) => with_overlay(|overlay| overlay.choose(id)),
        Err(_) => debug!(id, "Ignored a click on a card without a valid id"),
    });
    view.on_random(|| with_overlay(|overlay| overlay.send(OverlayCommand::Random)));
    view.on_show_tab(|mods_tab| {
        with_overlay(|overlay| {
            if overlay.mods_tab != mods_tab {
                overlay.mods_tab = mods_tab;
                overlay.search.clear();
                overlay.view.set_search(SharedString::default());
                overlay.view.set_mods_tab(mods_tab);
                overlay.render_list();
            }
        });
    });
    view.on_skin_filter_changed(|filter| {
        with_overlay(|overlay| {
            overlay.skin_filter = u8::try_from(filter).unwrap_or(0);
            overlay.render_rows();
        });
    });
    view.on_mod_filter_changed(|index| {
        with_overlay(|overlay| {
            overlay.mod_filter = usize::try_from(index).unwrap_or(0);
            overlay.render_mods();
        });
    });
    view.on_mod_clicked(|slot, id| {
        with_overlay(|overlay| {
            if let Some(next) = model::toggle_mod(&overlay.mods.selection, &slot, &id) {
                overlay.mods.selection = next.clone();
                overlay.render_mods();
                overlay.send(OverlayCommand::SetMods { selection: next });
            }
        });
    });
    view.on_import_mod(|index| {
        let categories = model::import_categories();
        if let Some(category) = usize::try_from(index).ok().and_then(|i| categories.get(i)) {
            let category = *category;
            with_overlay(|overlay| overlay.send(OverlayCommand::ImportMod { category }));
        }
    });
    view.on_open_mods_folder(|| {
        with_overlay(|overlay| overlay.send(OverlayCommand::OpenModsFolder { category: None }))
    });
    view.on_gem_hovered(|gem, x, y, on| {
        with_overlay(|overlay| {
            if on && gem.has_preview {
                overlay.show_preview(&gem, x, y);
            } else if !on {
                overlay.hide_preview();
            }
        });
    });
    view.on_pin_clicked(|| with_overlay(|overlay| overlay.send(OverlayCommand::TogglePreset)));
    view.on_profile_chosen(|index| {
        with_overlay(|overlay| {
            let name = usize::try_from(index)
                .ok()
                .and_then(|index| overlay.presets.profiles.get(index).cloned());
            if let Some(name) = name {
                overlay.send(OverlayCommand::SetProfile { name });
            }
        });
    });
    view.on_profile_added(|| with_overlay(|overlay| overlay.send(OverlayCommand::NewProfile)));
    view.on_profile_removed(|| {
        with_overlay(|overlay| overlay.send(OverlayCommand::DeleteProfile));
    });
    view.on_focus_champion(|id| match u32::try_from(id) {
        Ok(id) => with_overlay(|overlay| overlay.send(OverlayCommand::FocusChampion { id })),
        Err(_) => debug!(id, "Ignored a lobby champion without a valid id"),
    });
    view.on_scrolled(|| with_overlay(Overlay::hide_preview));
    view.on_columns_changed(|columns| {
        with_overlay(|overlay| {
            overlay.columns = usize::try_from(columns).unwrap_or(1).max(1);
            overlay.render_rows();
        });
    });
    view.on_drag(|| {
        with_overlay(|overlay| {
            overlay.hide_preview();
            overlay
                .view
                .window()
                .with_winit_window(|window: &winit::window::Window| {
                    if let Err(e) = window.drag_window() {
                        debug!(error = %e, "The overlay window could not be dragged");
                    }
                });
        });
    });
    view.on_resize(|| {
        with_overlay(|overlay| {
            overlay.hide_preview();
            overlay
                .view
                .window()
                .with_winit_window(|window: &winit::window::Window| {
                    if let Err(e) =
                        window.drag_resize_window(winit::window::ResizeDirection::SouthEast)
                    {
                        debug!(error = %e, "The overlay window could not be resized");
                    }
                });
        });
    });
    view.on_hide_requested(|| with_overlay(|overlay| overlay.hide()));
    view.on_minimize(|| with_overlay(Overlay::toggle_collapsed));
}

pub(super) fn filtered_skins<'a>(
    catalog: &'a Catalog,
    search: &str,
    skin_filter: u8,
    preset_entry: Option<u32>,
) -> Vec<&'a dekan_core::overlay::CatalogSkin> {
    let base = model::visible_skins(catalog, search);
    match skin_filter {
        1 => base.into_iter().filter(|s| !s.chromas.is_empty()).collect(),
        2 => {
            let preset_skin = preset_entry.and_then(|id| model::parent_skin(catalog, id));
            base.into_iter()
                .filter(|s| Some(s.id) == preset_skin)
                .collect()
        }
        _ => base,
    }
}

pub(super) fn filtered_mod_catalog(
    available: &dekan_core::mods::ModCatalog,
    mod_filter: usize,
) -> dekan_core::mods::ModCatalog {
    let categories = model::import_categories();
    let Some(&want) = mod_filter.checked_sub(1).and_then(|i| categories.get(i)) else {
        return available.clone();
    };
    let mut out = dekan_core::mods::ModCatalog::default();
    match want {
        dekan_core::mods::ModCategory::Skin => out.skin.clone_from(&available.skin),
        dekan_core::mods::ModCategory::Map => out.map.clone_from(&available.map),
        dekan_core::mods::ModCategory::Font => out.font.clone_from(&available.font),
        dekan_core::mods::ModCategory::Announcer => out.announcer.clone_from(&available.announcer),
        other => {
            out.others = available
                .others
                .iter()
                .filter(|e| e.category == other)
                .cloned()
                .collect();
        }
    }
    out
}
