//! `nixpille shelld` — long-lived user daemon. Owns the Hyprland socket2
//! event stream, subscribes to UPower and logind, publishes
//! `com.nixpille.Shell1`.

use clap::Args as ClapArgs;
use std::sync::Arc;
use tokio::sync::{Mutex, broadcast, mpsc};
use tracing::{error, info, warn};
use zbus::Connection;
use futures_util::StreamExt;

use crate::config::Config;
use crate::dbus::logind::LogindManagerProxy;
use crate::dbus::shell_service::{self, BUS_NAME, OBJECT_PATH, Shell, State};
use crate::dbus::upower;

#[derive(ClapArgs)]
pub struct Args {}

pub fn run(_args: Args) -> Result<(), String> {
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("tokio runtime: {e}"))?
        .block_on(async_main())
}

async fn async_main() -> Result<(), String> {
    let config = Arc::new(Config::load()?);

    let session = Connection::session()
        .await
        .map_err(|e| format!("session bus: {e}"))?;
    let system = Connection::system()
        .await
        .map_err(|e| format!("system bus: {e}"))?;

    let state = Arc::new(State {
        config: config.clone(),
        submap: Mutex::new(String::new()),
        active_monitor_group: Mutex::new(None),
        battery_percentage: Mutex::new(0.0),
    });

    session
        .object_server()
        .at(OBJECT_PATH, Shell { state: state.clone() })
        .await
        .map_err(|e| format!("register shell interface: {e}"))?;
    session
        .request_name(BUS_NAME)
        .await
        .map_err(|e| format!("claim {BUS_NAME}: {e}"))?;

    info!("nixpille shelld listening on {BUS_NAME}");

    // Resolve the best monitor group for the currently-attached set, falling
    // back to enable-all (Hyprland's `,preferred,auto,1` semantics) when no
    // configured group fits. Auto-apply NEVER bypasses safety guards — a
    // misconfigured default cannot blackout the screen from this path.
    resolve_and_apply_monitors(&config, &state).await;

    let (stop_tx, _stop_rx) = broadcast::channel::<()>(1);

    {
        let conn = session.clone();
        let state = state.clone();
        let stop = stop_tx.subscribe();
        tokio::spawn(async move {
            if let Err(e) = hypr_loop(conn, state, stop).await {
                error!("hypr loop: {e}");
            }
        });
    }

    {
        let session = session.clone();
        let system = system.clone();
        let state = state.clone();
        let config = config.clone();
        let stop = stop_tx.subscribe();
        tokio::spawn(async move {
            if let Err(e) = battery_loop(system, session, state, config, stop).await {
                error!("battery loop: {e}");
            }
        });
    }

    {
        let system = system.clone();
        let stop = stop_tx.subscribe();
        tokio::spawn(async move {
            if let Err(e) = prepare_for_sleep_loop(system, stop).await {
                error!("logind loop: {e}");
            }
        });
    }

    tokio::signal::ctrl_c().await.ok();
    info!("shutting down");
    let _ = stop_tx.send(());
    Ok(())
}

enum HyprEvent {
    Submap(String),
    MonitorAdded(String),
    MonitorRemoved(String),
    #[allow(dead_code)]
    ActiveWindow(String, String),
}

