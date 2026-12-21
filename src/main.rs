use std::io::{BufRead, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use anyhow::{bail, Result};
use clap::{Parser, Subcommand};

use tsm::backend::{backend_available, open_backend};
use tsm::capture::{capture_session, capture_session_windows, list_apps, CaptureScope};
use tsm::config::{config_path, init_config, load_config, resolve_config_dir, validate_config};
use tsm::model::{Rule, RulesMode};
use tsm::restore::{parse_mapping, restore_session, RestoreOptions};
use tsm::rules::{Ruleset, WindowSubject};
use tsm::storage::{
    delete_session, list_sessions, load_session, rename_session, save_session, session_exists,
};

#[derive(Parser)]
#[command(
    name = "tsm",
    version,
    about = "Save and restore window sessions for niri and MangoWM"
)]
struct Cli {
    /// Override the config directory (default: ~/.config/tiling-session-manager)
    #[arg(long, global = true)]
    config_dir: Option<PathBuf>,
    /// Compositor backend: auto, niri, mango, mock
    #[arg(long, global = true)]
    backend: Option<String>,
    /// Emit machine-readable JSON
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Save current (or selected) windows as a session
    Save {
        /// Session name
        name: String,
        /// Capture all windows on all monitors
        #[arg(long)]
        all: bool,
        /// Capture a specific workspace/tag
        #[arg(long)]
        workspace: Option<String>,
        /// Limit capture to one monitor
        #[arg(long)]
        monitor: Option<String>,
        /// Save only these app ids (repeatable)
        #[arg(long = "include-app")]
        include_apps: Vec<String>,
        /// Exclude these app ids (repeatable)
        #[arg(long = "exclude-app")]
        exclude_apps: Vec<String>,
        /// Save only these window ids reported by `tsm apps --json` (repeatable)
        #[arg(long = "include-window-id")]
        include_window_ids: Vec<u64>,
        /// Overwrite an existing session
        #[arg(long)]
        force: bool,
    },
    /// List saved sessions
    List,
    /// Show one saved session
    Show { name: String },
    /// Restore a saved session
    Restore {
        name: String,
        /// Restore all windows into the currently focused workspace/tag on the focused monitor
        #[arg(long)]
        to_current_workspace: bool,
        /// Shift numeric workspaces/tags so the lowest saved one lands on this index/tag
        #[arg(long)]
        to_workspace: Option<u32>,
        /// Remap a workspace/tag, repeatable: from=to
        #[arg(long = "map-ws")]
        map_ws: Vec<String>,
        /// Restore all windows onto this monitor
        #[arg(long)]
        to_monitor: Option<String>,
        /// Remap a monitor, repeatable: from=to
        #[arg(long = "map-monitor")]
        map_monitor: Vec<String>,
        /// Print the placement plan without launching or moving anything
        #[arg(long)]
        dry_run: bool,
        /// Keep going after a failed window
        #[arg(long)]
        continue_on_error: bool,
        /// Override restore timeout in milliseconds
        #[arg(long)]
        timeout_ms: Option<u64>,
        /// Reuse an existing window with the same app id instead of launching a new one
        #[arg(long)]
        reuse_existing: bool,
    },
    /// Rename a saved session
    Rename { old: String, new: String },
    /// Delete a saved session
    Delete {
        name: String,
        /// Do not ask for confirmation
        #[arg(long, short)]
        yes: bool,
    },
    /// List windows in a scope for building a session (used by the DMS selector)
    Apps {
        #[arg(long)]
        all: bool,
        #[arg(long)]
        workspace: Option<String>,
        #[arg(long)]
        monitor: Option<String>,
    },
    /// Inspect filter rules
    Rules {
        #[command(subcommand)]
        command: RulesCommand,
    },
    /// Config file helpers
    Config {
        #[command(subcommand)]
        command: ConfigCommand,
    },
    /// Compositor backend helpers
    Backend {
        #[command(subcommand)]
        command: BackendCommand,
    },
    /// Interactive terminal UI
    Tui,
    /// Installed backend name
    Current,
}

#[derive(Subcommand)]
enum RulesCommand {
    /// Explain how rules evaluate a hypothetical window
    Test {
        #[arg(long, default_value = "")]
        app_id: String,
        #[arg(long, default_value = "")]
        title: String,
        #[arg(long, default_value = "")]
        exe: String,
        #[arg(long, default_value = "")]
        workspace: String,
        #[arg(long, default_value = "")]
        monitor: String,
        /// Include a session's per-session rules before global rules
        #[arg(long)]
        session: Option<String>,
    },
}

