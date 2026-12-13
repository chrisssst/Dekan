#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::time::Duration;

use dekan_app::ltk_update;
use dekan_app::self_update::{self, Offer, PendingUpdate, StagedSetup};
use dekan_app::update_check;
use dekan_core::phase::GamePhase;
use dekan_core::state::StateReceiver;
use dekan_platform::i18n;
use dekan_platform::single_instance::SingleInstanceGuard;
use dekan_platform::tray::TrayController;
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};

const DISMISS_RETRY: Duration = Duration::from_millis(200);
const DISMISS_ATTEMPTS: u32 = 25;

#[derive(Clone)]
pub struct UpdateOffer {
    pub tray: TrayController,
    pub state_dir: PathBuf,
    pub state_rx: StateReceiver,
    pub pending: PendingUpdate,
    pub shutdown: CancellationToken,
}

pub struct ReadyInstall {
    setup: StagedSetup,
    _held: std::fs::File,
}

pub async fn offer(ctx: UpdateOffer, offer: Offer) {
    let text = i18n::text();
    let version = offer.version.to_string();
    let installed = std::env::current_exe().is_ok_and(|exe| self_update::is_installed_copy(&exe));
    if !installed {
        info!(
            version,
            "This copy was not installed by the setup; only the download page is offered"
        );
        ctx.tray.notify(
            &i18n::fill(text.update_available_title, "version", &version),
            text.update_available_body,
        );
        update_check::remember_notified(&ctx.state_dir, offer.version);
        return;
    }
    match ask(&ctx, &version).await {
        Some(true) => {}
        Some(false) => {
            info!(version, "The user declined the update");
            update_check::remember_notified(&ctx.state_dir, offer.version);
            return;
        }
        None => {
            info!(
                version,
                "The update question closed unanswered (a match started, Dekan exited or the dialog failed); it is asked again later"
            );
            return;
        }
    }
    info!(version, "The user accepted the update");
    if !wait_until(&ctx, self_update::can_install).await {
        return;
    }
    let downloaded = tokio::select! {
        _ = ctx.shutdown.cancelled() => return,
        downloaded = self_update::download(&offer, &ctx.state_dir) => downloaded,
    };
    let setup = match downloaded {
        Ok(setup) => setup,
        Err(e) => {
            if matches!(e, self_update::UpdateError::Untrusted(_)) {
                error!(version, error = %e, "The update failed verification and was discarded; opening the download page");
            } else {
                warn!(version, error = %e, "The update was not downloaded or failed verification; opening the download page");
            }
            ctx.tray
                .notify(text.update_failed_title, text.update_failed_body);
            if let Err(e) = dekan_platform::shell::open_web_page(&update_check::release_page()) {
                warn!(error = %e, "The download page could not be opened");
            }
            return;
        }
    };
    if !wait_until(&ctx, self_update::can_install).await {
        return;
    }
    info!(version, setup = %setup.path.display(), "Update verified; closing Dekan to install it");
    if let Err(e) = ctx.pending.set(setup) {
        error!(version, error = %e, "The verified update could not be handed to the installer step; Dekan stays open");
        ctx.tray
            .notify(text.update_failed_title, text.update_failed_body);
        return;
    }
    ctx.shutdown.cancel();
}

async fn ask(ctx: &UpdateOffer, version: &str) -> Option<bool> {
    let text = i18n::text();
    let title = i18n::fill(text.update_offer_title, "version", version);
    let body = i18n::fill(text.update_offer_body, "version", version);
    ask_dialog(
        ctx,
        title,
        body,
        text.panel_update_download.to_owned(),
        text.notice_btn_no.to_owned(),
    )
    .await
}

