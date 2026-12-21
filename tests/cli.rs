use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static COUNTER: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("tsm-cli-{}-{}-{}", std::process::id(), label, n));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn tsm(config_dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tsm"))
        .arg("--config-dir")
        .arg(config_dir)
        .args(args)
        .env_remove("NIRI_SOCKET")
        .env_remove("MANGO_INSTANCE_SIGNATURE")
        .output()
        .unwrap()
}

fn stdout_json(output: &Output) -> serde_json::Value {
    let text = String::from_utf8_lossy(&output.stdout);
    serde_json::from_str(text.trim()).unwrap_or_else(|e| panic!("invalid json '{text}': {e}"))
}

#[test]
fn config_commands_work() {
    let dir = temp_dir("config");
    let out = tsm(&dir, &["--json", "config", "path"]);
    assert!(out.status.success());
    assert_eq!(
        stdout_json(&out).as_str().unwrap(),
        dir.join("config.toml").to_string_lossy()
    );

    let out = tsm(&dir, &["config", "init"]);
    assert!(out.status.success());
    assert!(dir.join("config.toml").exists());

    let out = tsm(&dir, &["--json", "config", "validate"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["valid"], true);

    fs::write(
        dir.join("config.toml"),
        "schema_version = 1\nrestore_timeout_ms = 0\n",
    )
    .unwrap();
    let out = tsm(&dir, &["config", "validate"]);
    assert!(!out.status.success());
}

#[test]
fn session_lifecycle_with_mock_backend() {
    let dir = temp_dir("lifecycle");

    let out = tsm(&dir, &["--backend", "mock", "--json", "save", "empty"]);
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let saved = stdout_json(&out);
    assert_eq!(saved["name"], "empty");
    assert_eq!(saved["schema_version"], 1);
    assert_eq!(saved["windows"].as_array().unwrap().len(), 0);

    // Saving again without --force fails.
    let out = tsm(&dir, &["--backend", "mock", "save", "empty"]);
    assert!(!out.status.success());
    let out = tsm(&dir, &["--backend", "mock", "save", "empty", "--force"]);
    assert!(out.status.success());

    let out = tsm(&dir, &["--json", "list"]);
    assert!(out.status.success());
    let list = stdout_json(&out);
    assert_eq!(list.as_array().unwrap().len(), 1);
    assert_eq!(list[0]["name"], "empty");

    let out = tsm(&dir, &["--json", "show", "empty"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["name"], "empty");

    let out = tsm(&dir, &["rename", "empty", "renamed"]);
    assert!(out.status.success());
    assert!(dir.join("sessions/renamed.toml").exists());
    assert!(!dir.join("sessions/empty.toml").exists());

    let out = tsm(&dir, &["--json", "list"]);
    assert_eq!(stdout_json(&out)[0]["name"], "renamed");

    let out = tsm(&dir, &["delete", "renamed", "--yes"]);
    assert!(out.status.success());
    assert!(!dir.join("sessions/renamed.toml").exists());

    let out = tsm(&dir, &["delete", "renamed", "--yes"]);
    assert!(!out.status.success());
}

#[test]
fn restore_dry_run_and_missing_session() {
    let dir = temp_dir("restore");
    let out = tsm(&dir, &["--backend", "mock", "save", "empty"]);
    assert!(out.status.success());

    let out = tsm(
        &dir,
        &[
            "--backend",
            "mock",
            "--json",
            "restore",
            "empty",
            "--dry-run",
        ],
    );
    assert!(out.status.success());
    let report = stdout_json(&out);
    assert_eq!(report["dry_run"], true);
    assert_eq!(report["planned"], 0);
    assert_eq!(report["failed"], 0);

    let out = tsm(
        &dir,
        &[
            "--backend",
            "mock",
            "--json",
            "restore",
            "empty",
            "--dry-run",
            "--to-current-workspace",
        ],
    );
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["dry_run"], true);

    let out = tsm(
        &dir,
        &[
            "--backend",
            "mock",
            "restore",
            "empty",
            "--dry-run",
            "--to-current-workspace",
            "--to-workspace",
            "2",
        ],
    );
    assert!(!out.status.success());

    let out = tsm(&dir, &["--backend", "mock", "restore", "missing"]);
    assert!(!out.status.success());
}

#[test]
fn apps_and_rules_test_commands() {
    let dir = temp_dir("rules");
    fs::write(
        dir.join("config.toml"),
        r#"schema_version = 1
rules_mode = "exclude"

[[rules]]
name = "no telegram"
action = "exclude"
match_app_id = "org.telegram.*"

[[rules]]
name = "alacritty cwd"
action = "restart"
match_app_id = "Alacritty"
command = ["alacritty", "--working-directory", "{cwd}"]
"#,
    )
    .unwrap();

    let out = tsm(
        &dir,
        &[
            "--json",
            "rules",
            "test",
            "--app-id",
            "org.telegram.desktop",
            "--title",
            "chat",
        ],
    );
    assert!(out.status.success());
    let decision = stdout_json(&out);
    assert_eq!(decision["included"], false);
    assert_eq!(decision["matched_rule"], "no telegram");

    let out = tsm(
        &dir,
        &[
            "--json",
            "rules",
            "test",
            "--app-id",
            "alacritty",
            "--exe",
            "/usr/bin/alacritty",
        ],
    );
    assert!(out.status.success());
    let decision = stdout_json(&out);
    assert_eq!(decision["included"], true);
    assert_eq!(decision["matched_rule"], "alacritty cwd");
    assert_eq!(decision["command"][0], "alacritty");

    let out = tsm(&dir, &["--json", "rules", "test", "--app-id", "unknown"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["included"], true);

    let out = tsm(&dir, &["--backend", "mock", "--json", "apps"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out).as_array().unwrap().len(), 0);
}

#[test]
fn backend_commands_report_availability() {
    let dir = temp_dir("backend");
    let out = tsm(&dir, &["--json", "backend", "list"]);
    assert!(out.status.success());
    let list = stdout_json(&out);
    let names: Vec<_> = list
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, vec!["niri", "mango", "mock"]);

    let out = tsm(&dir, &["--backend", "mock", "--json", "backend", "current"]);
    assert!(out.status.success());
    assert_eq!(stdout_json(&out)["backend"], "mock");

    let out = tsm(&dir, &["--backend", "niri", "current"]);
    assert!(!out.status.success());
}
