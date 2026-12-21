pub mod mango;
pub mod mock;
pub mod niri;

use std::collections::HashSet;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};

use crate::model::{Geometry, WindowEntry, WindowState, WorkspaceId, WorkspaceKind};

#[derive(Debug, Clone, Copy, Default)]
pub struct Capabilities {
    /// Backend exposes ordered columns (niri).
    pub columns: bool,
    /// Backend can place floating windows at saved coordinates.
    pub floating_geometry: bool,
    /// Backend exposes named workspaces.
    pub named_workspaces: bool,
    /// Backend can reorder windows within a workspace.
    pub reorder: bool,
}

#[derive(Debug, Clone)]
pub struct Output {
    pub name: String,
    pub focused: bool,
}

#[derive(Debug, Clone)]
pub struct WorkspaceInfo {
    pub id: WorkspaceId,
    pub monitor: String,
    pub focused: bool,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct WindowInfo {
    pub id: u64,
    pub pid: Option<u32>,
    pub app_id: String,
    pub title: String,
    pub monitor: String,
    pub workspace: WorkspaceId,
    pub geometry: Option<Geometry>,
    pub floating: bool,
    pub fullscreen: bool,
    pub focused: bool,
    /// Placement order hint within the workspace.
    pub order: u32,
    /// 1-based column index when the backend exposes columns.
    pub column: Option<u32>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub outputs: Vec<Output>,
    pub workspaces: Vec<WorkspaceInfo>,
    pub windows: Vec<WindowInfo>,
}

impl Snapshot {
    pub fn window(&self, id: u64) -> Option<&WindowInfo> {
        self.windows.iter().find(|w| w.id == id)
    }

    pub fn focused_workspace(&self) -> Option<&WorkspaceInfo> {
        self.workspaces
            .iter()
            .find(|w| w.focused)
            .or_else(|| self.workspaces.iter().find(|w| w.active))
    }

    pub fn focused_output(&self) -> Option<&str> {
        self.outputs
            .iter()
            .find(|o| o.focused)
            .map(|o| o.name.as_str())
    }

    pub fn has_output(&self, name: &str) -> bool {
        self.outputs.iter().any(|o| o.name == name)
    }

