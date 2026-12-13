use thiserror::Error;

#[derive(Debug, Error)]
pub enum InjectError {
    #[error("the native engine file {path} is not trusted: {reason}")]
    UntrustedInjector { path: String, reason: String },
    #[error("no injection provider is available: {diagnostics}")]
    ProviderUnavailable { diagnostics: String },
    #[error("the patcher DLL refused this host ({code})")]
    HostRefused { code: String },
    #[error(
        "the standalone patcher DLL expired (limit 0x{dll_limit:08x} < game build 0x{game_timestamp:08x})"
    )]
    DllEolExpired { dll_limit: u32, game_timestamp: u32 },
    #[error("overlay build failed: {0}")]
    Overlay(String),
    #[error("cancelled")]
    Cancelled,
    #[error("the game was already loading for {age_ms}ms; it is not hooked mid-load")]
    GameAlreadyLoading { age_ms: u64 },
    #[error("hook not confirmed after {timeout_ms}ms")]
    HookUnconfirmed { timeout_ms: u64 },
    #[error("the patcher reported that the injection failed")]
    HookFailed,
    #[error("process error: {0}")]
    Process(String),
    #[error("subprocess execution timed out after {timeout_secs}s: {command}")]
    SubprocessTimeout { command: String, timeout_secs: u64 },
    #[error("platform error: {0}")]
    Platform(#[from] dekan_platform::error::PlatformError),
    #[error("zip error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
}
