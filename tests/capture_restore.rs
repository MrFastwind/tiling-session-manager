use std::path::PathBuf;
use std::time::Duration;

use tsm::backend::mock::MockBackend;
use tsm::backend::{Output, Snapshot, WindowInfo, WorkspaceInfo};
use tsm::capture::{capture_session, capture_session_windows, list_apps, CaptureScope};
use tsm::model::{
    Config, Geometry, Rule, RuleAction, RulesMode, Session, WindowEntry, WindowState, WorkspaceId,
    SCHEMA_VERSION,
};
use tsm::restore::{parse_mapping, restore_session, RestoreOptions};

fn base_snapshot() -> Snapshot {
    Snapshot {
        outputs: vec![
            Output {
                name: "M1".into(),
                focused: true,
            },
            Output {
                name: "M2".into(),
                focused: false,
            },
        ],
        workspaces: vec![
            WorkspaceInfo {
                id: WorkspaceId::index(1),
                monitor: "M1".into(),
                focused: true,
                active: true,
            },
            WorkspaceInfo {
                id: WorkspaceId::index(2),
                monitor: "M1".into(),
                focused: false,
                active: false,
            },
            WorkspaceInfo {
                id: WorkspaceId::index(1),
                monitor: "M2".into(),
                focused: false,
                active: true,
            },
        ],
        windows: vec![
            WindowInfo {
                id: 1,
                pid: None,
                app_id: "Alacritty".into(),
                title: "term".into(),
                monitor: "M1".into(),
                workspace: WorkspaceId::index(1),
                geometry: None,
                floating: false,
                fullscreen: false,
                focused: true,
                order: 1,
                column: Some(1),
            },
            WindowInfo {
                id: 2,
                pid: None,
                app_id: "firefox".into(),
                title: "docs".into(),
                monitor: "M1".into(),
                workspace: WorkspaceId::index(2),
                geometry: None,
                floating: false,
                fullscreen: false,
                focused: false,
                order: 1,
                column: Some(1),
            },
            WindowInfo {
                id: 3,
                pid: None,
                app_id: "pavucontrol".into(),
                title: "volume".into(),
                monitor: "M1".into(),
                workspace: WorkspaceId::index(2),
                geometry: Some(Geometry {
                    x: 10,
                    y: 20,
                    width: 400,
                    height: 300,
                }),
                floating: true,
                fullscreen: false,
                focused: false,
                order: 2,
                column: None,
            },
            WindowInfo {
                id: 4,
                pid: None,
                app_id: "org.telegram.desktop".into(),
                title: "chat".into(),
                monitor: "M2".into(),
                workspace: WorkspaceId::index(1),
                geometry: None,
                floating: false,
                fullscreen: false,
                focused: false,
                order: 1,
                column: Some(1),
            },
        ],
    }
}

fn entry(app_id: &str, monitor: &str, workspace: WorkspaceId, launch: &[&str]) -> WindowEntry {
    WindowEntry {
        app_id: app_id.into(),
        title: Some(format!("{app_id} title")),
        exe: None,
        launch: launch.iter().map(|s| s.to_string()).collect(),
        cwd: None,
        monitor: monitor.into(),
        workspace,
        geometry: None,
        state: WindowState::Tiled,
        order: 0,
        column: None,
        focused: false,
    }
}

fn session_with(mut windows: Vec<WindowEntry>) -> Session {
    for (i, w) in windows.iter_mut().enumerate() {
        w.order = i as u32;
    }
    Session {
        schema_version: SCHEMA_VERSION,
        name: "test".into(),
        saved_at: None,
        backend: Some("mock".into()),
        scope: None,
        rules: vec![],
        rules_mode: None,
        windows,
    }
}

fn test_rule(action: RuleAction, app_id: &str) -> Rule {
    Rule {
        name: Some(format!("{action:?} {app_id}")),
        action,
        match_app_id: Some(app_id.into()),
        match_title: None,
        match_exe: None,
        match_workspace: None,
        match_monitor: None,
        command: None,
        cwd: None,
        workspace: None,
        monitor: None,
    }
}

