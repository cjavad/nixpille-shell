//! Typed view of `~/.config/nixpille/config.toml`. Every section is
//! optional so `nixpille greeter`/`locker` remain usable without any
//! config file present.

use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub monitors: MonitorsConfig,
    pub battery: BatteryConfig,
    pub osd: OsdConfig,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorsConfig {
    /// Group name → per-output spec.
    pub groups: BTreeMap<String, MonitorGroup>,
    /// Group to apply on boot, if set.
    pub default: Option<String>,
    /// Seconds the interactive switch waits before auto-reverting.
    /// Overridden by `--timeout` on the CLI; falls back to 15 if unset.
    pub confirm_timeout_secs: Option<u64>,
}

pub type MonitorGroup = BTreeMap<String, MonitorSpec>;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MonitorSpec {
    /// e.g. "2560x1440@165", "preferred", "highrr"
    pub mode: Option<String>,
    /// Fractional scale (e.g. 1.5, 2.0).
    pub scale: Option<f32>,
    /// "auto", "0x0", "1920x0", etc.
    pub position: Option<String>,
    /// Workspaces to bind to this output via `workspace = name, monitor:<name>`.
    pub workspaces: Option<Vec<u32>>,
    /// If true, emit `monitor=<name>,disable`.
    pub disabled: Option<bool>,
    /// Hyprland transform code 0-7.
    pub transform: Option<u8>,
    /// Override of the reflective mirror source monitor.
    pub mirror: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct BatteryConfig {
    pub low_threshold: Option<u8>,
    pub critical_threshold: Option<u8>,
    /// Poll every N seconds when UPower subscription is unavailable.
    pub poll_interval_secs: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OsdConfig {
    pub timeout_ms: Option<u32>,
    pub position: Option<String>,
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        Some(dirs::config_dir()?.join("nixpille").join("config.toml"))
    }

    pub fn load() -> Result<Self, String> {
        let Some(path) = Self::path() else {
            return Ok(Self::default());
        };
        if !path.exists() {
            return Ok(Self::default());
        }
        let s = std::fs::read_to_string(&path)
            .map_err(|e| format!("reading {}: {e}", path.display()))?;
        toml::from_str(&s).map_err(|e| format!("parsing {}: {e}", path.display()))
    }
}
