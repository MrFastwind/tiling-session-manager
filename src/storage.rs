use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::io::AsRawFd;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::config::sessions_dir;
use crate::model::{Session, SCHEMA_VERSION};

/// Exclusive advisory lock on the config directory, released on drop.
pub struct DirLock {
    file: File,
}

impl DirLock {
    pub fn acquire(config_dir: &Path) -> Result<Self> {
        fs::create_dir_all(config_dir)
            .with_context(|| format!("failed to create {}", config_dir.display()))?;
        let path = config_dir.join(".lock");
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(false)
            .open(&path)
            .with_context(|| format!("failed to open {}", path.display()))?;
        let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
        if rc != 0 {
            bail!(
                "failed to lock {}: {}",
                path.display(),
                std::io::Error::last_os_error()
            );
        }
        Ok(Self { file })
    }
}

impl Drop for DirLock {
    fn drop(&mut self) {
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("session name must not be empty");
    }
    if name.len() > 128 {
        bail!("session name is too long (max 128 characters)");
    }
    if name == "." || name == ".." || name.starts_with('.') {
        bail!("session name must not start with a dot");
    }
    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == ' ')
    {
        bail!("session name may only contain letters, digits, '-', '_' and spaces");
    }
    Ok(())
}

pub fn session_path(config_dir: &Path, name: &str) -> Result<PathBuf> {
    validate_name(name)?;
    Ok(sessions_dir(config_dir).join(format!("{name}.toml")))
}

pub fn session_exists(config_dir: &Path, name: &str) -> Result<bool> {
    Ok(session_path(config_dir, name)?.exists())
}

pub fn load_session(config_dir: &Path, name: &str) -> Result<Session> {
    let path = session_path(config_dir, name)?;
    if !path.exists() {
        bail!("session '{name}' does not exist");
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let session: Session =
        toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))?;
    validate_session(&session)?;
    Ok(session)
}

pub fn validate_session(session: &Session) -> Result<()> {
    if session.schema_version != SCHEMA_VERSION {
        bail!(
            "unsupported session schema_version {} (expected {})",
            session.schema_version,
            SCHEMA_VERSION
        );
    }
    validate_name(&session.name)?;
    for (i, rule) in session.rules.iter().enumerate() {
        crate::rules::validate_rule(rule).with_context(|| format!("session rule #{}", i + 1))?;
    }
    for (i, window) in session.windows.iter().enumerate() {
        if window.app_id.trim().is_empty() {
            bail!("window #{} has an empty app_id", i + 1);
        }
        if window.monitor.trim().is_empty() {
            bail!("window #{} has an empty monitor", i + 1);
        }
        if window.workspace.value.trim().is_empty() {
            bail!("window #{} has an empty workspace", i + 1);
        }
    }
    Ok(())
}

pub fn save_session(config_dir: &Path, session: &Session) -> Result<PathBuf> {
    validate_name(&session.name)?;
    validate_session(session)?;
    let dir = sessions_dir(config_dir);
    fs::create_dir_all(&dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let path = dir.join(format!("{}.toml", session.name));
    let text = toml::to_string_pretty(session).context("failed to serialize session")?;
    atomic_write(&path, text.as_bytes())?;
    Ok(path)
}

pub fn list_sessions(config_dir: &Path) -> Result<Vec<Session>> {
    let dir = sessions_dir(config_dir);
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut sessions = Vec::new();
    for entry in fs::read_dir(&dir).with_context(|| format!("failed to read {}", dir.display()))? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("toml") {
            continue;
        }
        let name = path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_string();
        // A broken session file should be visible as an error, not silently hidden.
        let session = load_session(config_dir, &name)
            .with_context(|| format!("invalid session file {}", path.display()))?;
        sessions.push(session);
    }
    sessions.sort_by_key(|s| s.name.to_lowercase());
    Ok(sessions)
}

pub fn delete_session(config_dir: &Path, name: &str) -> Result<()> {
    let path = session_path(config_dir, name)?;
    if !path.exists() {
        bail!("session '{name}' does not exist");
    }
    fs::remove_file(&path).with_context(|| format!("failed to remove {}", path.display()))?;
    Ok(())
}

pub fn rename_session(config_dir: &Path, old: &str, new: &str) -> Result<Session> {
    validate_name(new)?;
    if old == new {
        bail!("old and new session names are the same");
    }
    let mut session = load_session(config_dir, old)?;
    let new_path = session_path(config_dir, new)?;
    if new_path.exists() {
        bail!("session '{new}' already exists");
    }
    session.name = new.to_string();
    save_session(config_dir, &session)?;
    delete_session(config_dir, old)?;
    Ok(session)
}

/// Write through a temporary file in the same directory and rename over the target.
pub fn atomic_write(path: &Path, data: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .context("target path has no parent directory")?;
    fs::create_dir_all(parent).with_context(|| format!("failed to create {}", parent.display()))?;
    let tmp = parent.join(format!(
        ".{}.tmp.{}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("file"),
        std::process::id()
    ));
    {
        let mut file =
            File::create(&tmp).with_context(|| format!("failed to create {}", tmp.display()))?;
        file.write_all(data)
            .with_context(|| format!("failed to write {}", tmp.display()))?;
        file.sync_all()
            .with_context(|| format!("failed to sync {}", tmp.display()))?;
    }
    fs::rename(&tmp, path)
        .with_context(|| format!("failed to rename {} to {}", tmp.display(), path.display()))?;
    Ok(())
}

pub fn unix_now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