#[test]
fn capture_current_scope_uses_focused_workspace_and_monitor() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session =
        capture_session(&backend, &config, "work", CaptureScope::Current, &[], &[]).unwrap();
    assert_eq!(session.windows.len(), 1);
    assert_eq!(session.windows[0].app_id, "Alacritty");
    assert_eq!(session.windows[0].monitor, "M1");
    assert_eq!(session.windows[0].workspace, WorkspaceId::index(1));
    assert_eq!(session.scope.as_ref().unwrap().kind, "current");
    assert_eq!(session.backend.as_deref(), Some("mock"));
}

#[test]
fn capture_all_applies_global_rules() {
    let backend = MockBackend::new(base_snapshot());
    let mut config = Config::default();
    config
        .rules
        .push(test_rule(RuleAction::Exclude, "org.telegram.*"));
    let session = capture_session(&backend, &config, "all", CaptureScope::All, &[], &[]).unwrap();
    assert_eq!(session.windows.len(), 3);
    assert!(session
        .windows
        .iter()
        .all(|w| w.app_id != "org.telegram.desktop"));
    let floating = session
        .windows
        .iter()
        .find(|w| w.app_id == "pavucontrol")
        .unwrap();
    assert_eq!(floating.state, WindowState::Floating);
    assert!(floating.geometry.is_some());
}

#[test]
fn capture_honors_include_and_exclude_app_lists() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = capture_session(
        &backend,
        &config,
        "subset",
        CaptureScope::All,
        &["alacritty".into(), "FIREFOX".into()],
        &[],
    )
    .unwrap();
    let ids: Vec<_> = session.windows.iter().map(|w| w.app_id.as_str()).collect();
    assert_eq!(ids, vec!["Alacritty", "firefox"]);

    let session = capture_session(
        &backend,
        &config,
        "without",
        CaptureScope::All,
        &[],
        &["alacritty".into()],
    )
    .unwrap();
    assert_eq!(session.windows.len(), 3);
    assert!(session.windows.iter().all(|w| w.app_id != "Alacritty"));
}

#[test]
fn capture_workspace_and_monitor_scopes() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = capture_session(
        &backend,
        &config,
        "ws2",
        CaptureScope::Workspace {
            target: "2".into(),
            monitor: None,
        },
        &[],
        &[],
    )
    .unwrap();
    let ids: Vec<_> = session.windows.iter().map(|w| w.app_id.as_str()).collect();
    assert_eq!(ids, vec!["firefox", "pavucontrol"]);

    let session = capture_session(
        &backend,
        &config,
        "m2",
        CaptureScope::Monitor("M2".into()),
        &[],
        &[],
    )
    .unwrap();
    assert_eq!(session.windows.len(), 1);
    assert_eq!(session.windows[0].app_id, "org.telegram.desktop");

    assert!(capture_session(
        &backend,
        &config,
        "bad",
        CaptureScope::Monitor("NOPE".into()),
        &[],
        &[]
    )
    .is_err());
}

#[test]
fn list_apps_marks_excluded_windows() {
    let backend = MockBackend::new(base_snapshot());
    let mut config = Config::default();
    config.rules.push(test_rule(RuleAction::Exclude, "firefox"));
    let apps = list_apps(&backend, &config, CaptureScope::All).unwrap();
    assert_eq!(apps.len(), 4);
    let firefox = apps.iter().find(|a| a.app_id == "firefox").unwrap();
    assert!(!firefox.included);
    assert!(firefox.matched_rule.is_some());
    let alacritty = apps.iter().find(|a| a.app_id == "Alacritty").unwrap();
    assert!(alacritty.included);
}

#[test]
fn capture_session_windows_selects_exact_window_ids() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session =
        capture_session_windows(&backend, &config, "picked", CaptureScope::All, &[1, 4]).unwrap();
    let ids: Vec<_> = session.windows.iter().map(|w| w.app_id.as_str()).collect();
    assert_eq!(ids, vec!["Alacritty", "org.telegram.desktop"]);
    assert_eq!(session.scope.as_ref().unwrap().kind, "all");
}

#[test]
fn dry_run_builds_plan_without_spawning() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            dry_run: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert!(report.dry_run);
    assert_eq!(report.planned, 2);
    assert_eq!(report.restored, 0);
    assert!(backend.spawns().is_empty());
    assert!(backend.placements().is_empty());
    assert_eq!(
        report.entries[0].target_workspace.as_deref(),
        Some("index:1")
    );
    assert_eq!(
        report.entries[1].target_workspace.as_deref(),
        Some("index:2")
    );
}