pub async fn offer_ltk(ctx: UpdateOffer, installed: String, latest: String) {
    let text = i18n::text();
    let title = i18n::fill(text.ltk_update_title, "latest", &latest);
    let body = i18n::fill(
        &i18n::fill(text.ltk_update_body, "latest", &latest),
        "installed",
        &installed,
    );
    match ask_dialog(
        &ctx,
        title,
        body,
        text.ltk_update_download.to_owned(),
        text.notice_btn_no.to_owned(),
    )
    .await
    {
        Some(true) => {
            info!(
                installed,
                latest, "The user chose to download the newer LTK Manager"
            );
            ltk_update::remember_notified(&ctx.state_dir, &latest);
            if let Err(e) = dekan_platform::shell::open_web_page(ltk_update::LTK_RELEASES_PAGE) {
                warn!(error = %e, "Could not open the LTK Manager download page");
            }
        }
        Some(false) => {
            info!(
                installed,
                latest, "The user declined the LTK Manager update notice"
            );
            ltk_update::remember_notified(&ctx.state_dir, &latest);
        }
        None => {
            info!(
                latest,
                "The LTK Manager update dialog closed unanswered; it will be offered later"
            );
        }
    }
}

async fn ask_dialog(
    ctx: &UpdateOffer,
    title: String,
    body: String,
    confirm: String,
    cancel: String,
) -> Option<bool> {
    let dialog_title = title.clone();
    let mut question = tokio::task::spawn_blocking(move || {
        dekan_platform::notice::ask_action(&title, &body, &confirm, &cancel)
            .unwrap_or_else(|_| dekan_platform::shell::message_box_question(&title, &body))
    });
    let mut state_rx = ctx.state_rx.clone();
    loop {
        tokio::select! {
            answer = &mut question => return match answer {
                Ok(accepted) => Some(accepted),
                Err(e) => {
                    warn!(error = %e, "The update question failed; it is asked again later");
                    None
                }
            },
            _ = ctx.shutdown.cancelled() => break,
            changed = state_rx.changed() => {
                if changed.is_err() || update_check::is_busy(state_rx.borrow().phase) {
                    break;
                }
            }
        }
    }
    for _ in 0..DISMISS_ATTEMPTS {
        if question.is_finished() || dekan_platform::shell::dismiss_question(&dialog_title) {
            break;
        }
        tokio::time::sleep(DISMISS_RETRY).await;
    }
    if tokio::time::timeout(DISMISS_RETRY * DISMISS_ATTEMPTS, question)
        .await
        .is_err()
    {
        warn!("The update question did not close; it stays open until answered");
    }
    None
}

async fn wait_until(ctx: &UpdateOffer, ready: fn(GamePhase) -> bool) -> bool {
    let mut state_rx = ctx.state_rx.clone();
    while !ready(state_rx.borrow_and_update().phase) {
        tokio::select! {
            _ = ctx.shutdown.cancelled() => return false,
            changed = state_rx.changed() => {
                if changed.is_err() {
                    return false;
                }
            }
        }
    }
    true
}

pub fn prepare_install(pending: &PendingUpdate) -> Option<ReadyInstall> {
    let setup = pending.take()?;
    match self_update::open_verified(&setup) {
        Ok(held) => {
            info!(setup = %setup.path.display(), "Starting the installer; it closes this process and opens the new version");
            Some(ReadyInstall { setup, _held: held })
        }
        Err(e) => {
            error!(error = %e, "The downloaded installer no longer matches the signed release; it is not run");
            None
        }
    }
}

pub fn run_installer(install: Option<ReadyInstall>, instance_guard: Option<SingleInstanceGuard>) {
    let Some(install) = install else {
        return;
    };
    drop(instance_guard);
    let mut command = std::process::Command::new(&install.setup.path);
    command.args(self_update::SILENT_INSTALL);
    #[cfg(windows)]
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(std::path::Path::to_path_buf))
    {
        command.raw_arg(format!("/DIR=\"{}\"", dir.display()));
    }
    match command.spawn().and_then(|mut setup| setup.wait()) {
        Ok(status) if status.success() => {}
        Ok(status) => {
            warn!(
                exit_code = status.code(),
                setup = %install.setup.path.display(),
                "The installer stopped before updating, or Windows permission was declined"
            );
            relaunch();
        }
        Err(e) => {
            error!(error = %e, setup = %install.setup.path.display(), "The installer could not be started; Dekan reopens");
            relaunch();
        }
    }
}

fn relaunch() {
    if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).spawn())
    {
        warn!(error = %e, "Dekan could not reopen itself after the update; open it from the Start menu");
    }
}
