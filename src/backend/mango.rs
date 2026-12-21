use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use super::{Backend, Capabilities, Output, Placement, Snapshot, WindowInfo, WorkspaceInfo};
use crate::model::{Geometry, WindowState, WorkspaceId, WorkspaceKind};

/// MangoWM backend using the `mmsg` IPC helper.
pub struct MangoBackend;

impl MangoBackend {
    pub fn new() -> Result<Self> {
        let socket = std::env::var("MANGO_INSTANCE_SIGNATURE").map_err(|_| {
            anyhow!("MANGO_INSTANCE_SIGNATURE is not set; run inside a MangoWM session")
        })?;
        if socket.is_empty() {
            bail!("MANGO_INSTANCE_SIGNATURE is empty");
        }
        Ok(Self)
    }

    fn mmsg(&self, args: &[String]) -> Result<Value> {
        let output = Command::new("mmsg")
            .args(args)
            .output()
            .context("failed to run mmsg (is MangoWM's IPC tool installed?)")?;
        let stdout = String::from_utf8_lossy(&output.stdout);
        let trimmed = stdout.trim();
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            bail!(
                "mmsg {} failed: {} {}",
                args.join(" "),
                stderr.trim(),
                trimmed
            );
        }
        let value: Value = serde_json::from_str(trimmed)
            .with_context(|| format!("invalid mmsg JSON reply: {trimmed}"))?;
        Ok(value)
    }

    fn dispatch(&self, fields: &str, client_id: Option<u64>) -> Result<()> {
        let mut args = vec!["dispatch".to_string(), fields.to_string()];
        if let Some(id) = client_id {
            args.push(format!("client,{id}"));
        }
        let reply = self.mmsg(&args)?;
        if let Some(error) = reply.get("error").and_then(Value::as_str) {
            bail!("mmsg dispatch {fields} failed: {error}");
        }
        Ok(())
    }
}

fn tag_number(workspace: &WorkspaceId) -> Result<u32> {
    match workspace.kind {
        WorkspaceKind::Tag => {
            let n: u32 = workspace
                .value
                .parse()
                .with_context(|| format!("invalid mango tag '{}'", workspace.value))?;
            if n == 0 {
                bail!("mango tags are 1-based");
            }
            Ok(n)
        }
        _ => bail!("mango backend only supports tag workspaces"),
    }
}

