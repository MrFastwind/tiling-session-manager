use std::collections::HashSet;
use std::path::Path;

use anyhow::Result;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEventKind};
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::{DefaultTerminal, Frame};

use crate::backend::Backend;
use crate::capture::{
    capture_session_windows, current_focus, list_apps, AppCandidate, CaptureScope,
};
use crate::model::{Config, Session, WindowState, WorkspaceId};
use crate::restore::{restore_session, RestoreOptions};
use crate::storage::{
    delete_session, list_sessions, rename_session, save_session, session_exists, validate_name,
};

enum Screen {
    List,
    InputName {
        purpose: InputPurpose,
        buffer: String,
    },
    ConfirmDelete {
        name: String,
    },
    AppSelect {
        session_name: String,
        apps: Vec<AppCandidate>,
        checked: Vec<bool>,
        cursor: usize,
    },
}

enum InputPurpose {
    Save,
    Rename { old: String },
}

struct App {
    sessions: Vec<Session>,
    list_state: ListState,
    screen: Screen,
    status: String,
    error: bool,
}

impl App {
    fn new(config_dir: &Path) -> Result<Self> {
        let mut app = Self {
            sessions: Vec::new(),
            list_state: ListState::default(),
            screen: Screen::List,
            status: String::new(),
            error: false,
        };
        app.refresh(config_dir)?;
        Ok(app)
    }

    fn refresh(&mut self, config_dir: &Path) -> Result<()> {
        self.sessions = list_sessions(config_dir)?;
        if self.sessions.is_empty() {
            self.list_state.select(None);
        } else {
            let current = self.list_state.selected().unwrap_or(0);
            self.list_state
                .select(Some(current.min(self.sessions.len() - 1)));
        }
        Ok(())
    }

    fn set_status(&mut self, text: impl Into<String>, error: bool) {
        self.status = text.into();
        self.error = error;
    }

    fn selected_session(&self) -> Option<&Session> {
        self.list_state
            .selected()
            .and_then(|i| self.sessions.get(i))
    }
}

pub fn run(backend: &dyn Backend, config: &Config, config_dir: &Path) -> Result<()> {
    let mut terminal = ratatui::init();
    let result = run_loop(&mut terminal, backend, config, config_dir);
    ratatui::restore();
    result
}

fn run_loop(
    terminal: &mut DefaultTerminal,
    backend: &dyn Backend,
    config: &Config,
    config_dir: &Path,
) -> Result<()> {
    let mut app = App::new(config_dir)?;
    loop {
        terminal.draw(|frame| draw(frame, &app))?;
        let Event::Key(key) = event::read()? else {
            continue;
        };
        if key.kind != KeyEventKind::Press {
            continue;
        }
        if handle_key(&mut app, key.code, backend, config, config_dir)? {
            return Ok(());
        }
    }
}

