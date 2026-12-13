#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod league;
mod os;
mod ui;

pub use league::{client_settings, client_window, game_version, paths, sealed_client};
pub use os::{
    activation, authenticode, autostart, disk, elevation, fs, preferences, process,
    single_instance, user_profile, vault, version, watch,
};
#[cfg(target_os = "macos")]
pub use ui::run_interface_on_main_thread;
pub use ui::{
    clipboard, dialog, hotkey, i18n, notice, overlay_window, panel, party_dialog, shell, star_gate,
    tray, welcome,
};

pub mod error;
