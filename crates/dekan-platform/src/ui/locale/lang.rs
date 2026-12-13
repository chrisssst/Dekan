use super::i18n::{ENGLISH, TURKISH, Text};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::{OnceLock, RwLock};
use tracing::warn;
const LANGUAGE_FILE: &str = "language.json";
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Language {
    Turkish,
    English,
}
impl Language {
    pub const ALL: [Self; 2] = [Self::Turkish, Self::English];
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::Turkish => "TR",
            Self::English => "EN",
        }
    }
    #[must_use]
    pub fn from_code(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_uppercase().as_str() {
            "TR" => Some(Self::Turkish),
            "EN" => Some(Self::English),
            _ => None,
        }
    }
    #[must_use]
    pub fn from_locale(locale: &str) -> Option<Self> {
        Self::from_code(locale.trim().split(['_', '-']).next()?)
    }
    #[must_use]
    pub fn of_windows() -> Self {
        static CACHED: OnceLock<Language> = OnceLock::new();
        *CACHED.get_or_init(Self::of_system)
    }
    #[cfg(windows)]
    fn of_system() -> Self {
        let id = unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() };
        Self::from_primary_lang_id(id & 0x3ff)
    }
    #[cfg(target_os = "macos")]
    fn of_system() -> Self {
        std::process::Command::new("/usr/bin/defaults")
            .args(["read", "-g", "AppleLocale"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| Self::from_locale(String::from_utf8_lossy(&o.stdout).trim()))
            .unwrap_or(Self::Turkish)
    }
    #[cfg(windows)]
    pub(crate) fn from_primary_lang_id(primary: u16) -> Self {
        match primary {
            0x09 => Self::English,
            _ => Self::Turkish,
        }
    }
    #[must_use]
    pub fn for_locale(locale: Option<&str>) -> Self {
        locale
            .and_then(Self::from_locale)
            .unwrap_or_else(Self::of_windows)
    }
    #[must_use]
    pub fn text(self) -> &'static Text {
        match self {
            Self::Turkish => &TURKISH,
            Self::English => &ENGLISH,
        }
    }
}
#[derive(Debug, Serialize, Deserialize)]
struct SavedLanguage {
    code: String,
}

static ACTIVE_LANGUAGE: RwLock<Option<Language>> = RwLock::new(None);
static USER_OVERRIDE: RwLock<Option<Language>> = RwLock::new(None);
static STORE_DIR: RwLock<Option<PathBuf>> = RwLock::new(None);

pub fn init_language_store(state_dir: &Path) {
    *STORE_DIR.write().unwrap_or_else(|e| e.into_inner()) = Some(state_dir.to_path_buf());
    *USER_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = super::i18n::installed_language();
    let path = state_dir.join(LANGUAGE_FILE);
    if let Ok(raw) = std::fs::read_to_string(&path)
        && let Ok(saved) = serde_json::from_str::<SavedLanguage>(&raw)
        && let Some(lang) = Language::from_code(&saved.code)
    {
        *USER_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = Some(lang);
    }
}

pub fn set_user_language(lang: Language) {
    *USER_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = Some(lang);
    let dir = STORE_DIR
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
        .or_else(|| crate::paths::state_dir().ok());
    if let Some(dir) = dir {
        let payload = SavedLanguage {
            code: lang.code().to_owned(),
        };
        if let Ok(bytes) = serde_json::to_vec_pretty(&payload)
            && let Err(e) = crate::fs::atomic_write(&dir.join(LANGUAGE_FILE), &bytes, true)
        {
            warn!(error = %e, "Could not persist selected language");
        }
    }
}

pub fn clear_user_language() {
    *USER_OVERRIDE.write().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn set_active_locale(locale: &str) {
    match Language::from_locale(locale) {
        Some(lang) => {
            *ACTIVE_LANGUAGE.write().unwrap_or_else(|e| e.into_inner()) = Some(lang);
        }
        None => tracing::debug!(locale, "Unsupported locale; the language is unchanged"),
    }
}

pub fn reset_active_language() {
    *ACTIVE_LANGUAGE.write().unwrap_or_else(|e| e.into_inner()) = None;
}

#[must_use]
pub fn active_language() -> Language {
    if let Some(lang) = *USER_OVERRIDE.read().unwrap_or_else(|e| e.into_inner()) {
        return lang;
    }
    match *ACTIVE_LANGUAGE.read().unwrap_or_else(|e| e.into_inner()) {
        Some(lang) => lang,
        None => Language::of_windows(),
    }
}

#[must_use]
pub fn effective_language(client_locale: Option<&str>) -> Language {
    if let Some(lang) = *USER_OVERRIDE.read().unwrap_or_else(|e| e.into_inner()) {
        return lang;
    }
    Language::for_locale(client_locale)
}

#[must_use]
pub fn text() -> &'static Text {
    active_language().text()
}
