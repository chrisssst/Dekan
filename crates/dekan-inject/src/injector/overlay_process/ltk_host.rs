use std::path::Path;
use std::process::Stdio;

use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;
use tokio::sync::mpsc;
use tracing::{debug, error, info, warn};

use super::eol::HOST_LOCK_CODE;
use super::{OverlayProcess, PatcherSignal};
use crate::error::InjectError;

const LTK_LOG_LEVEL: u32 = 16;
const LTK_OPT_OUT_AH_V1: u32 = 4;

pub(crate) fn format_overlay_prefix(overlay_dir: &Path) -> String {
    let raw = overlay_dir.display().to_string();
    let trimmed = raw.strip_prefix(r"\\?\").unwrap_or(&raw);
    if trimmed.ends_with('\\') || trimmed.ends_with('/') {
        trimmed.to_string()
    } else {
        format!("{trimmed}\\")
    }
}

pub(crate) fn build_stdin_commands(overlay_dir: &Path) -> String {
    let prefix = format_overlay_prefix(overlay_dir);
    format!(
        "config loglevel {LTK_LOG_LEVEL}\nconfig flags {LTK_OPT_OUT_AH_V1}\nconfig prefix {prefix}\nstart scan\n"
    )
}

pub(crate) fn parse_ltk_host_signal(line: &str) -> Option<PatcherSignal> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.contains("host verification failed")
        || trimmed.contains(HOST_LOCK_CODE)
        || lower.contains("refusing_overlay")
        || lower.contains("end of life")
        || lower.contains("setwindowshookex failed")
        || lower.contains("status ") && lower.contains(" failed")
        || lower.contains("fatal")
        || lower.contains("error:")
    {
        return Some(PatcherSignal::Failed);
    }
    if lower.contains("hooked")
        || lower.contains("dll attached")
        || lower.contains("dll init done")
        || lower.contains("patcher attached")
        || lower.contains("redirected")
    {
        return Some(PatcherSignal::Hooked);
    }
    if lower.contains("scanning")
        || lower.contains("waiting for league")
        || lower.contains("status 0.") && lower.contains("scan")
        || lower.contains("armed")
    {
        return Some(PatcherSignal::Armed);
    }
    None
}

pub(super) async fn spawn_ltk_standalone_host(
    host_exe: &Path,
    overlay_dir: &Path,
) -> Result<OverlayProcess, InjectError> {
    let program_str = host_exe.display().to_string();
    if !host_exe.is_file() {
        return Err(InjectError::Process(format!(
            "LTK standalone host not found at '{program_str}'"
        )));
    }

    let mut cmd = Command::new(host_exe);
    cmd.stdin(Stdio::piped());
    cmd.stdout(Stdio::piped());
    cmd.stderr(Stdio::piped());
    cmd.kill_on_drop(true);
    if let Some(dir) = host_exe.parent() {
        cmd.current_dir(dir);
    }
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }

    info!(
        host = %program_str,
        overlay = %overlay_dir.display(),
        "Spawning LTK standalone host"
    );

    let mut child = cmd.spawn().map_err(|e| {
        InjectError::Process(format!(
            "failed to spawn LTK standalone host '{program_str}': {e}"
        ))
    })?;

    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| InjectError::Process("LTK standalone host stdin unavailable".into()))?;
    let commands = build_stdin_commands(overlay_dir);
    stdin.write_all(commands.as_bytes()).await.map_err(|e| {
        InjectError::Process(format!(
            "failed writing commands to LTK standalone host: {e}"
        ))
    })?;
    stdin.flush().await.map_err(|e| {
        InjectError::Process(format!(
            "failed flushing commands to LTK standalone host: {e}"
        ))
    })?;

    let stdout = child.stdout.take();
    let stderr = child.stderr.take();
    let (tx, rx) = mpsc::unbounded_channel();

    let tx_stdout = tx.clone();
    let stdout_reader = stdout.map(|out| {
        tokio::spawn(async move {
            let mut reader = BufReader::new(out);
            let mut line = String::new();
            while let Ok(n) = reader.read_line(&mut line).await {
                if n == 0 {
                    break;
                }
                let trimmed = line.trim();
                debug!(target: "overlay::ltk-host", "{}", trimmed);
                if let Some(signal) = parse_ltk_host_signal(trimmed) {
                    if signal == PatcherSignal::Failed {
                        error!(target: "overlay::ltk-host", line = trimmed, "LTK standalone host reported failure");
                    }
                    let _ = tx_stdout.send(signal); // ignore-ok: dispatch standalone host signal
                }
                line.clear();
            }
        })
    });

    let tx_stderr = tx.clone();
    let stderr_reader = stderr.map(|err| {
        tokio::spawn(async move {
            let mut reader = BufReader::new(err);
            let mut line = String::new();
            while let Ok(n) = reader.read_line(&mut line).await {
                if n == 0 {
                    break;
                }
                let trimmed = line.trim();
                warn!(target: "overlay::ltk-stderr", "{}", trimmed);
                if let Some(signal) = parse_ltk_host_signal(trimmed) {
                    let _ = tx_stderr.send(signal); // ignore-ok: dispatch standalone stderr signal
                }
                line.clear();
            }
        })
    });

    Ok(OverlayProcess::from_subprocess(
        child,
        Some(stdin),
        rx,
        stdout_reader,
        stderr_reader,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stdin_commands_follow_rose_ltk_protocol() {
        let cmds = build_stdin_commands(Path::new(r"\\?\D:\overlay"));
        assert!(cmds.contains("config loglevel 16\n"));
        assert!(cmds.contains("config flags 4\n"));
        assert!(cmds.contains("config prefix D:\\overlay\\\n"));
        assert!(cmds.ends_with("start scan\n"));
    }

    #[test]
    fn parser_maps_scan_hook_and_host_refusal() {
        assert_eq!(
            parse_ltk_host_signal("info: scanning for League of Legends"),
            Some(PatcherSignal::Armed)
        );
        assert_eq!(
            parse_ltk_host_signal("info: dll attached pid=1234"),
            Some(PatcherSignal::Hooked)
        );
        assert_eq!(
            parse_ltk_host_signal("ERROR host verification failed [VRF00000008]"),
            Some(PatcherSignal::Failed)
        );
        assert_eq!(
            parse_ltk_host_signal("status 0.02 failed SetWindowsHookEx failed: 0x00000000"),
            Some(PatcherSignal::Failed)
        );
    }

    #[tokio::test]
    async fn standalone_host_subprocess_receives_protocol_and_signals() {
        let dir = std::env::temp_dir().join(format!(
            "dekan_ltk_host_test_{}_{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        let _ = std::fs::remove_dir_all(&dir); // ignore-ok: clear previous test fixture
        let overlay = dir.join("overlay");
        std::fs::create_dir_all(&overlay).expect("mkdir");
        let script = dir.join("fake_ltk_host.cmd");
        std::fs::write(
            &script,
            "@echo off\r\n\
             echo info: scanning for League of Legends\r\n\
             echo info: dll attached pid=4242\r\n\
             ping -n 3 127.0.0.1 >nul\r\n",
        )
        .expect("write script");

        let mut proc = spawn_ltk_standalone_host(&script, &overlay)
            .await
            .expect("spawn fake ltk host");
        proc.wait_for(PatcherSignal::Armed, std::time::Duration::from_secs(5))
            .await
            .expect("armed");
        proc.wait_for(PatcherSignal::Hooked, std::time::Duration::from_secs(5))
            .await
            .expect("hooked");
        proc.shutdown().await;

        let _ = std::fs::remove_dir_all(&dir); // ignore-ok: cleanup test fixture
    }
}
