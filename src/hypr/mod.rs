//! Thin project-specific helpers over the `hyprland` crate. We depend on
//! the crate (it parses `hyprctl -j`, handles socket1/socket2) instead of
//! hand-rolling IPC.

use hyprland::data::{Monitor, Monitors};
use hyprland::error::HyprError;
use hyprland::keyword::Keyword;
use hyprland::shared::{HyprData, HyprDataVec};

/// Current set of monitors as reported by Hyprland.
pub fn current_monitors() -> Result<Vec<Monitor>, HyprError> {
    Monitors::get().map(|ms| ms.to_vec())
}

/// Send `hyprctl keyword monitor <value>`.
pub fn set_monitor(value: &str) -> Result<(), HyprError> {
    Keyword::set("monitor", value)?;
    Ok(())
}

/// Send `hyprctl keyword workspace <value>`.
pub fn set_workspace(value: &str) -> Result<(), HyprError> {
    Keyword::set("workspace", value)?;
    Ok(())
}