async fn hypr_loop(
    conn: Connection,
    state: Arc<State>,
    mut stop: broadcast::Receiver<()>,
) -> Result<(), String> {
    use hyprland::event_listener::EventListener;

    let (tx, mut rx) = mpsc::unbounded_channel::<HyprEvent>();

    // hyprland 0.3 ships a blocking EventListener; drive it on a dedicated
    // OS thread and hand events to the async loop via an mpsc channel.
    std::thread::spawn(move || {
        let mut listener = EventListener::new();

        let tx_submap = tx.clone();
        listener.add_sub_map_changed_handler(move |name| {
            let _ = tx_submap.send(HyprEvent::Submap(name));
        });

        let tx_add = tx.clone();
        listener.add_monitor_added_handler(move |data| {
            let _ = tx_add.send(HyprEvent::MonitorAdded(data.name));
        });

        let tx_rm = tx.clone();
        listener.add_monitor_removed_handler(move |name| {
            let _ = tx_rm.send(HyprEvent::MonitorRemoved(name));
        });

        let tx_aw = tx.clone();
        listener.add_active_window_changed_handler(move |data| {
            if let Some(data) = data {
                let _ = tx_aw.send(HyprEvent::ActiveWindow(data.class, data.title));
            }
        });

        if let Err(e) = listener.start_listener() {
            error!("hyprland listener stopped: {e}");
        }
    });

    let path = zbus::zvariant::ObjectPath::try_from(OBJECT_PATH)
        .map_err(|e| format!("object path: {e}"))?;
    let emitter = zbus::object_server::SignalEmitter::new(&conn, path)
        .map_err(|e| format!("signal emitter: {e}"))?;

    loop {
        tokio::select! {
            _ = stop.recv() => return Ok(()),
            Some(event) = rx.recv() => match event {
                HyprEvent::Submap(name) => {
                    *state.submap.lock().await = name.clone();
                    let _ = Shell::submap_changed(&emitter, &name).await;
                }
                HyprEvent::MonitorAdded(name) | HyprEvent::MonitorRemoved(name) => {
                    // Resolve afresh: keep the active group if it's still
                    // viable, otherwise re-pick (or fall back to all).
                    resolve_and_apply_monitors_after_change(&state, &name).await;
                    let group = state.active_monitor_group.lock().await.clone();
                    let _ = Shell::monitors_changed(&emitter, &group.unwrap_or_default()).await;
                }
                HyprEvent::ActiveWindow(_, _) => {
                    // Room for future: emit active-window signals for waybar.
                }
            },
        }
    }
}

async fn battery_loop(
    system: Connection,
    session: Connection,
    state: Arc<State>,
    config: Arc<Config>,
    mut stop: broadcast::Receiver<()>,
) -> Result<(), String> {
    let device = upower::display_device(&system)
        .await
        .map_err(|e| format!("upower display device: {e}"))?;

    let path = zbus::zvariant::ObjectPath::try_from(OBJECT_PATH)
        .map_err(|e| format!("object path: {e}"))?;
    let emitter = zbus::object_server::SignalEmitter::new(&session, path)
        .map_err(|e| format!("signal emitter: {e}"))?;

    let low = config.battery.low_threshold.unwrap_or(20);
    let critical = config.battery.critical_threshold.unwrap_or(10);
    let mut notified_low = false;
    let mut notified_critical = false;

    let mut pct_stream = device.receive_percentage_changed().await;
    let mut state_stream = device.receive_state_changed().await;

    // Emit an initial snapshot so subscribers don't wait for the first
    // UPower change to see any state at all.
    publish(&emitter, &device, &state).await;

    loop {
        tokio::select! {
            _ = stop.recv() => return Ok(()),
            _ = pct_stream.next() => {
                let snap = publish(&emitter, &device, &state).await;
                if let Some(snap) = snap {
                    check_thresholds(&snap, low, critical, &mut notified_low, &mut notified_critical);
                }
            }
            _ = state_stream.next() => {
                publish(&emitter, &device, &state).await;
            }
        }
    }
}

async fn publish(
    emitter: &zbus::object_server::SignalEmitter<'_>,
    device: &upower::UPowerDeviceProxy<'_>,
    state: &State,
) -> Option<upower::BatterySnapshot> {
    match upower::snapshot(device).await {
        Ok(snap) => {
            *state.battery_percentage.lock().await = snap.percentage;
            let _ = Shell::battery_state_changed(
                emitter,
                snap.percentage,
                snap.state as u32,
            )
            .await;
            Some(snap)
        }
        Err(e) => {
            warn!("upower snapshot: {e}");
            None
        }
    }
}

fn check_thresholds(
    snap: &upower::BatterySnapshot,
    low: u8,
    critical: u8,
    notified_low: &mut bool,
    notified_critical: &mut bool,
) {
    if snap.state != upower::BatteryState::Discharging {
        *notified_low = false;
        *notified_critical = false;
        return;
    }
    let pct = snap.percentage as u8;
    if pct <= critical && !*notified_critical {
        let _ = notify_rust::Notification::new()
            .summary("Battery critical")
            .body(&format!("{pct}% remaining"))
            .urgency(notify_rust::Urgency::Critical)
            .show();
        *notified_critical = true;
    } else if pct <= low && !*notified_low {
        let _ = notify_rust::Notification::new()
            .summary("Battery low")
            .body(&format!("{pct}% remaining"))
            .urgency(notify_rust::Urgency::Normal)
            .show();
        *notified_low = true;
    }
}

