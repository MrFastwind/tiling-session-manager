use std::path::PathBuf;

use anyhow::{bail, Context, Result};
use regex::{Regex, RegexBuilder};

use crate::model::{Rule, RuleAction, RulesMode};

/// A window view used for rule matching.
pub struct WindowSubject<'a> {
    pub app_id: &'a str,
    pub title: &'a str,
    pub exe: &'a str,
    pub workspace: &'a str,
    pub monitor: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PatternField {
    AppId,
    Title,
    Exe,
    Workspace,
    Monitor,
}

fn compile_pattern(raw: &str, field: PatternField) -> Result<Regex> {
    if raw.is_empty() {
        bail!("empty pattern");
    }
    let (body, case_insensitive) = if let Some(re) = raw.strip_prefix("re:") {
        (re.to_string(), false)
    } else {
        let escaped = regex::escape(raw).replace(r"\*", ".*").replace(r"\?", ".");
        (format!("^(?:{escaped})$"), true)
    };
    let mut builder = RegexBuilder::new(&body);
    // App ids, executables, workspaces and monitors are matched without case.
    // Titles also default to case-insensitive for globs.
    if case_insensitive
        || matches!(
            field,
            PatternField::AppId
                | PatternField::Exe
                | PatternField::Workspace
                | PatternField::Monitor
        ) && !raw.starts_with("re:")
    {
        builder.case_insensitive(true);
    }
    builder
        .build()
        .with_context(|| format!("invalid pattern '{raw}'"))
}

pub fn validate_rule(rule: &Rule) -> Result<()> {
    if rule.action == RuleAction::Exclude && !rule.matches_any_field() && rule.command.is_some() {
        bail!("exclude rule must not set command");
    }
    if let Some(command) = &rule.command {
        if command.is_empty() {
            bail!("command override must not be empty");
        }
    }
    if let Some(cwd) = &rule.cwd {
        if cwd.as_os_str().is_empty() {
            bail!("cwd override must not be empty");
        }
    }
    check_pattern(&rule.match_app_id, PatternField::AppId, "match_app_id")?;
    check_pattern(&rule.match_title, PatternField::Title, "match_title")?;
    check_pattern(&rule.match_exe, PatternField::Exe, "match_exe")?;
    check_pattern(
        &rule.match_workspace,
        PatternField::Workspace,
        "match_workspace",
    )?;
    check_pattern(&rule.match_monitor, PatternField::Monitor, "match_monitor")?;
    Ok(())
}

fn check_pattern(pattern: &Option<String>, field: PatternField, label: &str) -> Result<()> {
    if let Some(pattern) = pattern {
        compile_pattern(pattern, field).with_context(|| label.to_string())?;
    }
    Ok(())
}

pub struct CompiledRule {
    pub index: usize,
    pub rule: Rule,
    app_id: Option<Regex>,
    title: Option<Regex>,
    exe: Option<Regex>,
    workspace: Option<Regex>,
    monitor: Option<Regex>,
}

impl CompiledRule {
    fn new(index: usize, rule: &Rule) -> Result<Self> {
        Ok(Self {
            index,
            rule: rule.clone(),
            app_id: opt_pattern(&rule.match_app_id, PatternField::AppId)?,
            title: opt_pattern(&rule.match_title, PatternField::Title)?,
            exe: opt_pattern(&rule.match_exe, PatternField::Exe)?,
            workspace: opt_pattern(&rule.match_workspace, PatternField::Workspace)?,
            monitor: opt_pattern(&rule.match_monitor, PatternField::Monitor)?,
        })
    }

    pub fn label(&self) -> String {
        match &self.rule.name {
            Some(name) if !name.is_empty() => name.clone(),
            _ => format!("rule #{}", self.index + 1),
        }
    }

    fn matches(&self, subject: &WindowSubject<'_>) -> bool {
        let checks = [
            self.app_id.as_ref().map(|r| r.is_match(subject.app_id)),
            self.title.as_ref().map(|r| r.is_match(subject.title)),
            self.exe.as_ref().map(|r| r.is_match(subject.exe)),
            self.workspace
                .as_ref()
                .map(|r| r.is_match(subject.workspace)),
            self.monitor.as_ref().map(|r| r.is_match(subject.monitor)),
        ];
        checks.iter().flatten().all(|matched| *matched)
    }
}

fn opt_pattern(pattern: &Option<String>, field: PatternField) -> Result<Option<Regex>> {
    pattern
        .as_deref()
        .map(|p| compile_pattern(p, field))
        .transpose()
}

#[derive(Debug, Clone, Default)]
pub struct Decision {
    pub included: bool,
    pub skip_launch: bool,
    pub matched_rule: Option<String>,
    pub command: Option<Vec<String>>,
    pub cwd: Option<PathBuf>,
    pub workspace: Option<String>,
    pub monitor: Option<String>,
}

pub struct Ruleset {
    mode: RulesMode,
    rules: Vec<CompiledRule>,
}

impl Ruleset {
    pub fn compile(rules: &[Rule], mode: RulesMode) -> Result<Self> {
        let mut compiled = Vec::with_capacity(rules.len());
        for (i, rule) in rules.iter().enumerate() {
            validate_rule(rule).with_context(|| format!("rule #{}", i + 1))?;
            compiled.push(CompiledRule::new(i, rule)?);
        }
        Ok(Self {
            mode,
            rules: compiled,
        })
    }

    pub fn empty(mode: RulesMode) -> Self {
        Self {
            mode,
            rules: Vec::new(),
        }
    }

    pub fn mode(&self) -> RulesMode {
        self.mode
    }

    pub fn rules(&self) -> &[CompiledRule] {
        &self.rules
    }

    pub fn evaluate(&self, subject: &WindowSubject<'_>) -> Decision {
        let default_included = self.mode == RulesMode::Exclude;
        for compiled in &self.rules {
            if !compiled.matches(subject) {
                continue;
            }
            let rule = &compiled.rule;
            let included = rule.action != RuleAction::Exclude;
            return Decision {
                included,
                skip_launch: rule.action == RuleAction::Skip,
                matched_rule: Some(compiled.label()),
                command: rule.command.clone(),
                cwd: rule.cwd.clone(),
                workspace: rule.workspace.clone(),
                monitor: rule.monitor.clone(),
            };
        }
        Decision {
            included: default_included,
            ..Decision::default()
        }
    }
}

/// Expand `{cwd}` placeholders in an override command.
pub fn expand_command(command: &[String], cwd: Option<&std::path::Path>) -> Vec<String> {
    let cwd = cwd.and_then(|p| p.to_str()).unwrap_or("");
    command
        .iter()
        .map(|arg| arg.replace("{cwd}", cwd))
        .collect()
}