/// Returns true when the TUI should quit.
fn handle_key(
    app: &mut App,
    code: KeyCode,
    backend: &dyn Backend,
    config: &Config,
    config_dir: &Path,
) -> Result<bool> {
    let screen = std::mem::replace(&mut app.screen, Screen::List);
    match screen {
        Screen::List => match code {
            KeyCode::Char('q') | KeyCode::Esc => return Ok(true),
            KeyCode::Down | KeyCode::Char('j') => {
                if !app.sessions.is_empty() {
                    let next = app
                        .list_state
                        .selected()
                        .map(|i| (i + 1).min(app.sessions.len() - 1))
                        .unwrap_or(0);
                    app.list_state.select(Some(next));
                }
            }
            KeyCode::Up | KeyCode::Char('k') => {
                if !app.sessions.is_empty() {
                    let prev = app
                        .list_state
                        .selected()
                        .map(|i| i.saturating_sub(1))
                        .unwrap_or(0);
                    app.list_state.select(Some(prev));
                }
            }
            KeyCode::Char('r') => {
                if let Some(session) = app.selected_session().cloned() {
                    let options = RestoreOptions::default();
                    match restore_session(backend, config, &session, &options) {
                        Ok(report) => {
                            let text = format!(
                                "Restored '{}': {} restored, {} reused, {} skipped, {} failed",
                                report.session,
                                report.restored,
                                report.reused,
                                report.skipped,
                                report.failed
                            );
                            app.set_status(text, report.failed > 0);
                        }
                        Err(err) => app.set_status(format!("Restore failed: {err}"), true),
                    }
                }
            }
            KeyCode::Char('n') => {
                if let Some(session) = app.selected_session() {
                    app.screen = Screen::InputName {
                        purpose: InputPurpose::Rename {
                            old: session.name.clone(),
                        },
                        buffer: session.name.clone(),
                    };
                }
            }
            KeyCode::Char('d') => {
                if let Some(session) = app.selected_session() {
                    app.screen = Screen::ConfirmDelete {
                        name: session.name.clone(),
                    };
                }
            }
            KeyCode::Char('s') => {
                app.screen = Screen::InputName {
                    purpose: InputPurpose::Save,
                    buffer: String::new(),
                };
            }
            _ => {}
        },
        Screen::InputName {
            purpose,
            mut buffer,
        } => match code {
            KeyCode::Esc => {}
            KeyCode::Backspace => {
                buffer.pop();
                app.screen = Screen::InputName { purpose, buffer };
            }
            KeyCode::Char(c) => {
                buffer.push(c);
                app.screen = Screen::InputName { purpose, buffer };
            }
            KeyCode::Enter => {
                let name = buffer.trim().to_string();
                if let Err(err) = validate_name(&name) {
                    app.set_status(err.to_string(), true);
                    app.screen = Screen::InputName { purpose, buffer };
                } else {
                    match purpose {
                        InputPurpose::Rename { old } => {
                            let result = rename_session(config_dir, &old, &name);
                            match result {
                                Ok(_) => {
                                    app.set_status(format!("Renamed '{old}' to '{name}'"), false);
                                    app.refresh(config_dir)?;
                                }
                                Err(err) => {
                                    app.set_status(err.to_string(), true);
                                    app.screen = Screen::InputName {
                                        purpose: InputPurpose::Rename { old },
                                        buffer,
                                    };
                                }
                            }
                        }
                        InputPurpose::Save => {
                            if session_exists(config_dir, &name)? {
                                app.set_status(
                                    format!("Session '{name}' already exists; delete or rename it first"),
                                    true,
                                );
                                app.screen = Screen::InputName {
                                    purpose: InputPurpose::Save,
                                    buffer,
                                };
                            } else {
                                match list_apps(backend, config, CaptureScope::All) {
                                    Ok(apps) if apps.is_empty() => {
                                        app.set_status("No windows found", true);
                                    }
                                    Ok(mut apps) => {
                                        let (current_monitor, current_workspace) =
                                            current_focus(backend)?;
                                        sort_apps_by_group(
                                            &mut apps,
                                            current_monitor.as_deref(),
                                            current_workspace.as_ref(),
                                        );
                                        let ancestors = ancestor_pids();
                                        let checked = apps
                                            .iter()
                                            .map(|a| a.included && !is_tui_window(a, &ancestors))
                                            .collect();
                                        app.screen = Screen::AppSelect {
                                            session_name: name,
                                            apps,
                                            checked,
                                            cursor: 0,
                                        };
                                    }
                                    Err(err) => {
                                        app.set_status(
                                            format!("Failed to list windows: {err}"),
                                            true,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {
                app.screen = Screen::InputName { purpose, buffer };
            }
        },
        Screen::ConfirmDelete { name } => {
            if matches!(code, KeyCode::Char('y') | KeyCode::Char('Y')) {
                match delete_session(config_dir, &name) {
                    Ok(()) => {
                        app.set_status(format!("Deleted '{name}'"), false);
                        app.refresh(config_dir)?;
                    }
                    Err(err) => app.set_status(err.to_string(), true),
                }
            }
        }
        Screen::AppSelect {
            session_name,
            apps,
            mut checked,
            mut cursor,
        } => match code {
            KeyCode::Esc => {}
            KeyCode::Down | KeyCode::Char('j') => {
                if cursor + 1 < apps.len() {
                    cursor += 1;
                }
                app.screen = Screen::AppSelect {
                    session_name,
                    apps,
                    checked,
                    cursor,
                };
            }
            KeyCode::Up | KeyCode::Char('k') => {
                cursor = cursor.saturating_sub(1);
                app.screen = Screen::AppSelect {
                    session_name,
                    apps,
                    checked,
                    cursor,
                };
            }
            KeyCode::Char(' ') => {
                if let Some(flag) = checked.get_mut(cursor) {
                    *flag = !*flag;
                }
                app.screen = Screen::AppSelect {
                    session_name,
                    apps,
                    checked,
                    cursor,
                };
            }
            KeyCode::Enter => {
                let selected_ids: Vec<u64> = apps
                    .iter()
                    .zip(checked.iter())
                    .filter(|(_, checked)| **checked)
                    .map(|(app, _)| app.id)
                    .collect();
                if selected_ids.is_empty() {
                    app.set_status(
                        "Select at least one window (space toggles, enter saves)",
                        true,
                    );
                    app.screen = Screen::AppSelect {
                        session_name,
                        apps,
                        checked,
                        cursor,
                    };
                } else {
                    match capture_session_windows(
                        backend,
                        config,
                        &session_name,
                        CaptureScope::All,
                        &selected_ids,
                    ) {
                        Ok(session) => match save_session(config_dir, &session) {
                            Ok(_) => {
                                app.set_status(
                                    format!(
                                        "Saved '{}' with {} windows",
                                        session_name,
                                        session.windows.len()
                                    ),
                                    false,
                                );
                                app.refresh(config_dir)?;
                            }
                            Err(err) => app.set_status(format!("Save failed: {err}"), true),
                        },
                        Err(err) => app.set_status(format!("Capture failed: {err}"), true),
                    }
                }
            }
            _ => {
                app.screen = Screen::AppSelect {
                    session_name,
                    apps,
                    checked,
                    cursor,
                };
            }
        },
    }
    Ok(false)
}

fn is_current_app(
    app: &AppCandidate,
    current_monitor: Option<&str>,
    current_workspace: Option<&WorkspaceId>,
) -> bool {
    let workspace_matches = current_workspace
        .map(|workspace| &app.workspace == workspace)
        .unwrap_or(false);
    let monitor_matches = current_monitor
        .map(|monitor| app.monitor == monitor)
        .unwrap_or(true);
    workspace_matches && monitor_matches
}

fn sort_apps_by_group(
    apps: &mut [AppCandidate],
    current_monitor: Option<&str>,
    current_workspace: Option<&WorkspaceId>,
) {
    apps.sort_by(|a, b| {
        let a_current = is_current_app(a, current_monitor, current_workspace);
        let b_current = is_current_app(b, current_monitor, current_workspace);
        b_current
            .cmp(&a_current)
            .then_with(|| a.monitor.cmp(&b.monitor))
            .then_with(|| a.workspace.to_string().cmp(&b.workspace.to_string()))
    });
}

fn ancestor_pids() -> HashSet<u32> {
    let mut pids = HashSet::new();
    let mut pid = std::process::id();
    while pid > 1 && pids.insert(pid) {
        match parent_pid(pid) {
            Some(parent) => pid = parent,
            None => break,
        }
    }
    pids
}

fn parent_pid(pid: u32) -> Option<u32> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after_comm = stat.rsplit_once(')')?.1.trim_start();
    let mut fields = after_comm.split_whitespace();
    fields.next()?;
    fields.next()?.parse().ok()
}

fn is_tui_window(app: &AppCandidate, ancestors: &HashSet<u32>) -> bool {
    app.pid.map(|pid| ancestors.contains(&pid)).unwrap_or(false)
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(3),
            Constraint::Length(3),
        ])
        .split(area);

    let title = Paragraph::new("Tiling Session Manager")
        .block(Block::default().borders(Borders::ALL).title(" tsm "));
    frame.render_widget(title, chunks[0]);

    match &app.screen {
        Screen::AppSelect {
            apps,
            checked,
            cursor,
            session_name,
        } => {
            let mut items: Vec<ListItem> = Vec::new();
            let mut last_group: Option<(String, WorkspaceId)> = None;
            for (i, app_info) in apps.iter().enumerate() {
                let group = (app_info.monitor.clone(), app_info.workspace.clone());
                if last_group.as_ref() != Some(&group) {
                    let header = format!("── {} / {} ──", app_info.monitor, app_info.workspace);
                    items.push(ListItem::new(Line::from(Span::styled(
                        header,
                        Style::default()
                            .fg(Color::Cyan)
                            .add_modifier(Modifier::BOLD),
                    ))));
                    last_group = Some(group);
                }
                let mark = if checked[i] { "[x]" } else { "[ ]" };
                let state = match app_info.state {
                    WindowState::Tiled => "tiled",
                    WindowState::Floating => "floating",
                    WindowState::Fullscreen => "fullscreen",
                };
                let label = format!(
                    "{mark} {}  {}  [{monitor} {workspace} | {state}]",
                    app_info.app_id,
                    app_info.title,
                    monitor = app_info.monitor,
                    workspace = app_info.workspace,
                );
                let style = if i == *cursor {
                    Style::default().add_modifier(Modifier::REVERSED)
                } else if app_info.included {
                    Style::default()
                } else {
                    Style::default().fg(Color::DarkGray)
                };
                items.push(ListItem::new(label).style(style));
            }
            let list =
                List::new(items).block(Block::default().borders(Borders::ALL).title(format!(
                " Save '{session_name}' (all workspaces) - space toggle, enter save, esc cancel "
            )));
            frame.render_widget(list, chunks[1]);
        }
        _ => {
            let items: Vec<ListItem> = if app.sessions.is_empty() {
                vec![ListItem::new(
                    "No sessions yet. Press 's' to save the current workspace.",
                )]
            } else {
                app.sessions
                    .iter()
                    .map(|session| {
                        let saved = session
                            .saved_at
                            .map(format_timestamp)
                            .unwrap_or_else(|| "-".into());
                        let backend = session.backend.as_deref().unwrap_or("?");
                        let line = format!(
                            "{}  ({} windows, {})  saved {}",
                            session.name,
                            session.windows.len(),
                            backend,
                            saved
                        );
                        ListItem::new(line)
                    })
                    .collect()
            };
            let list = List::new(items)
                .block(
                    Block::default()
                        .borders(Borders::ALL)
                        .title(" Sessions - r restore, s save, n rename, d delete, q quit "),
                )
                .highlight_style(Style::default().add_modifier(Modifier::REVERSED));
            let mut state = app.list_state.clone();
            frame.render_stateful_widget(list, chunks[1], &mut state);
        }
    }

    let status_style = if app.error {
        Style::default().fg(Color::Red)
    } else {
        Style::default()
    };
    let status = Paragraph::new(Span::styled(
        if app.status.is_empty() {
            "Ready".to_string()
        } else {
            app.status.clone()
        },
        status_style,
    ))
    .wrap(Wrap { trim: true })
    .block(Block::default().borders(Borders::ALL).title(" Status "));
    frame.render_widget(status, chunks[2]);

    match &app.screen {
        Screen::InputName { purpose, buffer } => {
            let popup = centered_rect(60, 25, area);
            frame.render_widget(Clear, popup);
            let label = match purpose {
                InputPurpose::Save => "Save session as (enter confirm, esc cancel)",
                InputPurpose::Rename { .. } => "Rename session to (enter confirm, esc cancel)",
            };
            let paragraph = Paragraph::new(Line::from(vec![
                Span::raw(label),
                Span::raw("\n\n"),
                Span::styled(
                    format!("{buffer}_"),
                    Style::default().add_modifier(Modifier::UNDERLINED),
                ),
            ]))
            .wrap(Wrap { trim: false })
            .block(Block::default().borders(Borders::ALL).title(" Name "));
            frame.render_widget(paragraph, popup);
        }
        Screen::ConfirmDelete { name } => {
            let popup = centered_rect(50, 20, area);
            frame.render_widget(Clear, popup);
            let paragraph = Paragraph::new(format!(
                "Delete session '{name}'?\n\nPress 'y' to confirm, any other key cancels."
            ))
            .wrap(Wrap { trim: true })
            .block(Block::default().borders(Borders::ALL).title(" Confirm "));
            frame.render_widget(paragraph, popup);
        }
        _ => {}
    }
}

fn format_timestamp(secs: u64) -> String {
    // Minimal UTC-free relative-ish display: show the raw epoch date via libc localtime.
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    let t = secs as libc::time_t;
    unsafe {
        libc::localtime_r(&t, &mut tm);
    }
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        tm.tm_year + 1900,
        tm.tm_mon + 1,
        tm.tm_mday,
        tm.tm_hour,
        tm.tm_min
    )
}
