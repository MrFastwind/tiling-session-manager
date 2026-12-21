use tsm::model::{Rule, RuleAction, RulesMode};
use tsm::rules::{expand_command, Ruleset, WindowSubject};

fn subject<'a>(app_id: &'a str, title: &'a str) -> WindowSubject<'a> {
    WindowSubject {
        app_id,
        title,
        exe: "/usr/bin/app",
        workspace: "1",
        monitor: "DP-1",
    }
}

fn rule(action: RuleAction) -> Rule {
    Rule {
        name: None,
        action,
        match_app_id: None,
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
fn exclude_mode_includes_by_default() {
    let ruleset = Ruleset::compile(&[], RulesMode::Exclude).unwrap();
    let decision = ruleset.evaluate(&subject("Alacritty", "term"));
    assert!(decision.included);
    assert!(!decision.skip_launch);
    assert!(decision.matched_rule.is_none());
}

#[test]
fn allowlist_mode_excludes_by_default() {
    let ruleset = Ruleset::compile(&[], RulesMode::Allowlist).unwrap();
    let decision = ruleset.evaluate(&subject("Alacritty", "term"));
    assert!(!decision.included);
}

#[test]
fn glob_matching_is_case_insensitive_and_anchored() {
    let mut r = rule(RuleAction::Exclude);
    r.name = Some("No telegram".into());
    r.match_app_id = Some("org.telegram.desktop".into());
    let ruleset = Ruleset::compile(&[r], RulesMode::Exclude).unwrap();

    let d = ruleset.evaluate(&subject("ORG.Telegram.Desktop", "chat"));
    assert!(!d.included);
    assert_eq!(d.matched_rule.as_deref(), Some("No telegram"));

    // Glob must match the whole app id, not a substring.
    let d = ruleset.evaluate(&subject("org.telegram.desktop.extra", "chat"));
    assert!(d.included);
}

#[test]
fn regex_patterns_are_supported() {
    let mut r = rule(RuleAction::Exclude);
    r.match_title = Some("re:^Spotify".into());
    let ruleset = Ruleset::compile(&[r], RulesMode::Exclude).unwrap();
    assert!(
        !ruleset
            .evaluate(&subject("spotify", "Spotify Premium"))
            .included
    );
    assert!(
        ruleset
            .evaluate(&subject("spotify", "Other window"))
            .included
    );
}

#[test]
fn all_match_fields_are_anded() {
    let mut r = rule(RuleAction::Exclude);
    r.match_app_id = Some("vivaldi*".into());
    r.match_monitor = Some("DVI-D-1".into());
    let ruleset = Ruleset::compile(&[r], RulesMode::Exclude).unwrap();

    let mut s = subject("vivaldi-stable", "docs");
    s.monitor = "DVI-I-1";
    assert!(ruleset.evaluate(&s).included);

    s.monitor = "DVI-D-1";
    assert!(!ruleset.evaluate(&s).included);
}

#[test]
fn first_matching_rule_wins() {
    let mut first = rule(RuleAction::Exclude);
    first.match_app_id = Some("app".into());
    let mut second = rule(RuleAction::Include);
    second.match_app_id = Some("app".into());
    let ruleset = Ruleset::compile(&[first, second], RulesMode::Exclude).unwrap();
    assert!(!ruleset.evaluate(&subject("app", "")).included);
}

#[test]
fn actions_and_overrides_are_returned() {
    let mut include = rule(RuleAction::Restart);
    include.match_app_id = Some("Alacritty".into());
    include.command = Some(vec![
        "alacritty".into(),
        "--working-directory".into(),
        "{cwd}".into(),
    ]);
    include.cwd = Some("/tmp/work".into());
    include.workspace = Some("2".into());
    include.monitor = Some("DVI-D-1".into());

    let mut skip = rule(RuleAction::Skip);
    skip.match_app_id = Some("scratch".into());

    let ruleset = Ruleset::compile(&[include, skip], RulesMode::Exclude).unwrap();
    let d = ruleset.evaluate(&subject("alacritty", "term"));
    assert!(d.included);
    assert!(!d.skip_launch);
    assert_eq!(d.workspace.as_deref(), Some("2"));
    assert_eq!(d.monitor.as_deref(), Some("DVI-D-1"));
    assert_eq!(d.cwd.as_deref(), Some(std::path::Path::new("/tmp/work")));
    let expanded = expand_command(d.command.as_ref().unwrap(), d.cwd.as_deref());
    assert_eq!(expanded[2], "/tmp/work");

    let d = ruleset.evaluate(&subject("scratch", ""));
    assert!(d.included);
    assert!(d.skip_launch);
}

#[test]
fn invalid_patterns_are_rejected() {
    let mut r = rule(RuleAction::Exclude);
    r.match_app_id = Some("re:[unclosed".into());
    assert!(Ruleset::compile(&[r], RulesMode::Exclude).is_err());
}