#[derive(Subcommand)]
enum ConfigCommand {
    Path,
    Validate,
    Init,
}

#[derive(Subcommand)]
enum BackendCommand {
    List,
    Current,
}

fn determine_scope(
    all: bool,
    workspace: Option<String>,
    monitor: Option<String>,
) -> Result<CaptureScope> {
    if all && workspace.is_some() {
        bail!("--all and --workspace cannot be used together");
    }
    if all && monitor.is_some() {
        bail!("--all and --monitor cannot be used together");
    }
    if let Some(target) = workspace {
        Ok(CaptureScope::Workspace { target, monitor })
    } else if let Some(monitor) = monitor {
        Ok(CaptureScope::Monitor(monitor))
    } else if all {
        Ok(CaptureScope::All)
    } else {
        Ok(CaptureScope::Current)
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(code) => ExitCode::from(code),
        Err(err) => {
            eprintln!("error: {err:#}");
            ExitCode::from(1)
        }
    }
}

fn run() -> Result<u8> {
    let cli = Cli::parse();
    let config_dir = resolve_config_dir(cli.config_dir.as_deref())?;

    match &cli.command {
        Commands::Config { command } => {
            match command {
                ConfigCommand::Path => {
                    if cli.json {
                        println!("{}", serde_json::to_string(&config_path(&config_dir))?);
                    } else {
                        println!("{}", config_path(&config_dir).display());
                    }
                }
                ConfigCommand::Validate => {
                    let config = load_config(&config_dir)?;
                    validate_config(&config)?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::json!({"valid": true, "path": config_path(&config_dir)})
                        );
                    } else {
                        println!("Config is valid: {}", config_path(&config_dir).display());
                    }
                }
                ConfigCommand::Init => {
                    let path = init_config(&config_dir)?;
                    if cli.json {
                        println!("{}", serde_json::json!({"path": path}));
                    } else {
                        println!("Config ready: {}", path.display());
                    }
                }
            }
            return Ok(0);
        }
        Commands::Backend { command } => {
            match command {
                BackendCommand::List => {
                    let backends = ["niri", "mango", "mock"];
                    if cli.json {
                        let items: Vec<_> = backends
                            .iter()
                            .map(|name| serde_json::json!({"name": name, "available": backend_available(name)}))
                            .collect();
                        println!("{}", serde_json::to_string(&items)?);
                    } else {
                        for name in backends {
                            println!(
                                "{:<8} {}",
                                name,
                                if backend_available(name) {
                                    "available"
                                } else {
                                    "not detected"
                                }
                            );
                        }
                    }
                }
                BackendCommand::Current => {
                    let backend = open_backend(cli.backend.as_deref())?;
                    if cli.json {
                        println!(
                            "{}",
                            serde_json::json!({"backend": backend.name(), "capabilities": {
                                "columns": backend.capabilities().columns,
                                "floating_geometry": backend.capabilities().floating_geometry,
                                "named_workspaces": backend.capabilities().named_workspaces,
                                "reorder": backend.capabilities().reorder,
                            }})
                        );
                    } else {
                        println!("{}", backend.name());
                    }
                }
            }
            return Ok(0);
        }
        Commands::Current => {
            let backend = open_backend(cli.backend.as_deref())?;
            if cli.json {
                println!("{}", serde_json::json!({"backend": backend.name()}));
            } else {
                println!("{}", backend.name());
            }
            return Ok(0);
        }
        _ => {}
    }

    let config = load_config(&config_dir)?;

    match &cli.command {
        Commands::Save {
            name,
            all,
            workspace,
            monitor,
            include_apps,
            exclude_apps,
            include_window_ids,
            force,
        } => {
            let backend = open_backend(cli.backend.as_deref())?;
            if session_exists(&config_dir, name)? && !force {
                bail!("session '{name}' already exists (use --force to overwrite)");
            }
            let scope = determine_scope(*all, workspace.clone(), monitor.clone())?;
            let _lock = tsm::storage::DirLock::acquire(&config_dir)?;
            let session = if include_window_ids.is_empty() {
                capture_session(
                    backend.as_ref(),
                    &config,
                    name,
                    scope,
                    include_apps,
                    exclude_apps,
                )?
            } else {
                capture_session_windows(backend.as_ref(), &config, name, scope, include_window_ids)?
            };
            let path = save_session(&config_dir, &session)?;
            if cli.json {
                println!("{}", serde_json::to_string(&session)?);
            } else {
                println!(
                    "Saved '{}' with {} windows to {}",
                    session.name,
                    session.windows.len(),
                    path.display()
                );
            }
        }
        Commands::List => {
            let sessions = list_sessions(&config_dir)?;
            if cli.json {
                println!("{}", serde_json::to_string(&sessions)?);
            } else if sessions.is_empty() {
                println!("No sessions yet.");
            } else {
                for session in &sessions {
                    let backend = session.backend.as_deref().unwrap_or("?");
                    let saved = session
                        .saved_at
                        .map(|s| s.to_string())
                        .unwrap_or_else(|| "-".into());
                    println!(
                        "{:<24} {:>3} windows  {:<6} saved_at {}",
                        session.name,
                        session.windows.len(),
                        backend,
                        saved
                    );
                }
            }
        }
        Commands::Show { name } => {
            let session = load_session(&config_dir, name)?;
            if cli.json {
                println!("{}", serde_json::to_string(&session)?);
            } else {
                println!(
                    "Session '{}' ({} backend, {} windows, saved_at {})",
                    session.name,
                    session.backend.as_deref().unwrap_or("?"),
                    session.windows.len(),
                    session.saved_at.unwrap_or(0)
                );
                for window in &session.windows {
                    println!(
                        "  {:<24} {:<24} {} {}  {}  [{}]",
                        window.app_id,
                        window.title.as_deref().unwrap_or("-"),
                        window.monitor,
                        window.workspace,
                        window
                            .launch
                            .first()
                            .cloned()
                            .unwrap_or_else(|| "<no command>".into()),
                        match window.state {
                            tsm::model::WindowState::Tiled => "tiled",
                            tsm::model::WindowState::Floating => "floating",
                            tsm::model::WindowState::Fullscreen => "fullscreen",
                        }
                    );
                }
            }
        }
        Commands::Restore {
            name,
            to_current_workspace,
            to_workspace,
            map_ws,
            to_monitor,
            map_monitor,
            dry_run,
            continue_on_error,
            timeout_ms,
            reuse_existing,
        } => {
            let backend = open_backend(cli.backend.as_deref())?;
            let session = load_session(&config_dir, name)?;
            let map_ws = map_ws
                .iter()
                .map(|raw| parse_mapping(raw))
                .collect::<Result<Vec<_>>>()?;
            let map_monitor = map_monitor
                .iter()
                .map(|raw| parse_mapping(raw))
                .collect::<Result<Vec<_>>>()?;
            let options = RestoreOptions {
                to_current_workspace: *to_current_workspace,
                to_workspace: *to_workspace,
                map_ws,
                to_monitor: to_monitor.clone(),
                map_monitor,
                dry_run: *dry_run,
                continue_on_error: *continue_on_error,
                timeout: timeout_ms.map(Duration::from_millis),
                reuse_existing: *reuse_existing,
            };
            let report = restore_session(backend.as_ref(), &config, &session, &options)?;
            if cli.json {
                println!("{}", serde_json::to_string(&report)?);
            } else {
                print_report(&report);
            }
            let _ = std::io::stdout().flush();
            if report.has_failures() {
                return Ok(1);
            }
        }
        Commands::Rename { old, new } => {
            let _lock = tsm::storage::DirLock::acquire(&config_dir)?;
            let session = rename_session(&config_dir, old, new)?;
            if cli.json {
                println!("{}", serde_json::to_string(&session)?);
            } else {
                println!("Renamed '{old}' to '{new}'");
            }
        }
        Commands::Delete { name, yes } => {
            if !*yes {
                if !std::io::stdin().is_terminal() {
                    bail!("refusing to delete without --yes on a non-interactive stdin");
                }
                print!("Delete session '{name}'? [y/N] ");
                std::io::stdout().flush()?;
                let mut line = String::new();
                std::io::stdin().lock().read_line(&mut line)?;
                if !matches!(line.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
                    println!("Cancelled.");
                    return Ok(0);
                }
            }
            let _lock = tsm::storage::DirLock::acquire(&config_dir)?;
            delete_session(&config_dir, name)?;
            if cli.json {
                println!("{}", serde_json::json!({"deleted": name}));
            } else {
                println!("Deleted '{name}'");
            }
        }
        Commands::Apps {
            all,
            workspace,
            monitor,
        } => {
            let backend = open_backend(cli.backend.as_deref())?;
            let scope = determine_scope(*all, workspace.clone(), monitor.clone())?;
            let apps = list_apps(backend.as_ref(), &config, scope)?;
            if cli.json {
                println!("{}", serde_json::to_string(&apps)?);
            } else {
                for app in &apps {
                    println!(
                        "{:<24} {:<32} {} {}  {}",
                        app.app_id,
                        app.title,
                        app.monitor,
                        app.workspace,
                        if app.included {
                            ""
                        } else {
                            "(excluded by rules)"
                        }
                    );
                }
            }
        }
        Commands::Rules { command } => match command {
            RulesCommand::Test {
                app_id,
                title,
                exe,
                workspace,
                monitor,
                session,
            } => {
                let mut rules: Vec<Rule> = Vec::new();
                let mut mode: RulesMode = config.rules_mode;
                if let Some(name) = session {
                    let sess = load_session(&config_dir, name)?;
                    rules.extend(sess.rules);
                    if let Some(m) = sess.rules_mode {
                        mode = m;
                    }
                }
                rules.extend(config.rules.clone());
                let ruleset = Ruleset::compile(&rules, mode)?;
                let subject = WindowSubject {
                    app_id,
                    title,
                    exe,
                    workspace,
                    monitor,
                };
                let decision = ruleset.evaluate(&subject);
                if cli.json {
                    println!(
                        "{}",
                        serde_json::json!({
                            "included": decision.included,
                            "skip_launch": decision.skip_launch,
                            "matched_rule": decision.matched_rule,
                            "mode": match mode { RulesMode::Exclude => "exclude", RulesMode::Allowlist => "allowlist" },
                            "command": decision.command,
                            "cwd": decision.cwd,
                            "workspace": decision.workspace,
                            "monitor": decision.monitor,
                        })
                    );
                } else {
                    println!(
                        "included: {}{}",
                        decision.included,
                        if decision.skip_launch {
                            " (skip launch)"
                        } else {
                            ""
                        }
                    );
                    println!(
                        "matched rule: {}",
                        decision.matched_rule.unwrap_or_else(|| format!(
                            "none (mode default: {})",
                            match mode {
                                RulesMode::Exclude => "included",
                                RulesMode::Allowlist => "excluded",
                            }
                        ))
                    );
                    if let Some(cmd) = decision.command {
                        println!("command override: {}", cmd.join(" "));
                    }
                    if let Some(cwd) = decision.cwd {
                        println!("cwd override: {}", cwd.display());
                    }
                    if let Some(ws) = decision.workspace {
                        println!("workspace override: {ws}");
                    }
                    if let Some(m) = decision.monitor {
                        println!("monitor override: {m}");
                    }
                }
            }
        },
        Commands::Config { .. } | Commands::Backend { .. } | Commands::Current => unreachable!(),
        Commands::Tui => {
            let backend = open_backend(cli.backend.as_deref())?;
            tsm::tui::run(backend.as_ref(), &config, &config_dir)?;
        }
    }
    Ok(0)
}

fn print_report(report: &tsm::restore::RestoreReport) {
    let verb = if report.dry_run {
        "Plan for"
    } else {
        "Restored"
    };
    println!(
        "{verb} '{}' on {}: {} restored, {} reused, {} planned, {} skipped, {} failed",
        report.session,
        report.backend,
        report.restored,
        report.reused,
        report.planned,
        report.skipped,
        report.failed
    );
    for entry in &report.entries {
        let target = match (&entry.target_monitor, &entry.target_workspace) {
            (Some(m), Some(w)) => format!(" -> {m} {w}"),
            _ => String::new(),
        };
        let detail = match (&entry.error, entry.window_id) {
            (Some(err), _) => format!("  ({err})"),
            (None, Some(id)) => format!("  (window {id})"),
            _ => String::new(),
        };
        println!(
            "  {:<8} {:<24}{}{}",
            entry.status, entry.app_id, target, detail
        );
    }
}
