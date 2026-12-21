use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

pub const SCHEMA_VERSION: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceKind {
    /// A tag on a MangoWM monitor (1-based index).
    Tag,
    /// A named workspace (niri).
    Workspace,
    /// A positional workspace index (niri, 1-based).
    Index,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct WorkspaceId {
    pub kind: WorkspaceKind,
    pub value: String,
}

impl WorkspaceId {
    pub fn tag(index: u32) -> Self {
        Self {
            kind: WorkspaceKind::Tag,
            value: index.to_string(),
        }
    }

    pub fn index(index: u32) -> Self {
        Self {
            kind: WorkspaceKind::Index,
            value: index.to_string(),
        }
    }

    pub fn named(name: impl Into<String>) -> Self {
        Self {
            kind: WorkspaceKind::Workspace,
            value: name.into(),
        }
    }

    pub fn numeric_value(&self) -> Option<u32> {
        match self.kind {
            WorkspaceKind::Tag | WorkspaceKind::Index => self.value.parse().ok(),
            WorkspaceKind::Workspace => None,
        }
    }

    pub fn is_numeric(&self) -> bool {
        self.numeric_value().is_some()
    }
}

impl fmt::Display for WorkspaceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            WorkspaceKind::Tag => write!(f, "tag:{}", self.value),
            WorkspaceKind::Workspace => write!(f, "workspace:{}", self.value),
            WorkspaceKind::Index => write!(f, "index:{}", self.value),
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum WindowState {
    #[default]
    Tiled,
    Floating,
    Fullscreen,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct WindowEntry {
    /// Application id reported by the compositor (app_id on niri, appid on MangoWM).
    pub app_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exe: Option<PathBuf>,
    /// Launch argv captured from /proc/<pid>/cmdline. Empty means no known command.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub launch: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    pub monitor: String,
    pub workspace: WorkspaceId,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub geometry: Option<Geometry>,
    #[serde(default)]
    pub state: WindowState,
    /// Placement sequence within the session.
    #[serde(default)]
    pub order: u32,
    /// Column index (1-based) when the backend exposes columns, for example niri.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    #[serde(default)]
    pub focused: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct SessionScope {
    /// current | all | monitor | workspace
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Session {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<SessionScope>,
    /// Per-session rules. Evaluated before global rules on restore.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rules: Vec<Rule>,
    /// Optional per-session rule mode override.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rules_mode: Option<RulesMode>,
    #[serde(default)]
    pub windows: Vec<WindowEntry>,
}

fn default_schema_version() -> u32 {
    SCHEMA_VERSION
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RulesMode {
    /// All windows included unless a rule excludes them.
    #[default]
    Exclude,
    /// No windows included unless a rule includes them.
    Allowlist,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RuleAction {
    Exclude,
    Include,
    /// Include the window, launch it again, optionally with an overridden command.
    #[default]
    Restart,
    /// Keep the window in the session file, but do not launch it on restore.
    Skip,
}

/// A filtering rule. All provided match fields must match (AND).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Rule {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default)]
    pub action: RuleAction,
    /// Glob or `re:<regex>` pattern, case-insensitive for app_id/exe.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_app_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_exe: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_workspace: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub match_monitor: Option<String>,
    /// Override launch argv on restore. `{cwd}` in any arg expands to the entry cwd.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<PathBuf>,
    /// Override the target workspace on restore (resolved by the active backend).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub workspace: Option<String>,
    /// Override the target monitor on restore.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monitor: Option<String>,
}

impl Rule {
    pub fn matches_any_field(&self) -> bool {
        self.match_app_id.is_some()
            || self.match_title.is_some()
            || self.match_exe.is_some()
            || self.match_workspace.is_some()
            || self.match_monitor.is_some()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Config {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    #[serde(default)]
    pub rules_mode: RulesMode,
    #[serde(default = "default_restore_timeout_ms")]
    pub restore_timeout_ms: u64,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

fn default_restore_timeout_ms() -> u64 {
    8000
}

impl Default for Config {
    fn default() -> Self {
        Self {
            schema_version: SCHEMA_VERSION,
            rules_mode: RulesMode::Exclude,
            restore_timeout_ms: default_restore_timeout_ms(),
            rules: Vec::new(),
        }
    }
}
