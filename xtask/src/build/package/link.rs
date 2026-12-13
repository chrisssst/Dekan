use std::path::{Path, PathBuf};
use std::time::SystemTime;

pub(crate) struct LinkedLtf {
    public: PathBuf,
    backup: PathBuf,
}

impl LinkedLtf {
    pub(crate) fn link(workspace_root: &Path, ltk_dir: &Path) -> Result<Option<Self>, String> {
        let private = ltk_dir.join("ltf");
        if !private.join("mod.rs").is_file() {
            return Ok(None);
        }
        let public = workspace_root.join("crates/dekan-inject/src/ltf");
        let backup = workspace_root.join("target/ltf-public-stub");
        let linked = Self { public, backup };
        if linked.backup.is_dir() {
            linked.restore()?;
        }
        std::fs::create_dir_all(workspace_root.join("target"))
            .map_err(|e| format!("creating target/: {e}"))?;
        std::fs::rename(&linked.public, &linked.backup)
            .map_err(|e| format!("moving public ltf stub aside: {e}"))?;
        if let Err(e) = copy_touched(&private, &linked.public) {
            let restored = linked.restore();
            return Err(format!("linking private ltf: {e} (restore: {restored:?})"));
        }
        let mod_rs = std::fs::read_to_string(linked.public.join("mod.rs"))
            .map_err(|e| format!("reading linked ltf/mod.rs: {e}"))?;
        if !mod_rs.contains("pub const IS_LINKED: bool = true;") {
            let restored = linked.restore();
            return Err(format!(
                "linked private ltf/mod.rs does not declare IS_LINKED = true (restore: {restored:?})"
            ));
        }
        Ok(Some(linked))
    }

    pub(crate) fn restore(&self) -> Result<(), String> {
        if self.public.exists() {
            std::fs::remove_dir_all(&self.public)
                .map_err(|e| format!("removing linked private ltf: {e}"))?;
        }
        std::fs::rename(&self.backup, &self.public)
            .map_err(|e| format!("restoring public ltf stub: {e}"))?;
        touch_tree(&self.public).map_err(|e| format!("touching public ltf stub: {e}"))
    }
}

impl Drop for LinkedLtf {
    fn drop(&mut self) {
        if self.backup.is_dir()
            && let Err(e) = self.restore()
        {
            eprintln!("[ERROR] {e}");
        }
    }
}

fn copy_touched(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dest.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_touched(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
            touch(&target)?;
        }
    }
    Ok(())
}

fn touch_tree(dir: &Path) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            touch_tree(&entry.path())?;
        } else {
            touch(&entry.path())?;
        }
    }
    Ok(())
}

fn touch(path: &Path) -> std::io::Result<()> {
    std::fs::OpenOptions::new()
        .write(true)
        .open(path)?
        .set_modified(SystemTime::now())
}