fn parse_mango_snapshot(monitors: &Value, all_tags: &Value, clients: &Value) -> Snapshot {
    let mut outputs = Vec::new();
    let mut focused_monitor: Option<String> = None;
    if let Some(list) = monitors.get("monitors").and_then(Value::as_array) {
        for monitor in list {
            let name = monitor
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let focused = monitor
                .get("active")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if focused && focused_monitor.is_none() {
                focused_monitor = Some(name.clone());
            }
            outputs.push(Output { name, focused });
        }
    }

    let mut workspaces = Vec::new();
    if let Some(list) = all_tags.get("all_tags").and_then(Value::as_array) {
        for monitor_entry in list {
            let monitor = monitor_entry
                .get("monitor")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if let Some(tags) = monitor_entry.get("tags").and_then(Value::as_array) {
                for tag in tags {
                    let index = tag.get("index").and_then(Value::as_u64).unwrap_or(0) as u32;
                    let active = tag
                        .get("is_active")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let focused = active && focused_monitor.as_deref() == Some(monitor.as_str());
                    workspaces.push(WorkspaceInfo {
                        id: WorkspaceId::tag(index),
                        monitor: monitor.clone(),
                        focused,
                        active,
                    });
                }
            }
        }
    }

    let mut windows = Vec::new();
    if let Some(list) = clients.get("clients").and_then(Value::as_array) {
        for (idx, client) in list.iter().enumerate() {
            let id = client.get("id").and_then(Value::as_u64).unwrap_or(0);
            let app_id = client
                .get("appid")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let title = client
                .get("title")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let pid = client
                .get("pid")
                .and_then(Value::as_i64)
                .and_then(|p| u32::try_from(p).ok());
            let monitor = client
                .get("monitor")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            let tags = client
                .get("tags")
                .and_then(Value::as_array)
                .map(|tags| {
                    tags.iter()
                        .filter_map(|t| t.as_u64())
                        .filter(|t| *t > 0)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            let Some(tag) = tags.first() else {
                // Scratchpad or special-tag window without a regular tag.
                continue;
            };
            let x = client.get("x").and_then(Value::as_i64).unwrap_or(0) as i32;
            let y = client.get("y").and_then(Value::as_i64).unwrap_or(0) as i32;
            let width = client.get("width").and_then(Value::as_u64).unwrap_or(0) as u32;
            let height = client.get("height").and_then(Value::as_u64).unwrap_or(0) as u32;
            let floating = client
                .get("is_floating")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let fullscreen = client
                .get("is_fullscreen")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            windows.push(WindowInfo {
                id,
                pid,
                app_id,
                title,
                monitor: monitor.clone(),
                workspace: WorkspaceId::tag(*tag as u32),
                geometry: Some(Geometry {
                    x,
                    y,
                    width,
                    height,
                }),
                floating,
                fullscreen,
                focused: client
                    .get("is_focused")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
                order: idx as u32,
                column: None,
            });
        }
    }
    Snapshot {
        outputs,
        workspaces,
        windows,
    }
}

impl Backend for MangoBackend {
    fn name(&self) -> &'static str {
        "mango"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            columns: false,
            floating_geometry: true,
            named_workspaces: false,
            reorder: false,
        }
    }

    fn snapshot(&self) -> Result<Snapshot> {
        let monitors = self.mmsg(&["get".into(), "all-monitors".into()])?;
        let all_tags = self.mmsg(&["get".into(), "all-tags".into()])?;
        let clients = self.mmsg(&["get".into(), "all-clients".into()])?;
        Ok(parse_mango_snapshot(&monitors, &all_tags, &clients))
    }

    fn resolve_workspace(&self, _snapshot: &Snapshot, input: &str) -> Result<WorkspaceId> {
        let input = input.trim();
        if input.is_empty() {
            bail!("empty workspace target");
        }
        let digits = if let Some(rest) = input.strip_prefix("tag:") {
            rest
        } else if input.starts_with("workspace:") || input.starts_with("index:") {
            bail!("mango only supports numeric tags, got '{input}'");
        } else {
            input
        };
        let n: u32 = digits
            .parse()
            .with_context(|| format!("mango tags are numeric, got '{input}'"))?;
        if n == 0 {
            bail!("mango tags are 1-based");
        }
        Ok(WorkspaceId::tag(n))
    }

    fn validate_workspace(
        &self,
        snapshot: &Snapshot,
        workspace: &WorkspaceId,
        monitor: &str,
    ) -> Result<()> {
        let tag = tag_number(workspace)?;
        if !snapshot.has_output(monitor) {
            bail!("monitor '{monitor}' is not connected");
        }
        let max_tag = snapshot
            .workspaces
            .iter()
            .filter(|w| w.monitor == monitor)
            .filter_map(|w| w.id.numeric_value())
            .max()
            .unwrap_or(0);
        if max_tag > 0 && tag > max_tag {
            bail!("monitor '{monitor}' only has tags 1..={max_tag}");
        }
        Ok(())
    }

    fn ensure_workspace(
        &self,
        snapshot: &Snapshot,
        workspace: &WorkspaceId,
        monitor: &str,
    ) -> Result<()> {
        self.validate_workspace(snapshot, workspace, monitor)
    }

    fn place(&self, window: &WindowInfo, placement: &Placement) -> Result<()> {
        let tag = tag_number(&placement.workspace)?;
        let monitor = &placement.monitor;
        if monitor.is_empty() {
            bail!("mango placement requires a monitor name");
        }
        // tagcrossmon takes a tag mask; a single tag is just its 1-based number.
        self.dispatch(&format!("tagcrossmon,{tag},{monitor}"), Some(window.id))
            .with_context(|| {
                format!(
                    "failed to move window {} to tag {tag} on {monitor}",
                    window.id
                )
            })?;

        let target_floating = placement.state == WindowState::Floating;
        if target_floating != window.floating && placement.state != WindowState::Fullscreen {
            self.dispatch("togglefloating", Some(window.id))?;
        }

        let target_fullscreen = placement.state == WindowState::Fullscreen;
        if target_fullscreen != window.fullscreen {
            self.dispatch("togglefullscreen", Some(window.id))?;
        }

        if target_floating {
            if let Some(geometry) = placement.geometry {
                self.dispatch(
                    &format!("movewin,{},{}", geometry.x, geometry.y),
                    Some(window.id),
                )?;
                if geometry.width > 0 && geometry.height > 0 {
                    self.dispatch(
                        &format!("resizewin,{},{}", geometry.width, geometry.height),
                        Some(window.id),
                    )?;
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(text: &str) -> Value {
        serde_json::from_str(text).unwrap()
    }

    #[test]
    fn parses_snapshot_from_captured_mmsg_fixtures() {
        let monitors = fixture(include_str!("../../tests/fixtures/mango_monitors.json"));
        let tags = fixture(include_str!("../../tests/fixtures/mango_tags.json"));
        let clients = fixture(include_str!("../../tests/fixtures/mango_clients.json"));
        let snapshot = parse_mango_snapshot(&monitors, &tags, &clients);

        assert_eq!(snapshot.outputs.len(), 2);
        assert_eq!(snapshot.focused_output(), Some("DVI-I-1"));
        let focused_ws = snapshot.focused_workspace().unwrap();
        assert_eq!(focused_ws.id, WorkspaceId::tag(2));
        assert_eq!(focused_ws.monitor, "DVI-I-1");

        // Scratchpad window without tags is skipped.
        assert_eq!(snapshot.windows.len(), 2);
        let vivaldi = snapshot.window(5).unwrap();
        assert_eq!(vivaldi.app_id, "vivaldi-stable");
        assert_eq!(vivaldi.workspace, WorkspaceId::tag(2));
        assert_eq!(vivaldi.monitor, "DVI-I-1");
        assert!(vivaldi.focused);
        let geometry = vivaldi.geometry.unwrap();
        assert_eq!((geometry.x, geometry.y), (1922, 727));
        assert_eq!((geometry.width, geometry.height), (1076, 917));
        assert!(snapshot.window(9).is_none());
    }

    #[test]
    fn resolves_tag_targets_only() {
        let backend = MangoBackend;
        let snapshot = Snapshot::default();
        assert_eq!(
            backend.resolve_workspace(&snapshot, "2").unwrap(),
            WorkspaceId::tag(2)
        );
        assert_eq!(
            backend.resolve_workspace(&snapshot, "tag:3").unwrap(),
            WorkspaceId::tag(3)
        );
        assert!(backend.resolve_workspace(&snapshot, "0").is_err());
        assert!(backend.resolve_workspace(&snapshot, "work").is_err());
        assert!(backend
            .resolve_workspace(&snapshot, "workspace:work")
            .is_err());
    }

    #[test]
    fn validates_tag_range_on_monitor() {
        let monitors = fixture(include_str!("../../tests/fixtures/mango_monitors.json"));
        let tags = fixture(include_str!("../../tests/fixtures/mango_tags.json"));
        let clients = fixture(include_str!("../../tests/fixtures/mango_clients.json"));
        let snapshot = parse_mango_snapshot(&monitors, &tags, &clients);
        let backend = MangoBackend;
        assert!(backend
            .validate_workspace(&snapshot, &WorkspaceId::tag(2), "DVI-D-1")
            .is_ok());
        assert!(backend
            .validate_workspace(&snapshot, &WorkspaceId::tag(3), "DVI-D-1")
            .is_err());
        assert!(backend
            .validate_workspace(&snapshot, &WorkspaceId::tag(1), "HDMI-A-1")
            .is_err());
    }
}
