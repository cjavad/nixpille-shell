//! `com.nixpille.Shell1` — the D-Bus face of `nixpille shelld`. Other
//! subcommands (and waybar modules, hotkey handlers, third-party scripts)
//! query current state and receive signals through this interface.

use tokio::sync::Mutex;
use zbus::{interface, object_server::SignalEmitter};

use crate::config::Config;

pub const BUS_NAME: &str = "com.nixpille.Shell1";
pub const OBJECT_PATH: &str = "/com/nixpille/Shell1";

/// Shelld state exposed over D-Bus. Daemon code holds the `State`, cloning
/// the owning `Arc` into the zbus interface.
pub struct State {
    pub config: std::sync::Arc<Config>,
    pub submap: Mutex<String>,
    pub active_monitor_group: Mutex<Option<String>>,
    pub battery_percentage: Mutex<f64>,
}

pub struct Shell {
    pub state: std::sync::Arc<State>,
}

#[interface(name = "com.nixpille.Shell1")]
impl Shell {
    /// Current Hyprland submap name (empty = default submap).
    async fn get_submap(&self) -> String {
        self.state.submap.lock().await.clone()
    }

    /// Active monitor group if one was last applied; empty string otherwise.
    async fn get_active_monitor_group(&self) -> String {
        self.state
            .active_monitor_group
            .lock()
            .await
            .clone()
            .unwrap_or_default()
    }

    /// Current battery percentage as last seen from UPower.
    async fn get_battery_percentage(&self) -> f64 {
        *self.state.battery_percentage.lock().await
    }

    /// Switch to a monitor group defined in config. Always runs the
    /// blackout / missing-output guards — D-Bus callers cannot brick the
    /// display. If the safety check refuses, the call returns `Failed` and
    /// nothing is applied.
    async fn switch_monitor_group(
        &self,
        name: &str,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        crate::cli::monitors::apply_group(&self.state.config, name)
            .map_err(|e| zbus::fdo::Error::Failed(format!("{e}")))?;
        *self.state.active_monitor_group.lock().await = Some(name.to_string());
        Self::monitors_changed(&emitter, name).await?;
        Ok(())
    }

    /// Apply the all-attached fallback layout (every output at preferred
    /// mode, scale 1, auto position). The "panic button" — never bypasses
    /// safety because it only enables, never disables.
    async fn apply_all_monitors(
        &self,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) -> zbus::fdo::Result<()> {
        crate::cli::monitors::apply_all()
            .map_err(|e| zbus::fdo::Error::Failed(format!("{e}")))?;
        *self.state.active_monitor_group.lock().await = None;
        Self::monitors_changed(&emitter, "").await?;
        Ok(())
    }

    #[zbus(signal)]
    pub async fn submap_changed(emitter: &SignalEmitter<'_>, submap: &str)
        -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn monitors_changed(emitter: &SignalEmitter<'_>, group: &str)
        -> zbus::Result<()>;

    #[zbus(signal)]
    pub async fn battery_state_changed(
        emitter: &SignalEmitter<'_>,
        percentage: f64,
        state: u32,
    ) -> zbus::Result<()>;
}