#[test]
fn restore_spawns_and_places_windows() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ]);
    let report = restore_session(&backend, &config, &session, &RestoreOptions::default()).unwrap();
    assert_eq!(report.restored, 2);
    assert_eq!(report.failed, 0);
    assert_eq!(backend.spawns().len(), 2);
    let placements = backend.placements();
    assert_eq!(placements.len(), 2);
    assert_eq!(placements[0].1.workspace, WorkspaceId::index(1));
    assert_eq!(placements[1].1.workspace, WorkspaceId::index(2));
    assert_eq!(placements[0].1.monitor, "M1");
}

#[test]
fn to_workspace_shifts_all_numeric_workspaces() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_workspace: Some(5),
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    let placements = backend.placements();
    assert_eq!(placements[0].1.workspace, WorkspaceId::index(5));
    assert_eq!(placements[1].1.workspace, WorkspaceId::index(6));
}

#[test]
fn map_ws_and_rule_overrides_redirect_targets() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let mut windows = vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ];
    let mut rule = test_rule(RuleAction::Restart, "firefox");
    rule.workspace = Some("workspace:reading".into());
    rule.monitor = Some("M2".into());
    let mut session = session_with(windows.clone());
    session.rules.push(rule);
    windows.clear();

    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            map_ws: vec![parse_mapping("index:1=workspace:work").unwrap()],
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    let placements = backend.placements();
    assert_eq!(placements[0].1.workspace, WorkspaceId::named("work"));
    assert_eq!(placements[0].1.monitor, "M1");
    assert_eq!(placements[1].1.workspace, WorkspaceId::named("reading"));
    assert_eq!(placements[1].1.monitor, "M2");
}

#[test]
fn monitor_mapping_and_to_monitor() {
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ]);

    let backend = MockBackend::new(base_snapshot());
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            map_monitor: vec![parse_mapping("M1=M2").unwrap()],
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    assert!(backend.placements().iter().all(|(_, p)| p.monitor == "M2"));

    let backend = MockBackend::new(base_snapshot());
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_monitor: Some("M2".into()),
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    assert!(backend.placements().iter().all(|(_, p)| p.monitor == "M2"));
}

#[test]
fn command_and_cwd_rule_overrides_expand_placeholders() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let cwd = std::env::temp_dir();
    let mut window = entry("Alacritty", "M1", WorkspaceId::index(1), &["orig"]);
    window.cwd = Some(cwd.clone());
    let mut rule = test_rule(RuleAction::Restart, "Alacritty");
    rule.command = Some(vec![
        "alacritty".into(),
        "--working-directory".into(),
        "{cwd}".into(),
    ]);
    let mut session = session_with(vec![window]);
    session.rules.push(rule);

    let report = restore_session(&backend, &config, &session, &RestoreOptions::default()).unwrap();
    assert_eq!(report.restored, 1);
    let spawns = backend.spawns();
    assert_eq!(
        spawns[0],
        vec![
            "alacritty".to_string(),
            "--working-directory".to_string(),
            cwd.to_string_lossy().to_string()
        ]
    );
}

#[test]
fn exclude_skip_and_allowlist_rules_control_restore() {
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(1), &["firefox"]),
    ]);

    // Session-level exclude beats a global include.
    let mut global_include = test_rule(RuleAction::Include, "firefox");
    global_include.match_app_id = Some("firefox".into());
    let mut session_exclude = session.clone();
    session_exclude
        .rules
        .push(test_rule(RuleAction::Exclude, "firefox"));
    let backend = MockBackend::new(base_snapshot());
    let report = restore_session(
        &backend,
        &config,
        &session_exclude,
        &RestoreOptions::default(),
    )
    .unwrap();
    assert_eq!(report.restored, 1);
    assert_eq!(report.skipped, 1);
    assert_eq!(backend.spawns().len(), 1);

    // Global allowlist mode excludes windows without an include rule.
    let mut config_allow = Config {
        rules_mode: RulesMode::Allowlist,
        ..Config::default()
    };
    let mut include = test_rule(RuleAction::Include, "firefox");
    include.match_app_id = Some("firefox".into());
    config_allow.rules.push(include);
    let backend = MockBackend::new(base_snapshot());
    let report = restore_session(
        &backend,
        &config_allow,
        &session,
        &RestoreOptions::default(),
    )
    .unwrap();
    assert_eq!(report.restored, 1);
    assert_eq!(report.entries[0].status, "skipped");
    assert_eq!(report.entries[1].status, "restored");

    // Skip action keeps the window in the session but does not launch it.
    let mut session_skip = session.clone();
    session_skip
        .rules
        .push(test_rule(RuleAction::Skip, "Alacritty"));
    let backend = MockBackend::new(base_snapshot());
    let report =
        restore_session(&backend, &config, &session_skip, &RestoreOptions::default()).unwrap();
    assert_eq!(report.restored, 1);
    assert_eq!(report.skipped, 1);
    assert_eq!(backend.spawns().len(), 1);
}

