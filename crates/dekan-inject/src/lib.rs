#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

mod build;
mod injector;

pub use build::{gamedata, mod_compat, overlay, overlay_builder, overlay_cache, wadalign};
pub use injector::{dll_validator, macos_patcher, overlay_process, trust};

pub mod error;
pub mod ltf;
pub mod pipeline;
pub mod provider;
