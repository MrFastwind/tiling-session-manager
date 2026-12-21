use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::{json, Value};

use super::{Backend, Capabilities, Output, Placement, Snapshot, WindowInfo, WorkspaceInfo};
use crate::model::{Geometry, WindowState, WorkspaceId, WorkspaceKind};

/// niri backend talking directly to the compositor IPC socket.
pub struct NiriBackend {
    socket_path: PathBuf,
}

impl NiriBackend {
    pub fn connect() -> Result<Self> {
        let path = std::env::var("NIRI_SOCKET")
            .map_err(|_| anyhow!("NIRI_SOCKET is not set; run inside a niri session"))?;
        if path.is_empty() {
            bail!("NIRI_SOCKET is empty");
        }
        Ok(Self {
            socket_path: PathBuf::from(path),
        })
    }

    pub fn from_socket(path: impl Into<PathBuf>) -> Self {
        Self {
            socket_path: path.into(),
        }
    }

    /// Send one JSON request and return the response payload inside Ok(...).
    fn request(&self, request: &Value) -> Result<Value> {
        let mut stream = UnixStream::connect(&self.socket_path).with_context(|| {
            format!(
                "failed to connect to niri socket {}",
                self.socket_path.display()
            )
        })?;
        stream.set_read_timeout(Some(Duration::from_secs(10)))?;
        stream.set_write_timeout(Some(Duration::from_secs(10)))?;
        let mut line = serde_json::to_string(request)?;
        line.push('\n');
        stream.write_all(line.as_bytes())?;
        stream.flush()?;
        let _ = stream.shutdown(std::net::Shutdown::Write);

        let mut reader = BufReader::new(stream);
        let mut reply = String::new();
        reader.read_line(&mut reply)?;
        if reply.trim().is_empty() {
            // Some niri versions keep the connection open; tolerate an empty first read.
            let mut rest = String::new();
            let mut s = reader.into_inner();
            s.read_to_string(&mut rest)?;
            reply = rest;
        }
        let value: Value = serde_json::from_str(reply.trim())
            .with_context(|| format!("invalid niri IPC reply: {}", reply.trim()))?;
        if let Some(err) = value.get("Err") {
            bail!(
                "niri rejected request: {}",
                err.as_str().unwrap_or(&err.to_string())
            );
        }
        value
            .get("Ok")
            .cloned()
            .ok_or_else(|| anyhow!("unexpected niri IPC reply: {value}"))
    }

    fn action(&self, action: Value) -> Result<()> {
        self.request(&json!({ "Action": action }))?;
        Ok(())
    }
}

fn workspace_reference(workspace: &WorkspaceId) -> Result<Value> {
    match workspace.kind {
        WorkspaceKind::Workspace => Ok(json!({ "Name": workspace.value })),
        WorkspaceKind::Index => {
            let n: u8 = workspace
                .value
                .parse()
                .with_context(|| format!("invalid niri workspace index '{}'", workspace.value))?;
            Ok(json!({ "Index": n }))
        }
        WorkspaceKind::Tag => bail!("niri backend does not use tags"),
    }
}

fn niri_workspace_id(idx: u64, name: Option<&str>) -> WorkspaceId {
    match name {
        Some(name) if !name.is_empty() => WorkspaceId::named(name),
        _ => WorkspaceId::index(idx as u32),
    }
}