    pub fn has_workspace(&self, id: &WorkspaceId) -> bool {
        self.workspaces.iter().any(|w| &w.id == id)
    }
}

#[derive(Debug, Clone)]
pub struct Placement {
    pub workspace: WorkspaceId,
    pub monitor: String,
    pub geometry: Option<Geometry>,
    pub state: WindowState,
    pub order: u32,
    pub column: Option<u32>,
}

pub struct Spawned {
    pub pid: u32,
    pub command: Vec<String>,
    /// Kept so restore can detect single-instance apps that exit immediately
    /// after forwarding to an already-running process.
    pub child: Option<std::process::Child>,
}

impl Spawned {
    pub fn child_mut(&mut self) -> Option<&mut std::process::Child> {
        self.child.as_mut()
    }
}

pub trait Backend {
    fn name(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn snapshot(&self) -> Result<Snapshot>;

    /// Resolve a user-supplied workspace/tag target string into a concrete WorkspaceId.
    fn resolve_workspace(&self, snapshot: &Snapshot, input: &str) -> Result<WorkspaceId>;

    /// Check that a target workspace/tag is valid without mutating compositor state.
    fn validate_workspace(
        &self,
        _snapshot: &Snapshot,
        _workspace: &WorkspaceId,
        _monitor: &str,
    ) -> Result<()> {
        Ok(())
    }

    /// Make sure a target workspace/tag exists before windows are moved there.
    fn ensure_workspace(
        &self,
        snapshot: &Snapshot,
        workspace: &WorkspaceId,
        monitor: &str,
    ) -> Result<()>;

    /// Place an already-open window on its target workspace/tag/monitor.
    fn place(&self, window: &WindowInfo, placement: &Placement) -> Result<()>;

    /// Launch a saved window detached from the CLI process.
    fn spawn_detached(
        &self,
        entry: &WindowEntry,
        argv: &[String],
        cwd: Option<&std::path::Path>,
    ) -> Result<Spawned> {
        if argv.is_empty() {
            bail!("no launch command for {}", entry.app_id);
        }
        let mut command = Command::new(&argv[0]);
        command.args(&argv[1..]);
        if let Some(cwd) = cwd {
            if cwd.is_dir() {
                command.current_dir(cwd);
            }
        }
        command
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        unsafe {
            command.pre_exec(|| {
                // Start a new session so the app survives the CLI and owns no controlling tty.
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = command
            .spawn()
            .with_context(|| format!("failed to spawn {}", argv.join(" ")))?;
        Ok(Spawned {
            pid: child.id(),
            command: argv.to_vec(),
            child: Some(child),
        })
    }
}

/// Poll the compositor until a new window matching `entry` appears.
///
/// If `child` exits while waiting (typical for single-instance apps that
/// forward to a running process), the wait is shortened to `exit_grace` so the
/// caller can fall back to an existing window quickly instead of waiting out
/// the full timeout.
pub fn wait_for_new_window(
    backend: &dyn Backend,
    entry: &WindowEntry,
    known_ids: &HashSet<u64>,
    timeout: Duration,
    mut child: Option<&mut std::process::Child>,
    exit_grace: Duration,
) -> Result<Option<WindowInfo>> {
    let deadline = Instant::now() + timeout;
    let mut effective_deadline = deadline;
    let mut child_exited = false;
    let app_id = entry.app_id.to_lowercase();
    let title = entry.title.as_deref().unwrap_or("").to_lowercase();
    loop {
        let snapshot = backend
            .snapshot()
            .context("failed to query compositor while waiting for window")?;
        let mut candidates: Vec<&WindowInfo> = snapshot
            .windows
            .iter()
            .filter(|w| !known_ids.contains(&w.id) && w.app_id.to_lowercase() == app_id)
            .collect();
        if !candidates.is_empty() {
            // Prefer a window whose title matches or overlaps the saved title.
            candidates.sort_by_key(|w| {
                let wt = w.title.to_lowercase();
                let exact = wt == title;
                let contains = !title.is_empty() && (wt.contains(&title) || title.contains(&wt));
                (!exact, !contains, w.id)
            });
            return Ok(Some(candidates[0].clone()));
        }
        if !child_exited {
            if let Some(child) = child.as_deref_mut() {
                if let Ok(Some(_)) = child.try_wait() {
                    child_exited = true;
                    effective_deadline = effective_deadline.min(Instant::now() + exit_grace);
                }
            }
        }
        if Instant::now() >= effective_deadline {
            return Ok(None);
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

pub fn known_window_ids(backend: &dyn Backend) -> Result<HashSet<u64>> {
    Ok(backend
        .snapshot()?
        .windows
        .into_iter()
        .map(|w| w.id)
        .collect())
}

/// Pick the backend from an explicit name or the environment.
pub fn open_backend(explicit: Option<&str>) -> Result<Box<dyn Backend>> {
    match explicit {
        Some("niri") => Ok(Box::new(niri::NiriBackend::connect()?)),
        Some("mango") => Ok(Box::new(mango::MangoBackend::new()?)),
        Some("mock") => Ok(Box::new(mock::MockBackend::from_env()?)),
        None | Some("auto") => {
            if std::env::var("NIRI_SOCKET")
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            {
                Ok(Box::new(niri::NiriBackend::connect()?))
            } else if std::env::var("MANGO_INSTANCE_SIGNATURE")
                .map(|v| !v.is_empty())
                .unwrap_or(false)
            {
                Ok(Box::new(mango::MangoBackend::new()?))
            } else {
                Err(anyhow!(
                    "no supported compositor detected (set NIRI_SOCKET or MANGO_INSTANCE_SIGNATURE, or pass --backend)"
                ))
            }
        }
        Some(other) => bail!("unknown backend '{other}' (expected auto, niri, mango, mock)"),
    }
}

pub fn backend_available(name: &str) -> bool {
    match name {
        "niri" => std::env::var("NIRI_SOCKET")
            .map(|v| !v.is_empty())
            .unwrap_or(false),
        "mango" => std::env::var("MANGO_INSTANCE_SIGNATURE")
            .map(|v| !v.is_empty())
            .unwrap_or(false),
        "mock" => true,
        _ => false,
    }
}

pub fn workspace_kind_name(kind: &WorkspaceKind) -> &'static str {
    match kind {
        WorkspaceKind::Tag => "tag",
        WorkspaceKind::Workspace => "workspace",
        WorkspaceKind::Index => "index",
    }
}
