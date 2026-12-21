use std::collections::HashSet;
use std::fs;
use std::path::PathBuf;

use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};

use crate::backend::{Backend, Snapshot, WindowInfo};
use crate::model::{
    Config, Geometry, Session, SessionScope, WindowEntry, WindowState, WorkspaceId, SCHEMA_VERSION,
};
use crate::rules::{Ruleset, WindowSubject};
use crate::storage::unix_now;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureScope {
    Current,
    All,
    Monitor(String),
    Workspace {
        target: String,
        monitor: Option<String>,
    },
}

impl CaptureScope {
    pub fn to_session_scope(&self) -> SessionScope {
        match self {
            CaptureScope::Current => SessionScope {
                kind: "current".into(),
                value: None,
            },
            CaptureScope::All => SessionScope {
                kind: "all".into(),
                value: None,
            },
            CaptureScope::Monitor(m) => SessionScope {
                kind: "monitor".into(),
                value: Some(m.clone()),
            },
            CaptureScope::Workspace { target, monitor } => SessionScope {
                kind: "workspace".into(),
                value: Some(match monitor {
                    Some(m) => format!("{target}@{m}"),
                    None => target.clone(),
                }),
            },
        }
    }

    pub fn label(&self) -> String {
        match self {
            CaptureScope::Current => "current".into(),
            CaptureScope::All => "all".into(),
            CaptureScope::Monitor(m) => format!("monitor:{m}"),
            CaptureScope::Workspace { target, monitor } => match monitor {
                Some(m) => format!("workspace:{target}@{m}"),
                None => format!("workspace:{target}"),
            },
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppCandidate {
    pub id: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pid: Option<u32>,
    pub app_id: String,
    pub title: String,
    pub exe: String,
    pub launch: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    pub monitor: String,
    pub workspace: WorkspaceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    pub state: WindowState,
    /// Whether global rules currently include this window.
    pub included: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub matched_rule: Option<String>,
}

fn process_metadata(pid: Option<u32>) -> (Option<PathBuf>, Vec<String>, Option<PathBuf>) {
    let Some(pid) = pid else {
        return (None, Vec::new(), None);
    };
    let base = PathBuf::from(format!("/proc/{pid}"));
    let exe = fs::read_link(base.join("exe")).ok();
    let cwd = fs::read_link(base.join("cwd")).ok();
    let launch = fs::read(base.join("cmdline"))
        .map(|bytes| {
            bytes
                .split(|b| *b == 0)
                .filter(|part| !part.is_empty())
                .map(|part| String::from_utf8_lossy(part).to_string())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let launch = normalize_launch(launch, exe.as_deref());
    (exe, launch, cwd)
}

/// Chromium/Electron apps overwrite their argv memory with a single process title
/// (for example "/opt/vivaldi/vivaldi-bin --password-store=..."). /proc/<pid>/cmdline
/// then yields one string instead of separate arguments. If that string starts with
/// the executable path, split it back into argv on whitespace.
fn normalize_launch(launch: Vec<String>, exe: Option<&std::path::Path>) -> Vec<String> {
    if launch.len() == 1 && launch[0].chars().any(char::is_whitespace) {
        let parts: Vec<&str> = launch[0].split_whitespace().collect();
        if let Some(first) = parts.first() {
            let first_path = std::path::Path::new(first);
            let starts_with_exe = exe
                .map(|e| e == first_path || e.to_string_lossy() == *first)
                .unwrap_or(false);
            if starts_with_exe || first_path.is_absolute() && first_path.exists() {
                return parts.into_iter().map(str::to_string).collect();
            }
        }
    }
    launch
}

fn focus_context(
    backend: &dyn Backend,
    snapshot: &Snapshot,
) -> Result<(Option<String>, Option<WorkspaceId>)> {
    let focused_output = snapshot.focused_output().map(str::to_string);
    let focused_ws = snapshot
        .workspaces
        .iter()
        .find(|w| {
            w.focused
                && focused_output
                    .as_deref()
                    .map(|m| w.monitor == m)
                    .unwrap_or(true)
        })
        .or_else(|| {
            focused_output.as_deref().and_then(|m| {
                snapshot
                    .workspaces
                    .iter()
                    .find(|w| w.monitor == m && w.active)
            })
        })
        .map(|w| w.id.clone());
    if focused_output.is_some() && focused_ws.is_some() {
        return Ok((focused_output, focused_ws));
    }
    // Fall back to the focused window's location.
    if let Some(win) = snapshot.windows.iter().find(|w| w.focused) {
        return Ok((Some(win.monitor.clone()), Some(win.workspace.clone())));
    }
    let _ = backend;
    Ok((focused_output, focused_ws))
}

/// Return the focused monitor and workspace, used to order app pickers.
pub fn current_focus(backend: &dyn Backend) -> Result<(Option<String>, Option<WorkspaceId>)> {
    let snapshot = backend.snapshot()?;
    focus_context(backend, &snapshot)
}

/// Windows selected by a capture scope, before rule filtering.
fn windows_in_scope(
    backend: &dyn Backend,
    snapshot: &Snapshot,
    scope: &CaptureScope,
) -> Result<Vec<WindowInfo>> {
    match scope {
        CaptureScope::All => Ok(snapshot.windows.clone()),
        CaptureScope::Monitor(monitor) => {
            if !snapshot.has_output(monitor) {
                bail!("monitor '{monitor}' is not connected");
            }
            Ok(snapshot
                .windows
                .iter()
                .filter(|w| &w.monitor == monitor)
                .cloned()
                .collect())
        }
        CaptureScope::Current => {
            let (monitor, workspace) = focus_context(backend, snapshot)?;
            Ok(snapshot
                .windows
                .iter()
                .filter(|w| {
                    monitor.as_deref().map(|m| w.monitor == m).unwrap_or(true)
                        && workspace
                            .as_ref()
                            .map(|ws| &w.workspace == ws)
                            .unwrap_or(true)
                })
                .cloned()
                .collect())
        }
        CaptureScope::Workspace { target, monitor } => {
            let workspace = backend.resolve_workspace(snapshot, target)?;
            let monitor = match monitor {
                Some(m) => {
                    if !snapshot.has_output(m) {
                        bail!("monitor '{m}' is not connected");
                    }
                    Some(m.clone())
                }
                None => focus_context(backend, snapshot)?.0,
            };
            Ok(snapshot
                .windows
                .iter()
                .filter(|w| {
                    w.workspace == workspace
                        && monitor.as_deref().map(|m| w.monitor == m).unwrap_or(true)
                })
                .cloned()
                .collect())
        }
    }
}

fn subject_for<'a>(window: &'a WindowInfo, exe: &'a str) -> WindowSubject<'a> {
    WindowSubject {
        app_id: &window.app_id,
        title: &window.title,
        exe,
        workspace: &window.workspace.value,
        monitor: &window.monitor,
    }
}

pub fn capture_session(
    backend: &dyn Backend,
    config: &Config,
    name: &str,
    scope: CaptureScope,
    include_apps: &[String],
    exclude_apps: &[String],
) -> Result<Session> {
    capture_session_filtered(
        backend,
        config,
        name,
        scope,
        include_apps,
        exclude_apps,
        None,
    )
}

/// Capture only the windows with the given window ids (plus global rules).
pub fn capture_session_windows(
    backend: &dyn Backend,
    config: &Config,
    name: &str,
    scope: CaptureScope,
    window_ids: &[u64],
) -> Result<Session> {
    let selected: HashSet<u64> = window_ids.iter().copied().collect();
    capture_session_filtered(backend, config, name, scope, &[], &[], Some(&selected))
}

fn capture_session_filtered(
    backend: &dyn Backend,
    config: &Config,
    name: &str,
    scope: CaptureScope,
    include_apps: &[String],
    exclude_apps: &[String],
    include_window_ids: Option<&HashSet<u64>>,
) -> Result<Session> {
    crate::storage::validate_name(name)?;
    let snapshot = backend.snapshot()?;
    let ruleset = Ruleset::compile(&config.rules, config.rules_mode)?;
    let include_set: HashSet<String> = include_apps.iter().map(|s| s.to_lowercase()).collect();
    let exclude_set: HashSet<String> = exclude_apps.iter().map(|s| s.to_lowercase()).collect();

    let mut selected = windows_in_scope(backend, &snapshot, &scope)?;
    selected.sort_by(|a, b| {
        (
            &a.monitor,
            a.workspace.to_string(),
            a.column.unwrap_or(u32::MAX),
            a.order,
            a.id,
        )
            .cmp(&(
                &b.monitor,
                b.workspace.to_string(),
                b.column.unwrap_or(u32::MAX),
                b.order,
                b.id,
            ))
    });

    let mut entries = Vec::new();
    for window in selected {
        if let Some(window_ids) = include_window_ids {
            if !window_ids.contains(&window.id) {
                continue;
            }
        }
        let (exe, launch, cwd) = process_metadata(window.pid);
        let exe_str = exe
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let subject = subject_for(&window, &exe_str);
        let decision = ruleset.evaluate(&subject);
        let app_key = window.app_id.to_lowercase();
        if !decision.included {
            continue;
        }
        if exclude_set.contains(&app_key) {
            continue;
        }
        if !include_set.is_empty() && !include_set.contains(&app_key) {
            continue;
        }
        let state = if window.fullscreen {
            WindowState::Fullscreen
        } else if window.floating {
            WindowState::Floating
        } else {
            WindowState::Tiled
        };
        let geometry = if state == WindowState::Tiled {
            None
        } else {
            window.geometry
        };
        entries.push(WindowEntry {
            app_id: window.app_id.clone(),
            title: if window.title.is_empty() {
                None
            } else {
                Some(window.title.clone())
            },
            exe,
            launch,
            cwd,
            monitor: window.monitor.clone(),
            workspace: window.workspace.clone(),
            geometry,
            state,
            order: 0,
            column: window.column,
            focused: window.focused,
        });
    }

    for (i, entry) in entries.iter_mut().enumerate() {
        entry.order = i as u32;
    }

    Ok(Session {
        schema_version: SCHEMA_VERSION,
        name: name.to_string(),
        saved_at: Some(unix_now()),
        backend: Some(backend.name().to_string()),
        scope: Some(scope.to_session_scope()),
        rules: Vec::new(),
        rules_mode: None,
        windows: entries,
    })
}

/// List windows in a scope for the DMS/TUI app selector.
pub fn list_apps(
    backend: &dyn Backend,
    config: &Config,
    scope: CaptureScope,
) -> Result<Vec<AppCandidate>> {
    let snapshot = backend.snapshot()?;
    let ruleset = Ruleset::compile(&config.rules, config.rules_mode)?;
    let mut selected = windows_in_scope(backend, &snapshot, &scope)?;
    selected.sort_by(|a, b| {
        (
            &a.monitor,
            a.workspace.to_string(),
            a.column.unwrap_or(u32::MAX),
            a.order,
            a.id,
        )
            .cmp(&(
                &b.monitor,
                b.workspace.to_string(),
                b.column.unwrap_or(u32::MAX),
                b.order,
                b.id,
            ))
    });
    let mut apps = Vec::with_capacity(selected.len());
    for window in selected {
        let (exe, launch, cwd) = process_metadata(window.pid);
        let exe_str = exe
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let decision = ruleset.evaluate(&subject_for(&window, &exe_str));
        apps.push(AppCandidate {
            id: window.id,
            pid: window.pid,
            app_id: window.app_id,
            title: window.title,
            exe: exe_str,
            launch,
            cwd,
            monitor: window.monitor,
            workspace: window.workspace,
            geometry: window.geometry,
            state: if window.fullscreen {
                WindowState::Fullscreen
            } else if window.floating {
                WindowState::Floating
            } else {
                WindowState::Tiled
            },
            included: decision.included,
            matched_rule: decision.matched_rule,
        });
    }
    Ok(apps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_process_title_style_cmdline_when_it_starts_with_exe() {
        let launch = vec!["/opt/vivaldi/vivaldi-bin --password-store=kwallet6".to_string()];
        let exe = std::path::Path::new("/opt/vivaldi/vivaldi-bin");
        assert_eq!(
            normalize_launch(launch, Some(exe)),
            vec![
                "/opt/vivaldi/vivaldi-bin".to_string(),
                "--password-store=kwallet6".to_string()
            ]
        );
    }

    #[test]
    fn keeps_regular_cmdline_untouched() {
        let launch = vec![
            "alacritty".to_string(),
            "-e".to_string(),
            "fish".to_string(),
        ];
        assert_eq!(normalize_launch(launch.clone(), None), launch);
        let single = vec!["my app".to_string()];
        assert_eq!(normalize_launch(single.clone(), None), single);
    }
}
