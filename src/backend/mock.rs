use std::sync::{Arc, Mutex};

use anyhow::{bail, Result};

use super::{
    Backend, Capabilities, Output, Placement, Snapshot, Spawned, WindowInfo, WorkspaceInfo,
};
use crate::model::{WindowEntry, WorkspaceId, WorkspaceKind};

#[derive(Default)]
struct MockState {
    snapshot: Snapshot,
    next_id: u64,
    spawns: Vec<Vec<String>>,
    placements: Vec<(u64, Placement)>,
    /// Simulates a single-instance app: the command launches but no new window appears.
    suppress_spawn_windows: bool,
}

/// In-memory backend for tests and dry runs without a compositor.
#[derive(Clone)]
pub struct MockBackend {
    state: Arc<Mutex<MockState>>,
    numeric_kind: WorkspaceKind,
    capabilities: Capabilities,
}

impl MockBackend {
    pub fn new(snapshot: Snapshot) -> Self {
        let next_id = snapshot.windows.iter().map(|w| w.id).max().unwrap_or(0) + 1;
        Self {
            state: Arc::new(Mutex::new(MockState {
                snapshot,
                next_id,
                ..MockState::default()
            })),
            numeric_kind: WorkspaceKind::Index,
            capabilities: Capabilities {
                columns: true,
                floating_geometry: false,
                named_workspaces: true,
                reorder: true,
            },
        }
    }

    /// A MangoWM-like backend that uses tags and exposes floating geometry.
    pub fn new_mango(snapshot: Snapshot) -> Self {
        let mut mock = Self::new(snapshot);
        mock.numeric_kind = WorkspaceKind::Tag;
        mock.capabilities = Capabilities {
            columns: false,
            floating_geometry: true,
            named_workspaces: false,
            reorder: false,
        };
        mock
    }

    pub fn from_env() -> Result<Self> {
        let mut snapshot = Snapshot::default();
        snapshot.outputs.push(Output {
            name: "HEADLESS-1".into(),
            focused: true,
        });
        snapshot.workspaces.push(WorkspaceInfo {
            id: WorkspaceId::index(1),
            monitor: "HEADLESS-1".into(),
            focused: true,
            active: true,
        });
        Ok(Self::new(snapshot))
    }

    pub fn snapshot_now(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot.clone()
    }

    pub fn spawns(&self) -> Vec<Vec<String>> {
        self.state.lock().unwrap().spawns.clone()
    }

    pub fn placements(&self) -> Vec<(u64, Placement)> {
        self.state.lock().unwrap().placements.clone()
    }

    /// Make spawns record the command without creating a new window.
    pub fn suppress_spawn_windows(&self, suppress: bool) {
        self.state.lock().unwrap().suppress_spawn_windows = suppress;
    }
}

impl Backend for MockBackend {
    fn name(&self) -> &'static str {
        "mock"
    }

    fn capabilities(&self) -> Capabilities {
        self.capabilities
    }

    fn snapshot(&self) -> Result<Snapshot> {
        Ok(self.state.lock().unwrap().snapshot.clone())
    }

    fn resolve_workspace(&self, snapshot: &Snapshot, input: &str) -> Result<WorkspaceId> {
        let input = input.trim();
        if let Some(rest) = input.strip_prefix("workspace:") {
            return Ok(WorkspaceId::named(rest));
        }
        if let Some(rest) = input.strip_prefix("index:") {
            let n: u32 = rest.parse()?;
            return Ok(WorkspaceId::index(n));
        }
        if let Some(rest) = input.strip_prefix("tag:") {
            let n: u32 = rest.parse()?;
            return Ok(WorkspaceId::tag(n));
        }
        if let Ok(n) = input.parse::<u32>() {
            return Ok(WorkspaceId {
                kind: self.numeric_kind.clone(),
                value: n.to_string(),
            });
        }
        if snapshot
            .workspaces
            .iter()
            .any(|w| w.id.kind == WorkspaceKind::Workspace && w.id.value == input)
        {
            return Ok(WorkspaceId::named(input));
        }
        match self.numeric_kind {
            WorkspaceKind::Tag => bail!("mango workspaces are numeric tags, got '{input}'"),
            _ => Ok(WorkspaceId::named(input)),
        }
    }

    fn ensure_workspace(
        &self,
        _snapshot: &Snapshot,
        workspace: &WorkspaceId,
        monitor: &str,
    ) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        if !state
            .snapshot
            .workspaces
            .iter()
            .any(|w| &w.id == workspace && w.monitor == monitor)
        {
            state.snapshot.workspaces.push(WorkspaceInfo {
                id: workspace.clone(),
                monitor: monitor.to_string(),
                focused: false,
                active: false,
            });
        }
        Ok(())
    }

    fn place(&self, window: &WindowInfo, placement: &Placement) -> Result<()> {
        let mut state = self.state.lock().unwrap();
        state.placements.push((window.id, placement.clone()));
        if let Some(w) = state
            .snapshot
            .windows
            .iter_mut()
            .find(|w| w.id == window.id)
        {
            w.workspace = placement.workspace.clone();
            w.monitor = placement.monitor.clone();
            w.floating = placement.state == crate::model::WindowState::Floating;
            w.fullscreen = placement.state == crate::model::WindowState::Fullscreen;
            w.geometry = placement.geometry;
            w.column = placement.column;
        }
        Ok(())
    }

    fn spawn_detached(
        &self,
        entry: &WindowEntry,
        argv: &[String],
        _cwd: Option<&std::path::Path>,
    ) -> Result<Spawned> {
        let mut state = self.state.lock().unwrap();
        state.spawns.push(argv.to_vec());
        let id = state.next_id;
        state.next_id += 1;
        if state.suppress_spawn_windows {
            return Ok(Spawned {
                pid: id as u32,
                command: argv.to_vec(),
                child: None,
            });
        }
        let ws = state
            .snapshot
            .focused_workspace()
            .cloned()
            .unwrap_or(WorkspaceInfo {
                id: WorkspaceId::index(1),
                monitor: "HEADLESS-1".into(),
                focused: true,
                active: true,
            });
        let order = state.snapshot.windows.len() as u32;
        state.snapshot.windows.push(WindowInfo {
            id,
            pid: Some(id as u32),
            app_id: entry.app_id.clone(),
            title: entry.title.clone().unwrap_or_default(),
            monitor: ws.monitor.clone(),
            workspace: ws.id,
            geometry: None,
            floating: false,
            fullscreen: false,
            focused: false,
            order,
            column: None,
        });
        Ok(Spawned {
            pid: id as u32,
            command: argv.to_vec(),
            child: None,
        })
    }
}
