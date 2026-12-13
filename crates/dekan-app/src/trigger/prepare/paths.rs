use super::*;

pub const LTF_LAUNCHER_EXE: &str = "dekan_launcher.exe";
pub const LTF_BRIDGE_DLL: &str = "dekan_bridge.dll";
pub const NATIVE_HOST_EXE: &str = LTF_LAUNCHER_EXE;
pub const NATIVE_DLL_FILE: &str = LTF_BRIDGE_DLL;

#[derive(Debug, Clone)]
pub struct ResolvedPaths {
    pub tools_dir: PathBuf,
    pub tools_source: ToolsSource,
    pub native_host_exe: PathBuf,
    pub native_dll_path: PathBuf,
    pub library_dir: PathBuf,
    pub mods_dir: PathBuf,
    pub overlay_dir: PathBuf,
    pub state_dir: PathBuf,
    pub game_dir: PathBuf,

    pub mod_roots: Vec<dekan_core::mods::ModRoot>,

    pub custom_mods_root: PathBuf,
}

impl ResolvedPaths {
    pub fn discover() -> Self {
        let app_state_dir = state_dir().unwrap_or_else(|e| {
            let fallback = std::env::temp_dir().join("Dekan_state");
            warn!(error = %e, fallback = %fallback.display(), "State folder could not be resolved; using a temporary one");
            fallback
        });
        let app_data_dir = data_dir().unwrap_or_else(|e| {
            let fallback = std::env::temp_dir().join("Dekan");
            warn!(error = %e, fallback = %fallback.display(), "Data folder could not be resolved; using a temporary one");
            fallback
        });
        Self::discover_in(app_state_dir, app_data_dir)
    }

    pub fn discover_in(app_state_dir: PathBuf, app_data_dir: PathBuf) -> Self {
        let candidate_tools_dirs = tools_dir_candidates(&app_data_dir);
        let (tools_dir, source) = resolve_tools_dir(&candidate_tools_dirs);

        match source {
            ToolsSource::Own => {
                info!(tools = %tools_dir.display(), "Injection tools found in Dekan's own folder");
            }
            ToolsSource::Missing => {
                error!(
                    expected = %tools_dir.display(),
                    "Dekan's injection tools were not found. Reinstall Dekan so {LTF_LAUNCHER_EXE} and \
                     {LTF_BRIDGE_DLL} are in that folder; no skin can be prepared until then"
                );
            }
        }

        let native_host_exe = tools_dir.join(NATIVE_HOST_EXE);
        let native_dll_path = tools_dir.join(NATIVE_DLL_FILE);

        let mut candidate_library_dirs =
            vec![app_data_dir.join("library"), app_data_dir.join("skins")];
        if let Some(tool_lib) = tools_dir.parent().map(|p| p.join("library")) {
            candidate_library_dirs.push(tool_lib);
        }

        let library_dir = candidate_library_dirs
            .iter()
            .find(|p| p.is_dir())
            .cloned()
            .unwrap_or_else(|| candidate_library_dirs[0].clone());

        let game_dir = match dekan_platform::paths::discover_game_dir_with_source() {
            Some((dir, found_by)) => {
                info!(game = %dir.display(), found_by, "League install found");
                dir
            }
            None => {
                warn!(
                    "League install not found yet (client closed and no install registered by the \
                     Riot Client; the discovery reasons are logged at debug, DEKAN_LOG=debug);                      it will be looked up again when a skin is prepared"
                );
                PathBuf::new()
            }
        };

        let overlay_dir = app_data_dir.join("overlay");
        let mods_dir = app_data_dir.join("mods");
        let custom_mods_root = dekan_app::mods_store::dekan_mods_root(&app_data_dir);
        let mod_roots = dekan_app::mods_store::mod_roots(&app_data_dir);

        Self {
            tools_dir,
            tools_source: source,
            native_host_exe,
            native_dll_path,
            library_dir,
            mods_dir,
            overlay_dir,
            state_dir: app_state_dir,
            game_dir,
            mod_roots,
            custom_mods_root,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsSource {
    Own,

    Missing,
}

pub(crate) fn resolve_tools_dir(candidates: &[PathBuf]) -> (PathBuf, ToolsSource) {
    #[cfg(target_os = "macos")]
    {
        let dir = candidates.first().cloned().unwrap_or_default();
        info!(tools = %dir.display(), "Built-in macOS Mach-O engine active");
        return (dir, ToolsSource::Own);
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(dir) = candidates
            .iter()
            .find(|dir| dekan_inject::provider::selector::dir_has_any_valid_pair(dir))
        {
            info!(tools = %dir.display(), "Injection tools found");
            return (dir.clone(), ToolsSource::Own);
        }
        if let Some((host, _)) = dekan_inject::provider::discover_standalone_pair(candidates)
            && let Some(parent) = host.parent()
        {
            info!(tools = %parent.display(), "Standalone LTK patcher tools found");
            return (parent.to_path_buf(), ToolsSource::Own);
        }
        (
            candidates.first().cloned().unwrap_or_default(),
            ToolsSource::Missing,
        )
    }
}

#[cfg_attr(target_os = "macos", allow(unused_variables))]
pub fn required_tool_files(paths: &ResolvedPaths) -> Vec<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        Vec::new()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let standalone_host = paths
            .tools_dir
            .join(dekan_inject::provider::STANDALONE_HOST_EXE);
        let standalone_dll = paths
            .tools_dir
            .join(dekan_inject::provider::STANDALONE_DLL_FILE);
        if paths.native_host_exe.is_file() && paths.native_dll_path.is_file() {
            vec![paths.native_host_exe.clone(), paths.native_dll_path.clone()]
        } else if standalone_host.is_file() && standalone_dll.is_file() {
            vec![standalone_host, standalone_dll]
        } else {
            vec![paths.native_host_exe.clone(), paths.native_dll_path.clone()]
        }
    }
}

pub fn tools_ready(paths: &ResolvedPaths) -> bool {
    required_tool_files(paths).iter().all(|file| file.is_file())
}
