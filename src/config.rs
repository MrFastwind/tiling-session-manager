use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::model::{Config, SCHEMA_VERSION};

pub const APP_DIR: &str = "tiling-session-manager";

/// Resolve the config directory: explicit flag, TSM_CONFIG_DIR, XDG_CONFIG_HOME, HOME.
pub fn resolve_config_dir(explicit: Option<&Path>) -> Result<PathBuf> {
    if let Some(path) = explicit {
        return Ok(path.to_path_buf());
    }
    if let Ok(path) = std::env::var("TSM_CONFIG_DIR") {
        if !path.is_empty() {
            return Ok(PathBuf::from(path));
        }
    }
    if let Ok(xdg) = std::env::var("XDG_CONFIG_HOME") {
        if !xdg.is_empty() {
            return Ok(PathBuf::from(xdg).join(APP_DIR));
        }
    }
    let home = std::env::var("HOME").context("HOME is not set and no --config-dir was given")?;
    Ok(PathBuf::from(home).join(".config").join(APP_DIR))
}

pub fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.toml")
}

pub fn sessions_dir(dir: &Path) -> PathBuf {
    dir.join("sessions")
}

pub fn load_config(dir: &Path) -> Result<Config> {
    let path = config_path(dir);
    if !path.exists() {
        return Ok(Config::default());
    }
    let text =
        fs::read_to_string(&path).with_context(|| format!("failed to read {}", path.display()))?;
    let config: Config =
        toml::from_str(&text).with_context(|| format!("failed to parse {}", path.display()))?;
    validate_config(&config)?;
    Ok(config)
}

pub fn validate_config(config: &Config) -> Result<()> {
    if config.schema_version != SCHEMA_VERSION {
        bail!(
            "unsupported config schema_version {} (expected {})",
            config.schema_version,
            SCHEMA_VERSION
        );
    }
    if config.restore_timeout_ms == 0 {
        bail!("restore_timeout_ms must be greater than 0");
    }
    for (i, rule) in config.rules.iter().enumerate() {
        crate::rules::validate_rule(rule).with_context(|| format!("config rule #{}", i + 1))?;
    }
    Ok(())
}

/// Write a commented default config file if none exists.
pub fn init_config(dir: &Path) -> Result<PathBuf> {
    fs::create_dir_all(dir).with_context(|| format!("failed to create {}", dir.display()))?;
    let path = config_path(dir);
    if path.exists() {
        return Ok(path);
    }
    let default = r#"# tiling-session-manager configuration
schema_version = 1

# "exclude": include every window unless a rule excludes it.
# "allowlist": exclude every window unless a rule includes it.
rules_mode = "exclude"

# How long to wait for a spawned window to appear during restore.
restore_timeout_ms = 8000

# Filtering rules. First matching rule wins; session rules run before global rules.
# Match fields are case-insensitive globs, or "re:<regex>" for raw regular expressions.
# Actions: "exclude" | "include" | "restart" | "skip".
#
# [[rules]]
# name = "No Telegram"
# action = "exclude"
# match_app_id = "org.telegram.desktop"
#
# [[rules]]
# name = "Alacritty needs cwd"
# action = "restart"
# match_app_id = "Alacritty"
# command = ["alacritty", "--working-directory", "{cwd}"]
"#;
    fs::write(&path, default).with_context(|| format!("failed to write {}", path.display()))?;
    Ok(path)
}