#[test]
fn reuse_existing_places_existing_window_without_spawning() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry("firefox", "M1", WorkspaceId::index(1), &["firefox"]),
        entry("newapp", "M1", WorkspaceId::index(2), &["newapp"]),
    ]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            reuse_existing: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.reused, 1);
    assert_eq!(report.restored, 1);
    assert_eq!(backend.spawns().len(), 1);
    assert_eq!(report.entries[0].window_id, Some(2));
    let placements = backend.placements();
    assert_eq!(placements[0].0, 2);
    assert_eq!(placements[0].1.workspace, WorkspaceId::index(1));
}

#[test]
fn to_current_workspace_sends_all_windows_to_focused_workspace_and_monitor() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(2), &["alacritty"]),
        entry("firefox", "M2", WorkspaceId::index(1), &["firefox"]),
    ]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_current_workspace: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    assert_eq!(report.failed, 0);
    let placements = backend.placements();
    assert_eq!(placements.len(), 2);
    assert!(placements
        .iter()
        .all(|(_, p)| p.workspace == WorkspaceId::index(1) && p.monitor == "M1"));
    assert_eq!(
        report.entries[0].target_workspace.as_deref(),
        Some("index:1")
    );
    assert_eq!(
        report.entries[1].target_workspace.as_deref(),
        Some("index:1")
    );
    assert_eq!(report.entries[0].target_monitor.as_deref(), Some("M1"));
}

#[test]
fn to_current_workspace_uses_actual_focused_workspace_and_overrides_rule_targets() {
    let mut snapshot = base_snapshot();
    for ws in &mut snapshot.workspaces {
        ws.focused = ws.id == WorkspaceId::index(2) && ws.monitor == "M1";
        ws.active = ws.id == WorkspaceId::index(2) && ws.monitor == "M1";
    }
    let backend = MockBackend::new(snapshot);
    let config = Config::default();
    let mut rule = test_rule(RuleAction::Restart, "firefox");
    rule.workspace = Some("workspace:elsewhere".into());
    rule.monitor = Some("M2".into());
    let mut session = session_with(vec![
        entry("Alacritty", "M1", WorkspaceId::index(1), &["alacritty"]),
        entry("firefox", "M1", WorkspaceId::index(1), &["firefox"]),
    ]);
    session.rules.push(rule);

    // Dry run reports the current target without side effects.
    let dry = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_current_workspace: true,
            dry_run: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(dry.planned, 2);
    assert!(backend.spawns().is_empty());
    assert!(dry
        .entries
        .iter()
        .all(|e| e.target_workspace.as_deref() == Some("index:2")
            && e.target_monitor.as_deref() == Some("M1")));

    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_current_workspace: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 2);
    let placements = backend.placements();
    assert!(placements
        .iter()
        .all(|(_, p)| p.workspace == WorkspaceId::index(2) && p.monitor == "M1"));
}

#[test]
fn to_current_workspace_rejects_other_target_flags() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![entry(
        "Alacritty",
        "M1",
        WorkspaceId::index(1),
        &["alacritty"],
    )]);
    let err = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_current_workspace: true,
            to_workspace: Some(3),
            ..RestoreOptions::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("--to-current-workspace"));
}

