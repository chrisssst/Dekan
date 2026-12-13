use crate::error::InjectError;
use crate::overlay_process::OverlayProcess;
use crate::provider::InjectionProvider;

impl super::InjectionPipeline {
    pub(super) async fn spawn_patcher(
        &self,
        mods: &[String],
    ) -> Result<OverlayProcess, InjectError> {
        InjectionProvider::from_kind(self.config.provider_kind)
            .spawn(&self.config, mods, self.state_tx.clone())
            .await
    }
}
