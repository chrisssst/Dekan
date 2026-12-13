use std::path::{Path, PathBuf};
use std::time::Duration;

use tracing::warn;

use super::session::{ACTIVE_DEKAN_MODS, LTF_SESSION_LOCK, pack_mod_fantome, wait_for_cdp_ready};
use super::{BridgeClient, discover_bridge, ensure_bridge_running};

pub async fn prewarm_custom_mods(tools: &[PathBuf], mods_dir: &Path, mods: &[String]) -> bool {
    let _guard = LTF_SESSION_LOCK.lock().await;
    let result = async {
        let client = ensure_bridge_running(tools, Duration::from_secs(30)).await?;
        wait_for_cdp_ready(&client, Duration::from_secs(25)).await?;
        let staging = dekan_platform::paths::data_dir()
            .map_err(|e| crate::error::InjectError::Process(e.to_string()))?
            .join("staging");
        std::fs::create_dir_all(&staging)?;
        for name in mods {
            let directory = mods_dir.join(name);
            if !directory.is_dir() {
                return Err(crate::error::InjectError::Process(format!(
                    "Prewarm mod directory is missing: {}",
                    directory.display()
                )));
            }
            let archive = staging.join(format!("{name}.fantome"));
            pack_mod_fantome(&directory, &archive)?;
            let imported = client.import_archive(&archive, Some(name)).await?;
            let id = if imported.is_empty() {
                name.clone()
            } else {
                imported
            };
            let mut tracked = ACTIVE_DEKAN_MODS.lock().await;
            if !tracked.contains(&id) {
                tracked.push(id);
            }
        }
        Ok::<(), crate::error::InjectError>(())
    }
    .await;
    if let Err(error) = result {
        warn!(%error, "Could not prewarm custom mods with the Dekan bridge");
        return false;
    }
    true
}

pub async fn shutdown_bridge() {
    let _guard = LTF_SESSION_LOCK.lock().await;
    let Some(endpoint) = discover_bridge(None).await else {
        return;
    };
    let client = BridgeClient::new(endpoint);
    let ids: Vec<_> = ACTIVE_DEKAN_MODS.lock().await.drain(..).collect();
    for id in ids {
        if let Err(error) = client.toggle_mod(&id, false).await {
            warn!(%error, mod_id = id, "Could not disable the temporary Dekan mod");
            continue;
        }
        if let Err(error) = client.uninstall_mod(&id).await {
            warn!(%error, mod_id = id, "Could not remove the temporary Dekan mod");
        }
    }
}
