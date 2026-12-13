use std::path::{Path, PathBuf};

use dekan_core::state::StateSender;

use crate::error::InjectError;
use crate::overlay_process::OverlayProcess;
use crate::overlay_process::eol::inspect_standalone_dll;
use crate::pipeline::PipelineConfig;

pub mod compat;
pub mod on_disk;
pub mod selector;

pub use compat::{
    DekanNativeProvider, InjectorProvider, LtfProvider, LtkStandaloneProvider, MockProvider,
    OnDiskProvider, ProviderStatus,
};
pub use selector::{
    ProviderPolicy, ProviderSelection, ProviderSelectionContext, ProviderSelector,
    discover_standalone_pair, policy_from_env,
};

pub const STANDALONE_HOST_EXE: &str = "ltk_patcher_host.exe";
pub const STANDALONE_DLL_FILE: &str = "ltk_patcher_dll.dll";
pub const LTF_LAUNCHER_EXE: &str = "dekan_launcher.exe";
pub const LTF_BRIDGE_DLL: &str = "dekan_bridge.dll";
pub const NATIVE_HOST_EXE: &str = "dekan-br.exe";
pub const NATIVE_DLL_FILE: &str = "dekan-br.dll";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum ProviderKind {
    #[default]
    Ltf,
    LtkStandalone,
    Native,
    MacOs,
    Mock,
    OnDisk,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProviderCapabilities {
    pub builds_own_overlay: bool,
    pub supports_prewarm: bool,
    pub supports_in_client_ui: bool,
    pub live_match_supported: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderDescriptor {
    pub kind: ProviderKind,
    pub name: &'static str,
    pub host_exe: Option<PathBuf>,
    pub dll_path: Option<PathBuf>,
    pub capabilities: ProviderCapabilities,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderHealth {
    Ready(ProviderDescriptor),
    Degraded {
        descriptor: ProviderDescriptor,
        warning: String,
    },
    Unavailable {
        kind: ProviderKind,
        reason: String,
    },
}

impl ProviderHealth {
    #[must_use]
    pub fn descriptor(&self) -> Option<&ProviderDescriptor> {
        match self {
            Self::Ready(d) | Self::Degraded { descriptor: d, .. } => Some(d),
            Self::Unavailable { .. } => None,
        }
    }

    #[must_use]
    pub fn is_usable(&self) -> bool {
        !matches!(self, Self::Unavailable { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InjectionProvider {
    Ltf,
    LtkStandalone,
    Native,
    MacOs,
    Mock,
    OnDisk,
}

impl InjectionProvider {
    #[must_use]
    pub fn from_kind(kind: ProviderKind) -> Self {
        match kind {
            ProviderKind::Ltf => Self::Ltf,
            ProviderKind::LtkStandalone => Self::LtkStandalone,
            ProviderKind::Native => Self::Native,
            ProviderKind::MacOs => Self::MacOs,
            ProviderKind::Mock => Self::Mock,
            ProviderKind::OnDisk => Self::OnDisk,
        }
    }

    #[must_use]
    pub fn kind(self) -> ProviderKind {
        match self {
            Self::Ltf => ProviderKind::Ltf,
            Self::LtkStandalone => ProviderKind::LtkStandalone,
            Self::Native => ProviderKind::Native,
            Self::MacOs => ProviderKind::MacOs,
            Self::Mock => ProviderKind::Mock,
            Self::OnDisk => ProviderKind::OnDisk,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Ltf => "ltf-bridge",
            Self::LtkStandalone => "ltk-standalone",
            Self::Native => "dekan-native",
            Self::MacOs => "macos-macho",
            Self::Mock => "mock",
            Self::OnDisk => "on-disk",
        }
    }

    #[must_use]
    pub fn capabilities(self) -> ProviderCapabilities {
        match self {
            Self::Ltf => ProviderCapabilities {
                builds_own_overlay: false,
                supports_prewarm: crate::ltf::IS_LINKED,
                supports_in_client_ui: crate::ltf::IS_LINKED,
                live_match_supported: true,
            },
            Self::LtkStandalone => ProviderCapabilities {
                builds_own_overlay: true,
                supports_prewarm: false,
                supports_in_client_ui: false,
                live_match_supported: true,
            },
            Self::Native => ProviderCapabilities {
                builds_own_overlay: true,
                supports_prewarm: false,
                supports_in_client_ui: false,
                live_match_supported: false,
            },
            Self::MacOs => ProviderCapabilities {
                builds_own_overlay: false,
                supports_prewarm: false,
                supports_in_client_ui: false,
                live_match_supported: cfg!(target_os = "macos"),
            },
            Self::Mock => ProviderCapabilities {
                builds_own_overlay: false,
                supports_prewarm: false,
                supports_in_client_ui: false,
                live_match_supported: false,
            },
            Self::OnDisk => ProviderCapabilities {
                builds_own_overlay: true,
                supports_prewarm: false,
                supports_in_client_ui: false,
                live_match_supported: true,
            },
        }
    }

    pub fn require_integration(
        self,
        config: &PipelineConfig,
    ) -> Result<(), (&'static str, &'static str)> {
        match self {
            Self::Ltf | Self::LtkStandalone | Self::MacOs => Ok(()),
            Self::Native if config.native_target.is_some() => Ok(()),
            Self::Native => Err((
                "NATIVE_GAME_TARGET_MISSING",
                "the native engine needs the game window target before it can hook the game",
            )),
            Self::OnDisk => Ok(()),
            Self::Mock => Err((
                "MOCK_PROVIDER_NOT_EXECUTABLE",
                "Mock providers cannot execute the production injection pipeline",
            )),
        }
    }

    pub fn validate_binaries(self, config: &PipelineConfig) -> Result<(), InjectError> {
        match self {
            Self::Ltf => {
                if !crate::ltf::IS_LINKED && !cfg!(target_os = "macos") {
                    return Err(InjectError::Process(
                        "Private LTK bridge module is not linked in this build".into(),
                    ));
                }
                if crate::ltf::find_manager_manager().is_none() {
                    return Err(InjectError::Process(
                        "Mod Manager (ltk-manager.exe) is not installed on this system".into(),
                    ));
                }
                Ok(())
            }
            Self::LtkStandalone => {
                let (host_exe, dll_path) = require_host_and_dll(config, "LTK standalone")?;
                verify_existing_files(&[("host", host_exe), ("DLL", dll_path)], "LTK standalone")?;
                inspect_standalone_dll(dll_path, &config.overlay_config.game_dir)?;
                Ok(())
            }
            Self::Native => {
                let (host_exe, dll_path) = require_host_and_dll(config, "Native")?;
                verify_existing_files(&[("host", host_exe), ("DLL", dll_path)], "Native")?;
                for path in [host_exe, dll_path] {
                    crate::trust::verify_native_file(path)?;
                }
                Ok(())
            }
            Self::MacOs => {
                if cfg!(target_os = "macos") {
                    Ok(())
                } else {
                    Err(InjectError::Process(
                        "macOS patcher is only supported on macOS".into(),
                    ))
                }
            }
            Self::OnDisk => Ok(()),
            Self::Mock => Ok(()),
        }
    }

    pub async fn spawn(
        self,
        config: &PipelineConfig,
        mods: &[String],
        state_tx: Option<StateSender>,
    ) -> Result<OverlayProcess, InjectError> {
        match self {
            Self::Ltf => {
                let tools_dirs =
                    dekan_platform::paths::tools_dir_candidates(&config.overlay_config.overlay_dir);
                crate::ltf::spawn_ltf_patcher(
                    &tools_dirs,
                    &config.overlay_config.mods_dir,
                    mods,
                    state_tx,
                )
                .await
            }
            Self::LtkStandalone => {
                let (host_exe, _) = require_host_and_dll(config, "LTK standalone")?;
                OverlayProcess::spawn_ltk_standalone_host(
                    host_exe,
                    &config.overlay_config.overlay_dir,
                )
                .await
            }
            Self::Native => {
                let (host_exe, dll_path) = require_host_and_dll(config, "Native")?;
                let target = config.native_target.as_ref().ok_or_else(|| {
                    InjectError::Process("Native game target not configured".into())
                })?;
                const DEFAULT_PIPE_NAME: &str = r"\\.\pipe\dekan-patcher-pipe";
                OverlayProcess::spawn_native_game_host(
                    host_exe,
                    dll_path,
                    &config.overlay_config.overlay_dir,
                    DEFAULT_PIPE_NAME,
                    &target.window_title,
                    &target.image_name,
                )
                .await
            }
            Self::MacOs => {
                crate::macos_patcher::spawn_macos_patcher(
                    &config.overlay_config.mods_dir,
                    mods,
                    state_tx,
                )
                .await
            }
            Self::OnDisk => crate::provider::on_disk::spawn_on_disk(config, mods, state_tx).await,
            Self::Mock => Err(InjectError::Process(
                "Mock provider cannot spawn a patcher process".into(),
            )),
        }
    }

    pub async fn warmup(self, tools_dirs: &[PathBuf]) {
        if self.capabilities().supports_prewarm {
            crate::ltf::warmup_bridge(tools_dirs).await;
        }
    }

    pub async fn prewarm(self, tools_dirs: &[PathBuf], mods_dir: &Path, mods: &[String]) -> bool {
        if self.capabilities().supports_prewarm {
            crate::ltf::prewarm_custom_mods(tools_dirs, mods_dir, mods).await
        } else {
            false
        }
    }
}

fn require_host_and_dll<'a>(
    config: &'a PipelineConfig,
    label: &str,
) -> Result<(&'a Path, &'a Path), InjectError> {
    let host_exe = config
        .native_host_exe
        .as_deref()
        .ok_or_else(|| InjectError::Process(format!("{label} host path not configured")))?;
    let dll_path = config
        .native_dll_path
        .as_deref()
        .ok_or_else(|| InjectError::Process(format!("{label} DLL path not configured")))?;
    Ok((host_exe, dll_path))
}

fn verify_existing_files(files: &[(&str, &Path)], label: &str) -> Result<(), InjectError> {
    for (what, path) in files {
        if !path.is_file() {
            return Err(InjectError::Process(format!(
                "{label} {what} not found at '{}'",
                path.display()
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