#[test]
fn already_running_app_reuses_existing_window_when_launch_opens_nothing() {
    // Telegram/Discord style single-instance app: spawn succeeds, no new window appears.
    let backend = MockBackend::new(base_snapshot());
    backend.suppress_spawn_windows(true);
    let config = Config::default();
    let session = session_with(vec![entry(
        "firefox",
        "M1",
        WorkspaceId::index(1),
        &["firefox"],
    )]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            timeout: Some(Duration::from_millis(80)),
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.failed, 0);
    assert_eq!(report.restored, 0);
    assert_eq!(report.reused, 1);
    assert_eq!(report.entries[0].status, "reused");
    assert_eq!(report.entries[0].window_id, Some(2));
    // The command was still attempted; the existing window was moved to the target.
    assert_eq!(backend.spawns().len(), 1);
    let placements = backend.placements();
    assert_eq!(placements.len(), 1);
    assert_eq!(placements[0].0, 2);
    assert_eq!(placements[0].1.workspace, WorkspaceId::index(1));
}

#[test]
fn already_running_app_without_existing_window_still_fails() {
    let backend = MockBackend::new(base_snapshot());
    backend.suppress_spawn_windows(true);
    let config = Config::default();
    let session = session_with(vec![entry(
        "newapp",
        "M1",
        WorkspaceId::index(1),
        &["newapp"],
    )]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            timeout: Some(Duration::from_millis(80)),
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.failed, 1);
    assert_eq!(report.reused, 0);
    assert_eq!(report.entries[0].status, "failed");
    assert!(report.entries[0]
        .error
        .as_deref()
        .unwrap()
        .contains("did not appear"));
}

#[test]
fn existing_window_is_reused_once_for_repeated_entries() {
    let backend = MockBackend::new(base_snapshot());
    backend.suppress_spawn_windows(true);
    let config = Config::default();
    let session = session_with(vec![
        entry("firefox", "M1", WorkspaceId::index(1), &["firefox"]),
        entry("firefox", "M1", WorkspaceId::index(2), &["firefox"]),
    ]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            timeout: Some(Duration::from_millis(80)),
            continue_on_error: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.reused, 1);
    assert_eq!(report.failed, 1);
    assert_eq!(report.entries[0].status, "reused");
    assert_eq!(report.entries[1].status, "failed");
    assert_eq!(backend.placements().len(), 1);
}

#[test]
fn failures_are_reported_per_entry() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![
        entry(
            "Alacritty",
            "MISSING",
            WorkspaceId::index(1),
            &["alacritty"],
        ),
        entry("silent", "M1", WorkspaceId::index(1), &[]),
        entry("firefox", "M1", WorkspaceId::index(1), &["firefox"]),
    ]);
    // Without continue-on-error the first plan failure aborts the restore.
    let err = restore_session(&backend, &config, &session, &RestoreOptions::default()).unwrap_err();
    assert!(err.to_string().contains("monitor 'MISSING'"));
    assert!(backend.spawns().is_empty());

    let backend = MockBackend::new(base_snapshot());
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            continue_on_error: true,
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.failed, 2);
    assert_eq!(report.restored, 1);
    assert_eq!(report.entries[2].status, "restored");
    assert_eq!(backend.spawns().len(), 1);
}

#[test]
fn to_workspace_requires_numeric_workspaces() {
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![entry(
        "Alacritty",
        "M1",
        WorkspaceId::named("code"),
        &["alacritty"],
    )]);
    let err = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            to_workspace: Some(3),
            ..RestoreOptions::default()
        },
    )
    .unwrap_err();
    assert!(err.to_string().contains("--to-workspace"));
}

#[test]
fn timeout_can_be_overridden() {
    // Smoke test that an explicit short timeout is accepted; mock windows always appear.
    let backend = MockBackend::new(base_snapshot());
    let config = Config::default();
    let session = session_with(vec![entry(
        "Alacritty",
        "M1",
        WorkspaceId::index(1),
        &["alacritty"],
    )]);
    let report = restore_session(
        &backend,
        &config,
        &session,
        &RestoreOptions {
            timeout: Some(Duration::from_millis(50)),
            ..RestoreOptions::default()
        },
    )
    .unwrap();
    assert_eq!(report.restored, 1);
}

#[test]
fn parse_mapping_validates_input() {
    assert_eq!(
        parse_mapping("a=b").unwrap(),
        ("a".to_string(), "b".to_string())
    );
    assert_eq!(
        parse_mapping(" a = b ").unwrap(),
        ("a".to_string(), "b".to_string())
    );
    assert!(parse_mapping("ab").is_err());
    assert!(parse_mapping("=b").is_err());
    assert!(parse_mapping("a=").is_err());
}

#[allow(dead_code)]
fn _pathbuf_marker() -> PathBuf {
    PathBuf::new()
}