fn parse_niri_snapshot(
    outputs_value: &Value,
    workspaces_value: &Value,
    windows_value: &Value,
) -> Snapshot {
    let mut workspaces = Vec::new();
    let mut ws_by_id: Vec<(u64, WorkspaceId, String)> = Vec::new();
    if let Some(list) = workspaces_value.get("Workspaces").and_then(Value::as_array) {
        for ws in list {
            let id = ws.get("id").and_then(Value::as_u64).unwrap_or(0);
            let idx = ws.get("idx").and_then(Value::as_u64).unwrap_or(0);
            let name = ws.get("name").and_then(Value::as_str);
            let output = ws
                .get("output")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let workspace_id = niri_workspace_id(idx, name);
            workspaces.push(WorkspaceInfo {
                id: workspace_id.clone(),
                monitor: output.clone(),
                focused: ws
                    .get("is_focused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                active: ws
                    .get("is_active")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            });
            ws_by_id.push((id, workspace_id, output));
        }
    }

    let focused_output = workspaces
        .iter()
        .find(|w| w.focused)
        .map(|w| w.monitor.clone());

    let mut outputs = Vec::new();
    if let Some(map) = outputs_value.get("Outputs").and_then(Value::as_object) {
        for name in map.keys() {
            outputs.push(Output {
                name: name.clone(),
                focused: focused_output.as_deref() == Some(name.as_str()),
            });
        }
    }

    let mut windows = Vec::new();
    if let Some(list) = windows_value.get("Windows").and_then(Value::as_array) {
        for win in list {
            let id = win.get("id").and_then(Value::as_u64).unwrap_or(0);
            let app_id = win
                .get("app_id")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let title = win
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let pid = win
                .get("pid")
                .and_then(Value::as_i64)
                .and_then(|p| u32::try_from(p).ok());
            let ws_id_raw = win.get("workspace_id").and_then(Value::as_u64);
            let Some((_, workspace, monitor)) =
                ws_id_raw.and_then(|raw| ws_by_id.iter().find(|(id, _, _)| *id == raw))
            else {
                continue;
            };
            let floating = win
                .get("is_floating")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let layout = win.get("layout");
            let (column, order) = layout
                .and_then(|l| l.get("pos_in_scrolling_layout"))
                .and_then(Value::as_array)
                .and_then(|pair| {
                    let col = pair.first()?.as_u64()? as u32;
                    let tile = pair.get(1)?.as_u64()? as u32;
                    Some((Some(col), tile))
                })
                .unwrap_or((None, 0));
            let geometry = if floating {
                let pos = layout
                    .and_then(|l| l.get("tile_pos_in_workspace_view"))
                    .and_then(Value::as_array)
                    .and_then(|pair| Some((pair.first()?.as_f64()?, pair.get(1)?.as_f64()?)));
                let size = layout
                    .and_then(|l| l.get("window_size"))
                    .and_then(Value::as_array)
                    .and_then(|pair| {
                        Some((
                            pair.first()?.as_i64()? as i32,
                            pair.get(1)?.as_i64()? as i32,
                        ))
                    });
                match (pos, size) {
                    (Some((x, y)), Some((w, h))) => Some(Geometry {
                        x: x.round() as i32,
                        y: y.round() as i32,
                        width: w.max(0) as u32,
                        height: h.max(0) as u32,
                    }),
                    _ => None,
                }
            } else {
                None
            };
            windows.push(WindowInfo {
                id,
                pid,
                app_id,
                title,
                monitor: monitor.clone(),
                workspace: workspace.clone(),
                geometry,
                floating,
                fullscreen: false,
                focused: win
                    .get("is_focused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                order,
                column,
            });
        }
    }
    Snapshot {
        outputs,
        workspaces,
        windows,
    }
}

impl Backend for NiriBackend {
    fn name(&self) -> &'static str {
        "niri"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            columns: true,
            floating_geometry: false,
            named_workspaces: true,
            reorder: true,
        }
    }

    fn snapshot(&self) -> Result<Snapshot> {
        let outputs_value = self.request(&json!("Outputs"))?;
        let workspaces_value = self.request(&json!("Workspaces"))?;
        let windows_value = self.request(&json!("Windows"))?;
        Ok(parse_niri_snapshot(
            &outputs_value,
            &workspaces_value,
            &windows_value,
        ))
    }

    fn resolve_workspace(&self, snapshot: &Snapshot, input: &str) -> Result<WorkspaceId> {
        let input = input.trim();
        if input.is_empty() {
            bail!("empty workspace target");
        }
        if let Some(rest) = input.strip_prefix("workspace:") {
            if rest.is_empty() {
                bail!("empty workspace name");
            }
            return Ok(WorkspaceId::named(rest));
        }
        if let Some(rest) = input.strip_prefix("name:") {
            if rest.is_empty() {
                bail!("empty workspace name");
            }
            return Ok(WorkspaceId::named(rest));
        }
        if let Some(rest) = input.strip_prefix("index:") {
            let n: u32 = rest
                .parse()
                .with_context(|| format!("invalid index '{rest}'"))?;
            if n == 0 {
                bail!("workspace indices are 1-based");
            }
            return Ok(WorkspaceId::index(n));
        }
        if input.starts_with("tag:") {
            bail!("niri does not use tags; use a workspace name or index");
        }
        if let Ok(n) = input.parse::<u32>() {
            if n == 0 {
                bail!("workspace indices are 1-based");
            }
            return Ok(WorkspaceId::index(n));
        }
        if snapshot
            .workspaces
            .iter()
            .any(|w| w.id.kind == WorkspaceKind::Workspace && w.id.value == input)
        {
            return Ok(WorkspaceId::named(input));
        }
        Ok(WorkspaceId::named(input))
    }

    fn ensure_workspace(
        &self,
        snapshot: &Snapshot,
        workspace: &WorkspaceId,
        _monitor: &str,
    ) -> Result<()> {
        match workspace.kind {
            WorkspaceKind::Workspace => {
                if !snapshot.has_workspace(workspace) {
                    // Focusing a named workspace creates it if it does not exist yet.
                    let reference = workspace_reference(workspace)?;
                    self.action(json!({
                        "FocusWorkspace": { "reference": reference, "skip_animation": true }
                    }))?;
                }
                Ok(())
            }
            WorkspaceKind::Index => Ok(()),
            WorkspaceKind::Tag => bail!("niri backend does not use tags"),
        }
    }

    fn place(&self, window: &WindowInfo, placement: &Placement) -> Result<()> {
        let reference = workspace_reference(&placement.workspace)?;
        if placement.monitor != window.monitor && !placement.monitor.is_empty() {
            self.action(json!({
                "MoveWindowToMonitor": { "id": window.id, "output": placement.monitor }
            }))
            .with_context(|| {
                format!(
                    "failed to move window {} to monitor {}",
                    window.id, placement.monitor
                )
            })?;
        }
        self.action(json!({
            "MoveWindowToWorkspace": {
                "window_id": window.id,
                "reference": reference,
                "focus": false
            }
        }))
        .with_context(|| {
            format!(
                "failed to move window {} to workspace {}",
                window.id, placement.workspace
            )
        })?;

        match placement.state {
            WindowState::Floating => {
                self.action(json!({ "MoveWindowToFloating": { "id": window.id } }))?;
            }
            WindowState::Tiled => {
                self.action(json!({ "MoveWindowToTiling": { "id": window.id } }))?;
            }
            WindowState::Fullscreen => {
                self.action(json!({ "SetWindowFullscreen": { "id": window.id } }))?;
            }
        }

        // Reorder the column to its saved index (1-based) after the window is on its workspace.
        if let Some(column) = placement.column {
            self.action(json!({ "FocusWindow": { "id": window.id } }))?;
            self.action(json!({
                "MoveColumnToIndex": { "index": column as usize, "focus": false }
            }))?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Value {
        let wrapper: Value = serde_json::from_str(name).unwrap();
        wrapper.get("Ok").cloned().unwrap()
    }

    #[test]
    fn parses_snapshot_from_captured_fixture() {
        let outputs = fixture(include_str!("../../tests/fixtures/niri_outputs.json"));
        let workspaces = fixture(include_str!("../../tests/fixtures/niri_workspaces.json"));
        let windows = fixture(include_str!("../../tests/fixtures/niri_windows.json"));
        let snapshot = parse_niri_snapshot(&outputs, &workspaces, &windows);

        assert_eq!(snapshot.outputs.len(), 2);
        assert_eq!(snapshot.focused_output(), Some("DVI-D-1"));
        assert_eq!(snapshot.workspaces.len(), 3);
        assert_eq!(snapshot.workspaces[0].id, WorkspaceId::index(1));
        assert!(snapshot.workspaces[0].focused);
        assert_eq!(snapshot.workspaces[1].id, WorkspaceId::named("work"));

        assert_eq!(snapshot.windows.len(), 3);
        let term = snapshot.window(2).unwrap();
        assert_eq!(term.app_id, "Alacritty");
        assert_eq!(term.monitor, "DVI-D-1");
        assert_eq!(term.workspace, WorkspaceId::index(1));
        assert_eq!(term.column, Some(1));
        assert_eq!(term.order, 1);
        assert!(term.focused);
        assert!(!term.floating);

        let docs = snapshot.window(3).unwrap();
        assert_eq!(docs.workspace, WorkspaceId::named("work"));
        assert_eq!(docs.monitor, "DVI-D-1");

        let float = snapshot.window(4).unwrap();
        assert!(float.floating);
        let geometry = float.geometry.unwrap();
        assert_eq!((geometry.x, geometry.y), (11, 20));
        assert_eq!((geometry.width, geometry.height), (400, 300));
    }

    #[test]
    fn workspace_reference_serializes_like_niri_ipc() {
        assert_eq!(
            workspace_reference(&WorkspaceId::index(2)).unwrap(),
            json!({ "Index": 2 })
        );
        assert_eq!(
            workspace_reference(&WorkspaceId::named("work")).unwrap(),
            json!({ "Name": "work" })
        );
        assert!(workspace_reference(&WorkspaceId::tag(1)).is_err());
    }

    #[test]
    fn resolves_workspace_targets() {
        let backend = NiriBackend::from_socket("/nonexistent");
        let outputs = fixture(include_str!("../../tests/fixtures/niri_outputs.json"));
        let workspaces = fixture(include_str!("../../tests/fixtures/niri_workspaces.json"));
        let windows = fixture(include_str!("../../tests/fixtures/niri_windows.json"));
        let snapshot = parse_niri_snapshot(&outputs, &workspaces, &windows);

        assert_eq!(
            backend.resolve_workspace(&snapshot, "work").unwrap(),
            WorkspaceId::named("work")
        );
        assert_eq!(
            backend.resolve_workspace(&snapshot, "2").unwrap(),
            WorkspaceId::index(2)
        );
        assert_eq!(
            backend
                .resolve_workspace(&snapshot, "workspace:new")
                .unwrap(),
            WorkspaceId::named("new")
        );
        assert_eq!(
            backend.resolve_workspace(&snapshot, "index:3").unwrap(),
            WorkspaceId::index(3)
        );
        assert!(backend.resolve_workspace(&snapshot, "tag:1").is_err());
    }
}
