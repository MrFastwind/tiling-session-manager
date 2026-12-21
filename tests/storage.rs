use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use tsm::config::{config_path, init_config, load_config, sessions_dir};
use tsm::model::{Config, Rule, RuleAction, Session, WindowEntry, WorkspaceId, SCHEMA_VERSION};
use tsm::storage::{
    delete_session, list_sessions, load_session, rename_session, save_session, session_exists,
    validate_name,
};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "tsm-storage-{}-{}-{}",
        std::process::id(),
        label,
        n
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn sample_session(name: &str) -> Session {
    Session {
        schema_version: SCHEMA_VERSION,
        name: name.into(),
        saved_at: Some(123),
        backend: Some("niri".into()),
        scope: None,
        rules: vec![],
        rules_mode: None,
        windows: vec![WindowEntry {
            app_id: "Alacritty".into(),
            title: Some("term".into()),
            exe: None,
            launch: vec!["alacritty".into()],
            cwd: None,
            monitor: "DP-1".into(),
            workspace: WorkspaceId::index(1),
            geometry: None,
            state: Default::default(),
            order: 0,
            column: Some(1),
            focused: true,
        }],
    }
}

#[test]
fn validates_session_names() {
    assert!(validate_name("work").is_ok());
    assert!(validate_name("my session_2").is_ok());
    assert!(validate_name("").is_err());
    assert!(validate_name("..").is_err());
    assert!(validate_name(".hidden").is_err());
    assert!(validate_name("a/b").is_err());
    assert!(validate_name("../evil").is_err());
}

#[test]
fn saves_loads_lists_and_roundtrips_toml() {
    let dir = temp_dir("roundtrip");
    let session = sample_session("work");
    let path = save_session(&dir, &session).unwrap();
    assert!(path.exists());
    assert!(path.starts_with(sessions_dir(&dir)));
    assert_eq!(load_session(&dir, "work").unwrap(), session);
    assert!(session_exists(&dir, "work").unwrap());
    let all = list_sessions(&dir).unwrap();
    assert_eq!(all.len(), 1);
    // No temporary files left behind.
    let leftovers: Vec<_> = fs::read_dir(sessions_dir(&dir))
        .unwrap()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftovers.is_empty());

    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains("schema_version = 1"));
    assert!(text.contains("workspace"));
}

#[test]
fn rename_and_delete_sessions() {
    let dir = temp_dir("rename");
    save_session(&dir, &sample_session("old")).unwrap();
    let renamed = rename_session(&dir, "old", "new").unwrap();
    assert_eq!(renamed.name, "new");
    assert!(!session_exists(&dir, "old").unwrap());
    assert!(session_exists(&dir, "new").unwrap());
    assert!(rename_session(&dir, "new", "new").is_err());

    save_session(&dir, &sample_session("other")).unwrap();
    assert!(rename_session(&dir, "new", "other").is_err());
    assert!(session_exists(&dir, "new").unwrap());

    delete_session(&dir, "new").unwrap();
    assert!(!session_exists(&dir, "new").unwrap());
    assert!(delete_session(&dir, "new").is_err());
    assert!(load_session(&dir, "missing").is_err());
}

#[test]
fn rejects_unknown_schema_versions_and_bad_windows() {
    let dir = temp_dir("schema");
    fs::create_dir_all(sessions_dir(&dir)).unwrap();
    fs::write(
        sessions_dir(&dir).join("future.toml"),
        "schema_version = 99\nname = \"future\"\nwindows = []\n",
    )
    .unwrap();
    assert!(load_session(&dir, "future").is_err());

    let mut broken = sample_session("broken");
    broken.windows[0].app_id = "  ".into();
    assert!(save_session(&dir, &broken).is_err());
}

#[test]
fn config_init_and_validation() {
    let dir = temp_dir("config");
    let path = init_config(&dir).unwrap();
    assert_eq!(path, config_path(&dir));
    assert!(path.exists());
    let config = load_config(&dir).unwrap();
    assert_eq!(config.restore_timeout_ms, 8000);
    // init does not overwrite an existing config.
    fs::write(&path, "schema_version = 1\nrestore_timeout_ms = 0\n").unwrap();
    assert!(load_config(&dir).is_err());
}

#[test]
fn default_config_without_file_is_empty() {
    let dir = temp_dir("empty");
    let config = load_config(&dir).unwrap();
    assert_eq!(config, Config::default());
}

#[test]
fn session_with_rules_roundtrips() {
    let dir = temp_dir("rules");
    let mut session = sample_session("rules");
    let mut r = Rule {
        name: Some("skip".into()),
        action: RuleAction::Skip,
        match_app_id: Some("scratch".into()),
        match_title: None,
        match_exe: None,
        match_workspace: None,
        match_monitor: None,
        command: None,
        cwd: None,
        workspace: None,
        monitor: None,
    };
    r.command = None;
    session.rules.push(r);
    save_session(&dir, &session).unwrap();
    let loaded = load_session(&dir, "rules").unwrap();
    assert_eq!(loaded.rules.len(), 1);
    assert_eq!(loaded.rules[0].action, RuleAction::Skip);
}
