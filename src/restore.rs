use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::Duration;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;

use crate::backend::{wait_for_new_window, Backend, Placement, WindowInfo};
use crate::model::{Config, Rule, Session, WindowEntry, WorkspaceId, WorkspaceKind};
use crate::rules::{expand_command, Ruleset, WindowSubject};

#[derive(Debug, Clone, Default)]
pub struct RestoreOptions {
    /// Restore every window into the currently focused workspace/tag on the focused monitor.
    pub to_current_workspace: bool,
    pub to_workspace: Option<u32>,
    pub map_ws: Vec<(String, String)>,
    pub to_monitor: Option<String>,
    pub map_monitor: Vec<(String, String)>,
    pub dry_run: bool,
    pub continue_on_error: bool,
    pub timeout: Option<Duration>,
    pub reuse_existing: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreReport {
    pub session: String,
    pub backend: String,
    pub dry_run: bool,
    pub restored: usize,
    pub reused: usize,
    pub planned: usize,
    pub skipped: usize,
    pub failed: usize,
    pub entries: Vec<RestoreEntryReport>,
}

impl RestoreReport {
    pub fn has_failures(&self) -> bool {
        self.failed > 0
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreEntryReport {
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    pub saved_monitor: String,
    pub saved_workspace: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_monitor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target_workspace: Option<String>,
    /// planned | restored | reused | skipped | failed
    pub status: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_id: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

pub fn parse_mapping(raw: &str) -> Result<(String, String)> {
    let Some((from, to)) = raw.split_once('=') else {
        bail!("invalid mapping '{raw}', expected from=to");
    };
    let from = from.trim();
    let to = to.trim();
    if from.is_empty() || to.is_empty() {
        bail!("invalid mapping '{raw}', both sides must be non-empty");
    }
    Ok((from.to_string(), to.to_string()))
}

enum PlanAction {
    Launch {
        argv: Vec<String>,
        cwd: Option<PathBuf>,
    },
    Skip,
    Failed,
}

struct PlannedEntry {
    report_index: usize,
    entry: WindowEntry,
    action: PlanAction,
    placement: Option<Placement>,
}

fn workspace_input(workspace: &WorkspaceId) -> String {
    match workspace.kind {
        WorkspaceKind::Workspace => format!("workspace:{}", workspace.value),
        WorkspaceKind::Tag | WorkspaceKind::Index => workspace.value.clone(),
    }
}

fn apply_numeric_shift(target: &str, offset: i64) -> Result<String> {
    if offset == 0 {
        return Ok(target.to_string());
    }
    let (prefix, digits) = if let Some(rest) = target.strip_prefix("tag:") {
        ("tag:", rest)
    } else if let Some(rest) = target.strip_prefix("index:") {
        ("index:", rest)
    } else if target.chars().all(|c| c.is_ascii_digit()) {
        ("", target)
    } else {
        return Ok(target.to_string());
    };
    let n: i64 = digits
        .parse()
        .with_context(|| format!("invalid numeric workspace target '{target}'"))?;
    let shifted = n + offset;
    if shifted < 1 {
        bail!("workspace target '{target}' shifted below 1 (offset {offset})");
    }
    Ok(format!("{prefix}{shifted}"))
}

pub fn restore_session(
    backend: &dyn Backend,
    config: &Config,
    session: &Session,
    options: &RestoreOptions,
) -> Result<RestoreReport> {
    if options.to_current_workspace
        && (options.to_workspace.is_some()
            || !options.map_ws.is_empty()
            || options.to_monitor.is_some()
            || !options.map_monitor.is_empty())
    {
        bail!(
            "--to-current-workspace cannot be combined with --to-workspace, --map-ws, --to-monitor or --map-monitor"
        );
    }

    let snapshot = backend.snapshot()?;
    let current_target: Option<(WorkspaceId, String)> = if options.to_current_workspace {
        let focused = snapshot
            .focused_workspace()
            .ok_or_else(|| anyhow!("cannot determine the focused workspace/tag"))?;
        Some((focused.id.clone(), focused.monitor.clone()))
    } else {
        None
    };
    let mut rules: Vec<Rule> = session.rules.clone();
    rules.extend(config.rules.iter().cloned());
    let mode = session.rules_mode.unwrap_or(config.rules_mode);
    let ruleset = Ruleset::compile(&rules, mode)?;

    // Numeric shift for --to-workspace: the smallest saved numeric workspace maps to N.
    let numeric_min = session
        .windows
        .iter()
        .filter_map(|w| w.workspace.numeric_value())
        .min();
    let ws_offset: i64 = match (options.to_workspace, numeric_min) {
        (Some(target), Some(min)) => target as i64 - min as i64,
        (Some(_), None) => {
            bail!("--to-workspace needs numeric workspaces/tags in the session, but only named workspaces were saved");
        }
        (None, _) => 0,
    };

    let mut windows = session.windows.clone();
    windows.sort_by_key(|w| w.order);

    let mut planned: Vec<PlannedEntry> = Vec::new();
    let mut reports: Vec<RestoreEntryReport> = Vec::new();

    for entry in windows {
        let exe_str = entry
            .exe
            .as_ref()
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        let title = entry.title.as_deref().unwrap_or("");
        let subject = WindowSubject {
            app_id: &entry.app_id,
            title,
            exe: &exe_str,
            workspace: &entry.workspace.value,
            monitor: &entry.monitor,
        };
        let decision = ruleset.evaluate(&subject);

        let report_index = reports.len();
        let mut report = RestoreEntryReport {
            app_id: entry.app_id.clone(),
            title: entry.title.clone(),
            saved_monitor: entry.monitor.clone(),
            saved_workspace: entry.workspace.to_string(),
            target_monitor: None,
            target_workspace: None,
            status: "planned".into(),
            window_id: None,
            command: None,
            error: None,
        };
        reports.push(report.clone());

        if !decision.included {
            report.status = "skipped".into();
            report.error = decision
                .matched_rule
                .map(|r| format!("excluded by {r}"))
                .or_else(|| Some("excluded by rules".into()));
            reports[report_index] = report;
            planned.push(PlannedEntry {
                report_index,
                entry,
                action: PlanAction::Skip,
                placement: None,
            });
            continue;
        }
        if decision.skip_launch {
            report.status = "skipped".into();
            report.error = Some(
                decision
                    .matched_rule
                    .map(|r| format!("skipped by {r}"))
                    .unwrap_or_else(|| "skipped by rule".into()),
            );
            reports[report_index] = report;
            planned.push(PlannedEntry {
                report_index,
                entry,
                action: PlanAction::Skip,
                placement: None,
            });
            continue;
        }

        let (target_workspace, target_monitor) =
            if let Some((current_workspace, current_monitor)) = &current_target {
                (current_workspace.clone(), current_monitor.clone())
            } else {
                // Resolve target workspace.
                let saved_input = workspace_input(&entry.workspace);
                let mut target_input = decision
                    .workspace
                    .clone()
                    .unwrap_or_else(|| saved_input.clone());
                let mut explicitly_mapped = decision.workspace.is_some();
                for (from, to) in &options.map_ws {
                    if from == &entry.workspace.to_string()
                        || from == &entry.workspace.value
                        || from == &target_input
                    {
                        target_input = to.clone();
                        explicitly_mapped = true;
                        break;
                    }
                }
                if !explicitly_mapped {
                    match apply_numeric_shift(&target_input, ws_offset) {
                        Ok(shifted) => target_input = shifted,
                        Err(err) => {
                            report.status = "failed".into();
                            report.error = Some(err.to_string());
                            reports[report_index] = report;
                            planned.push(PlannedEntry {
                                report_index,
                                entry,
                                action: PlanAction::Failed,
                                placement: None,
                            });
                            continue;
                        }
                    }
                }
                let target_workspace = match backend.resolve_workspace(&snapshot, &target_input) {
                    Ok(ws) => ws,
                    Err(err) => {
                        report.status = "failed".into();
                        report.error = Some(err.to_string());
                        reports[report_index] = report;
                        planned.push(PlannedEntry {
                            report_index,
                            entry,
                            action: PlanAction::Failed,
                            placement: None,
                        });
                        continue;
                    }
                };

                // Resolve target monitor.
                let mut target_monitor = decision
                    .monitor
                    .clone()
                    .unwrap_or_else(|| entry.monitor.clone());
                for (from, to) in &options.map_monitor {
                    if from == &entry.monitor || from == &target_monitor {
                        target_monitor = to.clone();
                        break;
                    }
                }
                if let Some(to_monitor) = &options.to_monitor {
                    target_monitor = to_monitor.clone();
                }
                (target_workspace, target_monitor)
            };
        if !snapshot.has_output(&target_monitor) {
            report.status = "failed".into();
            report.error = Some(format!("monitor '{target_monitor}' is not connected"));
            reports[report_index] = report;
            planned.push(PlannedEntry {
                report_index,
                entry,
                action: PlanAction::Failed,
                placement: None,
            });
            continue;
        }
        if let Err(err) = backend.validate_workspace(&snapshot, &target_workspace, &target_monitor)
        {
            report.status = "failed".into();
            report.error = Some(err.to_string());
            reports[report_index] = report;
            planned.push(PlannedEntry {
                report_index,
                entry,
                action: PlanAction::Failed,
                placement: None,
            });
            continue;
        }

        // Launch command: rule override or saved argv.
        let cwd_override = decision.cwd.clone();
        let argv = match &decision.command {
            Some(cmd) => expand_command(cmd, cwd_override.as_deref().or(entry.cwd.as_deref())),
            None => entry.launch.clone(),
        };
        report.target_monitor = Some(target_monitor.clone());
        report.target_workspace = Some(target_workspace.to_string());
        report.command = Some(argv.clone());
        if argv.is_empty() {
            report.status = "failed".into();
            report.error = Some("no launch command saved for this window".into());
            reports[report_index] = report;
            planned.push(PlannedEntry {
                report_index,
                entry,
                action: PlanAction::Failed,
                placement: None,
            });
            continue;
        }

        let geometry = if target_monitor == entry.monitor {
            entry.geometry
        } else {
            None
        };
        let placement = Placement {
            workspace: target_workspace,
            monitor: target_monitor,
            geometry,
            state: entry.state,
            order: entry.order,
            column: entry.column,
        };
        let cwd = cwd_override.or_else(|| entry.cwd.clone());
        reports[report_index] = report;
        planned.push(PlannedEntry {
            report_index,
            entry,
            action: PlanAction::Launch { argv, cwd },
            placement: Some(placement),
        });
    }

    // Fail fast on plan errors unless the caller asked to continue on error.
    if !options.continue_on_error {
        if let Some(item) = planned
            .iter()
            .find(|item| matches!(item.action, PlanAction::Failed))
        {
            let message = reports[item.report_index]
                .error
                .clone()
                .unwrap_or_else(|| "failed to plan restore".into());
            bail!("{}: {}", reports[item.report_index].app_id, message);
        }
    }

    let timeout = options
        .timeout
        .unwrap_or_else(|| Duration::from_millis(config.restore_timeout_ms));
    let mut known_ids: HashSet<u64> = snapshot.windows.iter().map(|w| w.id).collect();
    // Windows that existed before restore started; only these may be reused.
    let preexisting_ids = known_ids.clone();
    let mut used_reuse: HashSet<u64> = HashSet::new();

    let mut ensured: HashSet<(String, String)> = HashSet::new();
    let mut ensured_error: HashMap<(String, String), String> = HashMap::new();

    for item in &planned {
        let placement = match &item.placement {
            Some(p) => p.clone(),
            None => {
                // Entry never reached placement (skip/failed already recorded).
                continue;
            }
        };
        if options.dry_run {
            reports[item.report_index].status = "planned".into();
            reports[item.report_index].error = None;
            continue;
        }
        let (argv, cwd) = match &item.action {
            PlanAction::Launch { argv, cwd } => (argv.clone(), cwd.clone()),
            PlanAction::Skip | PlanAction::Failed => continue,
        };

        let ensure_key = (placement.workspace.to_string(), placement.monitor.clone());
        if ensured.insert(ensure_key.clone()) {
            if let Err(err) =
                backend.ensure_workspace(&snapshot, &placement.workspace, &placement.monitor)
            {
                ensured_error.insert(ensure_key, err.to_string());
            }
        }
        if let Some(err) =
            ensured_error.get(&(placement.workspace.to_string(), placement.monitor.clone()))
        {
            reports[item.report_index].status = "failed".into();
            reports[item.report_index].error = Some(err.clone());
            if !options.continue_on_error {
                break;
            }
            continue;
        }

        // Optional: reuse an existing window with the same app id before spawning.
        let mut window = None;
        if options.reuse_existing {
            if let Some(existing) =
                find_existing_window(backend, &item.entry, &preexisting_ids, &used_reuse)?
            {
                used_reuse.insert(existing.id);
                window = Some(existing);
            }
        }

        if window.is_none() {
            // Single-instance apps forward to an already-running process and exit
            // without opening a window. If a matching window already exists, allow
            // that case to settle quickly instead of waiting the full timeout.
            let has_existing =
                find_existing_window(backend, &item.entry, &preexisting_ids, &used_reuse)?
                    .is_some();
            let exit_grace = if has_existing {
                Duration::from_millis(1500)
            } else {
                timeout
            };
            let mut spawned = match backend.spawn_detached(&item.entry, &argv, cwd.as_deref()) {
                Ok(s) => s,
                Err(err) => {
                    reports[item.report_index].status = "failed".into();
                    reports[item.report_index].error = Some(err.to_string());
                    if !options.continue_on_error {
                        break;
                    }
                    continue;
                }
            };
            match wait_for_new_window(
                backend,
                &item.entry,
                &known_ids,
                timeout,
                spawned.child_mut(),
                exit_grace,
            ) {
                Ok(Some(found)) => {
                    known_ids.insert(found.id);
                    window = Some(found);
                }
                Ok(None) => {
                    // Fallback for single-instance apps: reuse an already-running
                    // window with the same app id and move it to the target.
                    match find_existing_window(backend, &item.entry, &preexisting_ids, &used_reuse)?
                    {
                        Some(existing) => {
                            used_reuse.insert(existing.id);
                            window = Some(existing);
                        }
                        None => {
                            reports[item.report_index].status = "failed".into();
                            reports[item.report_index].error = Some(format!(
                                "window did not appear within {} ms",
                                timeout.as_millis()
                            ));
                            if !options.continue_on_error {
                                break;
                            }
                            continue;
                        }
                    }
                }
                Err(err) => {
                    reports[item.report_index].status = "failed".into();
                    reports[item.report_index].error = Some(err.to_string());
                    if !options.continue_on_error {
                        break;
                    }
                    continue;
                }
            }
        }

        let window = window.expect("window is set");
        match backend.place(&window, &placement) {
            Ok(()) => {
                reports[item.report_index].status = if used_reuse.contains(&window.id) {
                    "reused".into()
                } else {
                    "restored".into()
                };
                reports[item.report_index].window_id = Some(window.id);
                reports[item.report_index].error = None;
            }
            Err(err) => {
                reports[item.report_index].status = "failed".into();
                reports[item.report_index].window_id = Some(window.id);
                reports[item.report_index].error = Some(err.to_string());
                if !options.continue_on_error {
                    break;
                }
            }
        }
    }

    let count = |status: &str| reports.iter().filter(|r| r.status == status).count();
    Ok(RestoreReport {
        session: session.name.clone(),
        backend: backend.name().to_string(),
        dry_run: options.dry_run,
        restored: count("restored"),
        reused: count("reused"),
        planned: count("planned"),
        skipped: count("skipped"),
        failed: count("failed"),
        entries: reports,
    })
}

/// Find an already-open window matching the entry's app id that was present before
/// restore started and has not been consumed by another entry yet.
fn find_existing_window(
    backend: &dyn Backend,
    entry: &WindowEntry,
    preexisting_ids: &HashSet<u64>,
    used_reuse: &HashSet<u64>,
) -> Result<Option<WindowInfo>> {
    let snapshot = backend.snapshot()?;
    let title = entry.title.as_deref().unwrap_or("").to_lowercase();
    let mut candidates: Vec<&WindowInfo> = snapshot
        .windows
        .iter()
        .filter(|w| {
            preexisting_ids.contains(&w.id)
                && !used_reuse.contains(&w.id)
                && w.app_id.eq_ignore_ascii_case(&entry.app_id)
        })
        .collect();
    candidates.sort_by_key(|w| {
        let wt = w.title.to_lowercase();
        let exact = wt == title;
        let contains = !title.is_empty() && (wt.contains(&title) || title.contains(&wt));
        (!exact, !contains, w.id)
    });
    Ok(candidates.first().map(|w| (*w).clone()))
}