async fn prepare_for_sleep_loop(
    system: Connection,
    mut stop: broadcast::Receiver<()>,
) -> Result<(), String> {
    let mgr = LogindManagerProxy::new(&system)
        .await
        .map_err(|e| format!("logind proxy: {e}"))?;
    let mut stream = mgr
        .receive_prepare_for_sleep()
        .await
        .map_err(|e| format!("prepare_for_sleep stream: {e}"))?;

    loop {
        tokio::select! {
            _ = stop.recv() => return Ok(()),
            Some(signal) = stream.next() => {
                if let Ok(args) = signal.args() {
                    info!("PrepareForSleep start={}", args.start);
                }
            }
        }
    }
}

// Silence unused-import warning when only some subscribers fire.
#[allow(dead_code)]
fn _unused(_: &shell_service::Shell) {}

/// Resolve & apply monitor configuration on `shelld` startup. Tries:
///   1. The best-fitting configured group (preferring `[monitors] default`).
///   2. If no group fits, `apply_all()` — every attached output at preferred
///      defaults. Never blackouts; never bypasses safety.
async fn resolve_and_apply_monitors(config: &Config, state: &Arc<crate::dbus::shell_service::State>) {
    let attached = match crate::hypr::current_monitors() {
        Ok(a) => a,
        Err(e) => {
            warn!("monitor resolve: hyprctl query failed: {e}");
            return;
        }
    };

    if let Some(group_name) = crate::cli::monitors::pick_startup_group(config, &attached) {
        match crate::cli::monitors::apply_group(config, &group_name) {
            Ok(()) => {
                info!(group = %group_name, "applied startup monitor group");
                *state.active_monitor_group.lock().await = Some(group_name);
                return;
            }
            Err(e) => warn!(group = %group_name, "guarded apply failed: {e}; falling back"),
        }
    } else {
        info!("no configured group fits attached outputs; falling back to apply-all");
    }

    if let Err(e) = crate::cli::monitors::apply_all() {
        warn!("apply-all fallback failed: {e}");
    }
    *state.active_monitor_group.lock().await = None;
}

/// Re-resolve after a hot-plug event. Keeps the active group if still viable
/// (so the user's manual override of `auto` survives plugging in another
/// screen). Otherwise re-picks; falls back to `apply_all` if nothing fits.
async fn resolve_and_apply_monitors_after_change(
    state: &Arc<crate::dbus::shell_service::State>,
    event_name: &str,
) {
    let attached = match crate::hypr::current_monitors() {
        Ok(a) => a,
        Err(e) => {
            warn!("monitor resolve after {event_name}: hyprctl query failed: {e}");
            return;
        }
    };

    let current = state.active_monitor_group.lock().await.clone();
    let viable = current.as_ref().is_some_and(|name| {
        state
            .config
            .monitors
            .groups
            .get(name)
            .is_some_and(|g| crate::cli::monitors::is_group_viable(g, &attached))
    });

    if viable {
        if let Some(ref group_name) = current {
            // Same group still fits; re-apply to settle x-positions, etc.
            if let Err(e) = crate::cli::monitors::apply_group(&state.config, group_name) {
                warn!(group = %group_name, "re-apply after {event_name} failed: {e}");
            } else {
                info!(group = %group_name, event = %event_name, "re-applied active group after monitor change");
            }
        }
        return;
    }

    if let Some(new_group) = crate::cli::monitors::pick_startup_group(&state.config, &attached) {
        match crate::cli::monitors::apply_group(&state.config, &new_group) {
            Ok(()) => {
                info!(group = %new_group, event = %event_name, "auto-switched after monitor change");
                *state.active_monitor_group.lock().await = Some(new_group);
                return;
            }
            Err(e) => warn!(group = %new_group, "auto-switch failed: {e}; falling back"),
        }
    } else {
        info!(event = %event_name, "no group fits new layout; falling back to apply-all");
    }

    if let Err(e) = crate::cli::monitors::apply_all() {
        warn!("apply-all fallback failed: {e}");
    }
    *state.active_monitor_group.lock().await = None;
}
