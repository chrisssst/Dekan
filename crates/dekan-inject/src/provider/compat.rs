use std::path::Path;

use dekan_core::state::InjectionStatus;
use tracing::info;

use crate::error::InjectError;
use crate::overlay_process::eol::inspect_standalone_dll;
use crate::pipeline::{InjectionOutcome, PipelineConfig};
use crate::provider::{InjectionProvider, ProviderKind};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProviderStatus {
    Ready,
    LaboratoryOnly { capabilities: Vec<&'static str> },
    Untrusted { reason: String },
    Unsupported { reason: String },
}

pub trait InjectorProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn kind(&self) -> ProviderKind;
    fn check_compatibility(&self, host_path: &Path, dll_path: &Path) -> ProviderStatus;
    fn execute(
        &self,
        config: &PipelineConfig,
        mods: &[String],
        game_pid: u32,
    ) -> impl std::future::Future<Output = Result<InjectionOutcome, InjectError>> + Send;
}

#[derive(Debug, Default)]
pub struct DekanNativeProvider;

impl DekanNativeProvider {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl InjectorProvider for DekanNativeProvider {
    fn name(&self) -> &'static str {
        InjectionProvider::Native.name()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Native
    }

    fn check_compatibility(&self, host_path: &Path, dll_path: &Path) -> ProviderStatus {
        if !host_path.is_file() {
            return ProviderStatus::Unsupported {
                reason: format!("Native host binary not found at {}", host_path.display()),
            };
        }
        if !dll_path.is_file() {
            return ProviderStatus::Unsupported {
                reason: format!("Native DLL binary not found at {}", dll_path.display()),
            };
        }
        ProviderStatus::LaboratoryOnly {
            capabilities: vec![
                "file_redirection",
                "virtual_overlay",
                "ipc_telemetry",
                "native_host",
                "custom_skins",
            ],
        }
    }

    async fn execute(
        &self,
        config: &PipelineConfig,
        mods: &[String],
        game_pid: u32,
    ) -> Result<InjectionOutcome, InjectError> {
        info!(
            provider = self.name(),
            game_pid, "Executing Dekan Native Provider"
        );
        let mut native_config = config.clone();
        native_config.provider_kind = ProviderKind::Native;
        crate::pipeline::InjectionPipeline::new(native_config, None)
            .execute(mods, game_pid)
            .await
    }
}

#[derive(Debug, Default)]
pub struct LtkStandaloneProvider;

impl LtkStandaloneProvider {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl InjectorProvider for LtkStandaloneProvider {
    fn name(&self) -> &'static str {
        InjectionProvider::LtkStandalone.name()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::LtkStandalone
    }

    fn check_compatibility(&self, host_path: &Path, dll_path: &Path) -> ProviderStatus {
        if !host_path.is_file() {
            return ProviderStatus::Unsupported {
                reason: format!("LTK standalone host not found at {}", host_path.display()),
            };
        }
        if !dll_path.is_file() {
            return ProviderStatus::Unsupported {
                reason: format!("LTK standalone DLL not found at {}", dll_path.display()),
            };
        }
        match inspect_standalone_dll(dll_path, Path::new("")) {
            Ok(_) => ProviderStatus::Ready,
            Err(InjectError::HostRefused { code }) => ProviderStatus::Untrusted {
                reason: format!("DLL refuses non-Manager hosts ({code})"),
            },
            Err(e) => ProviderStatus::Unsupported {
                reason: e.to_string(),
            },
        }
    }

    async fn execute(
        &self,
        config: &PipelineConfig,
        mods: &[String],
        game_pid: u32,
    ) -> Result<InjectionOutcome, InjectError> {
        info!(
            provider = self.name(),
            game_pid, "Executing LTK Standalone Provider"
        );
        let mut standalone_config = config.clone();
        standalone_config.provider_kind = ProviderKind::LtkStandalone;
        crate::pipeline::InjectionPipeline::new(standalone_config, None)
            .execute(mods, game_pid)
            .await
    }
}

#[derive(Debug, Default)]
pub struct LtfProvider;

impl LtfProvider {
    #[must_use]
    pub fn new() -> Self {
        Self
    }
}

impl InjectorProvider for LtfProvider {
    fn name(&self) -> &'static str {
        InjectionProvider::Ltf.name()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Ltf
    }

    fn check_compatibility(&self, _host_path: &Path, _dll_path: &Path) -> ProviderStatus {
        if !crate::ltf::IS_LINKED && !cfg!(target_os = "macos") {
            return ProviderStatus::Unsupported {
                reason: "Private LTK bridge module is not linked in this build".into(),
            };
        }
        if crate::ltf::find_manager_manager().is_none() {
            return ProviderStatus::Unsupported {
                reason: "Mod Manager is not installed on this system".into(),
            };
        }
        ProviderStatus::Ready
    }

    async fn execute(
        &self,
        config: &PipelineConfig,
        mods: &[String],
        game_pid: u32,
    ) -> Result<InjectionOutcome, InjectError> {
        info!(
            provider = self.name(),
            game_pid, "Executing LTF Bridge Provider"
        );
        let mut ltf_config = config.clone();
        ltf_config.provider_kind = ProviderKind::Ltf;
        crate::pipeline::InjectionPipeline::new(ltf_config, None)
            .execute(mods, game_pid)
            .await
    }
}

#[derive(Debug, Default)]
pub struct MockProvider {
    pub status_to_return: Option<InjectionStatus>,
}

impl InjectorProvider for MockProvider {
    fn name(&self) -> &'static str {
        InjectionProvider::Mock.name()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::Mock
    }

    fn check_compatibility(&self, _host_path: &Path, _dll_path: &Path) -> ProviderStatus {
        ProviderStatus::Ready
    }

    async fn execute(
        &self,
        _config: &PipelineConfig,
        _mods: &[String],
        _game_pid: u32,
    ) -> Result<InjectionOutcome, InjectError> {
        Ok(InjectionOutcome {
            status: self
                .status_to_return
                .clone()
                .unwrap_or(InjectionStatus::Confirmed),
            overlay: None,
        })
    }
}

pub struct OnDiskProvider;

impl InjectorProvider for OnDiskProvider {
    fn name(&self) -> &'static str {
        InjectionProvider::OnDisk.name()
    }

    fn kind(&self) -> ProviderKind {
        ProviderKind::OnDisk
    }

    fn check_compatibility(&self, _host_path: &Path, _dll_path: &Path) -> ProviderStatus {
        ProviderStatus::Ready
    }

    async fn execute(
        &self,
        _config: &PipelineConfig,
        _mods: &[String],
        _game_pid: u32,
    ) -> Result<InjectionOutcome, InjectError> {
        Ok(InjectionOutcome {
            status: InjectionStatus::Confirmed,
            overlay: None,
        })
    }
}
