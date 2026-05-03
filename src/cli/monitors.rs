//! `nixpille monitors` — Hyprland monitor-group switcher driven by
//! `~/.config/nixpille/config.toml`. Replacement for the hand-rolled
//! `monitors` bash script in the user's nixpille nixos config.

use clap::{Args as ClapArgs, Subcommand as ClapSubcommand};
use hyprland::data::Monitor;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use tracing::{debug, error, info, instrument, warn};

use crate::config::{Config, MonitorGroup, MonitorSpec};
use crate::hypr;

#[derive(ClapArgs)]
pub struct Args {
    #[clap(subcommand)]
    pub command: Cmd,
}

#[derive(ClapSubcommand)]
pub enum Cmd {
    /// List configured groups.
    List,
    /// Show currently attached outputs and their modes.
    Status,
    /// Print every group name to stdout, one per line (for shell completion).
    Groups,
    /// Apply group <name> to Hyprland.
    Switch(SwitchArgs),
    /// Re-enable every attached output at preferred mode + auto position +
    /// scale 1. The "panic button" — equivalent to Hyprland's
    /// `monitor=,preferred,auto,1` wildcard.
    All,
    /// Print the group `auto` would pick for the currently-attached set,
    /// without applying anything.
    Auto {
        /// Apply the picked group instead of just printing it.
        #[clap(long)]
        apply: bool,
    },
}

#[derive(ClapArgs)]
pub struct SwitchArgs {
    /// Group name defined under `[monitors.groups.*]`.
    pub name: String,

    /// Print the keyword lines that would be sent without applying anything.
    #[clap(long)]
    pub dry_run: bool,

    /// Apply and exit immediately — no confirmation, no auto-revert.
    /// Use this from non-interactive contexts (shelld, hooks, scripts).
    #[clap(long)]
    pub no_confirm: bool,

    /// Seconds to wait for confirmation before auto-reverting.
    /// Falls back to `[monitors] confirm_timeout_secs`, then 15.
    #[clap(long, short = 't')]
    pub timeout: Option<u64>,

    /// Bypass pre-apply guards (missing outputs, would-blackout).
    #[clap(long)]
    pub force: bool,
}

pub fn run(args: Args) -> Result<(), String> {
    let config = Config::load()?;
    match args.command {
        Cmd::List => list(&config),
        Cmd::Status => status(),
        Cmd::Groups => groups(&config),
        Cmd::Switch(switch_args) => switch(&config, switch_args),
        Cmd::All => apply_all(),
        Cmd::Auto { apply } => auto(&config, apply),
    }
}

#[instrument(skip_all)]
fn auto(config: &Config, apply: bool) -> Result<(), String> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Err("not in a Hyprland session (HYPRLAND_INSTANCE_SIGNATURE unset)".into());
    }
    let attached = hypr::current_monitors().map_err(|e| format!("hyprctl query: {e}"))?;
    match pick_startup_group(config, &attached) {
        Some(name) => {
            if apply {
                let _lock = acquire_lock()?;
                apply_group(config, &name)?;
                info!(group = %name, "applied auto-detected group");
            } else {
                println!("{name}");
            }
            Ok(())
        }
        None => {
            if apply {
                warn!("no group matches; falling back to apply-all");
                let _lock = acquire_lock()?;
                apply_all()
            } else {
                println!("(no matching group; would fall back to apply-all)");
                Ok(())
            }
        }
    }
}

fn list(config: &Config) -> Result<(), String> {
    if config.monitors.groups.is_empty() {
        println!("(no groups configured)");
        return Ok(());
    }
    for (name, group) in &config.monitors.groups {
        println!("{name}");
        for (output, spec) in group {
            println!("  {output}: {}", render_spec(spec));
        }
    }
    Ok(())
}

fn groups(config: &Config) -> Result<(), String> {
    for name in config.monitors.groups.keys() {
        println!("{name}");
    }
    Ok(())
}

fn status() -> Result<(), String> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Err("not in a Hyprland session (HYPRLAND_INSTANCE_SIGNATURE unset)".into());
    }
    let monitors = hypr::current_monitors().map_err(|e| format!("hyprctl query: {e}"))?;
    for m in monitors {
        println!(
            "{name} {width}x{height}@{rate:.0} scale {scale} at {x}x{y}{dpms}{focus}",
            name = m.name,
            width = m.width,
            height = m.height,
            rate = m.refresh_rate,
            scale = m.scale,
            x = m.x,
            y = m.y,
            dpms = if m.dpms_status { "" } else { " (dpms off)" },
            focus = if m.focused { " [focused]" } else { "" },
        );
        // EDID description — what `desc:<…>` matchers in config compare
        // against. Print verbatim so config can copy-paste it.
        println!("    desc: {}", m.description);
    }
    Ok(())
}

#[instrument(skip_all, fields(group = %args.name, force = args.force))]
fn switch(config: &Config, args: SwitchArgs) -> Result<(), String> {
    let group = config
        .monitors
        .groups
        .get(&args.name)
        .ok_or_else(|| format!("unknown monitor group '{}'", args.name))?;

    if args.dry_run {
        print_dry_run(&args.name, group);
        return Ok(());
    }

    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Err("not in a Hyprland session (HYPRLAND_INSTANCE_SIGNATURE unset)".into());
    }

    let _lock = acquire_lock()?;
    let attached = hypr::current_monitors().map_err(|e| format!("hyprctl query: {e}"))?;
    debug!(count = attached.len(), "captured pre-switch state");

    if !args.force {
        check_pre_apply(group, &attached)?;
    }

    let snapshot = MonitorSnapshot::capture(&attached);
    apply(group)?;

    // Post-apply blackout check: if Hyprland left us with zero powered displays,
    // revert immediately without waiting for the user — they can't see a prompt
    // on a screen that's off.
    let after = hypr::current_monitors().map_err(|e| format!("hyprctl post-apply: {e}"))?;
    if !after.iter().any(|m| m.dpms_status) {
        error!("post-apply check: no active displays, reverting");
        snapshot.apply()?;
        return Err("aborted: would have left you with no displays".into());
    }

    if args.no_confirm {
        info!("applied (no-confirm)");
        return Ok(());
    }

    let timeout_secs = args
        .timeout
        .or(config.monitors.confirm_timeout_secs)
        .unwrap_or(15);

    match prompt_decision(&args.name, timeout_secs) {
        Decision::Commit => {
            info!("kept");
            Ok(())
        }
        Decision::Revert => {
            warn!("reverting on user request");
            snapshot.apply()?;
            Err("reverted".into())
        }
        Decision::Timeout => {
            warn!("confirmation timed out, reverting");
            snapshot.apply()?;
            Err("reverted (timeout)".into())
        }
    }
}

/// Apply a named group from a non-interactive caller (`shelld` startup,
/// hot-plug handler, D-Bus `SwitchMonitorGroup` method).
///
/// Always runs the blackout + missing-output guards. A misconfigured
/// default group physically cannot brick the display from this path —
/// callers that need to override safety must go through the interactive
/// `nixpille monitors switch --force` flow, which is gated by the post-apply
/// rollback timer (so user presence is required to commit).
pub fn apply_group(config: &Config, name: &str) -> Result<(), String> {
    let group = config
        .monitors
        .groups
        .get(name)
        .ok_or_else(|| format!("unknown monitor group '{name}'"))?;
    let attached = hypr::current_monitors().map_err(|e| format!("hyprctl query: {e}"))?;
    check_pre_apply(group, &attached)?;
    apply(group)
}

/// Re-enable every attached output at preferred defaults. Equivalent to
/// Hyprland's `monitor=,preferred,auto,1` catch-all. Safe by construction —
/// it only enables things, never disables — so auto-apply paths can use it
/// as the fallback when no configured group fits.
pub fn apply_all() -> Result<(), String> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Err("not in a Hyprland session (HYPRLAND_INSTANCE_SIGNATURE unset)".into());
    }
    let attached = hypr::current_monitors().map_err(|e| format!("hyprctl query: {e}"))?;
    if attached.is_empty() {
        warn!("no monitors attached; setting only the wildcard catch-all");
    }
    for m in &attached {
        hypr::set_monitor(&format!("{},preferred,auto,1", m.name))
            .map_err(|e| format!("enabling {}: {e}", m.name))?;
    }
    // Catch-all for any hot-plug that arrives after this call.
    hypr::set_monitor(",preferred,auto,1").map_err(|e| format!("catch-all: {e}"))?;
    info!(count = attached.len(), "applied all-attached layout");
    notify_waybar();
    Ok(())
}

/// Ask systemd (over D-Bus) to reload `waybar.service`. The home-manager
/// unit's `ExecReload` sends `SIGUSR2` to waybar, which is its
/// re-read-config-and-rebuild-bars signal — the cheapest way to make per-
/// monitor bars track a fresh layout. Fire-and-forget on a worker thread:
/// failures are logged but never fail a monitor switch (waybar may not be
/// running, or the unit may not exist on every machine).
fn notify_waybar() {
    std::thread::spawn(|| match reload_waybar_blocking() {
        Ok(_) => debug!("waybar reload requested"),
        Err(e) => warn!(error = %e, "waybar reload failed"),
    });
}

fn reload_waybar_blocking() -> Result<(), String> {
    let conn = zbus::blocking::Connection::session()
        .map_err(|e| format!("connecting to session bus: {e}"))?;
    let proxy = zbus::blocking::Proxy::new(
        &conn,
        "org.freedesktop.systemd1",
        "/org/freedesktop/systemd1",
        "org.freedesktop.systemd1.Manager",
    )
    .map_err(|e| format!("building systemd1 proxy: {e}"))?;
    let _job: zbus::zvariant::OwnedObjectPath = proxy
        .call("ReloadUnit", &("waybar.service", "replace"))
        .map_err(|e| format!("ReloadUnit call: {e}"))?;
    Ok(())
}

/// True if every required (non-disabled) key in `group` matches an attached
/// output. Used by hot-plug handling to decide whether to keep the active
/// group or re-pick.
pub fn is_group_viable(group: &MonitorGroup, attached: &[Monitor]) -> bool {
    group
        .iter()
        .filter(|(_, spec)| !spec.disabled.unwrap_or(false))
        .all(|(key, _)| key_attached(key, attached))
}

/// Pick the best monitor group for the currently-attached outputs. Used by
/// `shelld` to pick a viable startup layout, and to react to hot-plug.
///
/// Algorithm: filter to groups whose every non-disabled key matches an
/// attached output (by connector name, or by `desc:<edid>` description
/// prefix), then prefer the configured `[monitors] default` if viable, else
/// pick the group with the most enabled outputs (most-specific match wins).
pub fn pick_startup_group(config: &Config, attached: &[Monitor]) -> Option<String> {
    let viable: Vec<(&String, &MonitorGroup)> = config
        .monitors
        .groups
        .iter()
        .filter(|(_, group)| is_group_viable(group, attached))
        .collect();

    if viable.is_empty() {
        return None;
    }

    if let Some(default) = config.monitors.default.as_deref() {
        if viable.iter().any(|(name, _)| name.as_str() == default) {
            return Some(default.to_string());
        }
    }

    viable
        .into_iter()
        .max_by_key(|(_, group)| {
            group
                .iter()
                .filter(|(_, s)| !s.disabled.unwrap_or(false))
                .count()
        })
        .map(|(name, _)| name.clone())
}

fn key_matches(key: &str, monitor: &Monitor) -> bool {
    if let Some(desc) = key.strip_prefix("desc:") {
        monitor.description.starts_with(desc)
    } else {
        monitor.name == key
    }
}

fn key_attached(key: &str, attached: &[Monitor]) -> bool {
    attached.iter().any(|m| key_matches(key, m))
}

fn apply(group: &MonitorGroup) -> Result<(), String> {
    if std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE").is_none() {
        return Err("not in a Hyprland session (HYPRLAND_INSTANCE_SIGNATURE unset)".into());
    }
    // Disable step first so Hyprland's layout solver doesn't try to keep
    // outputs alive that are about to drop.
    for (output, spec) in group {
        if spec.disabled.unwrap_or(false) {
            hypr::set_monitor(&format!("{output},disable"))
                .map_err(|e| format!("disabling {output}: {e}"))?;
        }
    }
    // Sort enables by x-position so we never go through a transient layout
    // where two outputs sit on top of each other (which Hyprland flags with
    // an overlap warning even if the final state is well-formed).
    let mut enables: Vec<(&String, &MonitorSpec)> = group
        .iter()
        .filter(|(_, spec)| !spec.disabled.unwrap_or(false))
        .collect();
    enables.sort_by_key(|(_, spec)| position_x(spec.position.as_deref()));
    for (output, spec) in enables {
        hypr::set_monitor(&render_monitor_line(output, spec))
            .map_err(|e| format!("setting {output}: {e}"))?;
        if let Some(workspaces) = &spec.workspaces {
            for ws in workspaces {
                hypr::set_workspace(&format!("{ws},monitor:{output}"))
                    .map_err(|e| format!("binding ws {ws} to {output}: {e}"))?;
            }
        }
    }
    notify_waybar();
    Ok(())
}

/// Parse the x component of a `"<x>x<y>"` position string for sort order.
/// Unknown / `auto` positions sink to the end so explicit placements happen
/// first.
fn position_x(position: Option<&str>) -> i64 {
    let Some(p) = position else {
        return i64::MAX;
    };
    p.split_once('x')
        .and_then(|(x, _)| x.parse::<i64>().ok())
        .unwrap_or(i64::MAX)
}

fn check_pre_apply(group: &MonitorGroup, attached: &[Monitor]) -> Result<(), String> {
    // Required (non-disabled) keys that don't match any attached output —
    // either by connector name or by `desc:` description prefix.
    let missing: Vec<&str> = group
        .iter()
        .filter(|(_, spec)| !spec.disabled.unwrap_or(false))
        .filter(|(key, _)| !key_attached(key, attached))
        .map(|(key, _)| key.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "group requires outputs not currently connected: {} (--force to apply anyway)",
            missing.join(", ")
        ));
    }

    // Would any currently-active output remain enabled after the switch?
    let any_active_remains = attached.iter().any(|m| {
        if !m.dpms_status {
            return false;
        }
        match group.iter().find(|(k, _)| key_matches(k, m)) {
            None => true, // not touched by this group, keeps current state
            Some((_, spec)) => !spec.disabled.unwrap_or(false),
        }
    });
    if !any_active_remains {
        return Err(
            "applying this group would leave you with no active displays \
             (--force to apply anyway)"
                .into(),
        );
    }

    Ok(())
}


fn print_dry_run(name: &str, group: &MonitorGroup) {
    println!("dry-run: '{name}' would issue:");
    for (output, spec) in group {
        if spec.disabled.unwrap_or(false) {
            println!("  hyprctl keyword monitor {output},disable");
        } else {
            println!(
                "  hyprctl keyword monitor {}",
                render_monitor_line(output, spec)
            );
            if let Some(ws) = &spec.workspaces {
                for w in ws {
                    println!("  hyprctl keyword workspace {w},monitor:{output}");
                }
            }
        }
    }
}

fn acquire_lock() -> Result<File, String> {
    let dir: PathBuf = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .or_else(dirs::runtime_dir)
        .ok_or_else(|| "no XDG_RUNTIME_DIR for lock file".to_string())?;
    let path = dir.join("nixpille-monitors.lock");
    let file = OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&path)
        .map_err(|e| format!("opening lock {}: {e}", path.display()))?;
    file.lock()
        .map_err(|e| format!("locking {}: {e}", path.display()))?;
    Ok(file)
}

#[derive(Debug)]
enum Decision {
    Commit,
    Revert,
    Timeout,
}

/// Block waiting for the user to confirm or reject the switch. Sources, in
/// priority order: stdin (Y/Enter, n/anything else), notify-send action
/// buttons (Keep / Revert), or the timeout. The first answer wins.
fn prompt_decision(group: &str, timeout_secs: u64) -> Decision {
    let timeout = Duration::from_secs(timeout_secs);
    let (tx, rx) = mpsc::channel::<Decision>();

    // Terminal prompt.
    {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut s = String::new();
            let read = std::io::stdin().read_line(&mut s);
            let decision = match read {
                Ok(_) => match s.trim().to_lowercase().as_str() {
                    "y" | "yes" | "" => Decision::Commit,
                    _ => Decision::Revert,
                },
                Err(_) => Decision::Revert,
            };
            let _ = tx.send(decision);
        });
    }

    // Desktop notification (in case the change disabled the terminal's
    // monitor and the user can't see the stdin prompt).
    {
        let tx = tx.clone();
        let group_owned = group.to_string();
        let timeout_ms = timeout.as_millis() as u32;
        thread::spawn(move || {
            let result = notify_rust::Notification::new()
                .summary("nixpille monitors")
                .body(&format!(
                    "Applied '{group_owned}'. Keep this layout? Reverts in {}s.",
                    timeout.as_secs()
                ))
                .timeout(notify_rust::Timeout::Milliseconds(timeout_ms))
                .action("keep", "Keep")
                .action("revert", "Revert")
                .show();
            if let Ok(handle) = result {
                handle.wait_for_action(|action| {
                    let decision = match action {
                        "keep" => Decision::Commit,
                        _ => Decision::Revert,
                    };
                    let _ = tx.send(decision);
                });
            }
        });
    }

    print!(
        "Keep '{group}'? [Y/n] ({}s before auto-revert) > ",
        timeout.as_secs()
    );
    let _ = std::io::stdout().flush();

    rx.recv_timeout(timeout).unwrap_or(Decision::Timeout)
}

fn render_monitor_line(output: &str, spec: &MonitorSpec) -> String {
    if let Some(mirror) = &spec.mirror {
        return format!("{output},preferred,auto,1,mirror,{mirror}");
    }
    let mode = spec.mode.as_deref().unwrap_or("preferred");
    let position = spec.position.as_deref().unwrap_or("auto");
    let scale = spec.scale.unwrap_or(1.0);
    let mut line = format!("{output},{mode},{position},{scale}");
    if let Some(t) = spec.transform {
        line.push_str(&format!(",transform,{t}"));
    }
    line
}

fn render_spec(spec: &MonitorSpec) -> String {
    if spec.disabled.unwrap_or(false) {
        return "disabled".into();
    }
    let mut parts = Vec::new();
    if let Some(m) = &spec.mode {
        parts.push(format!("mode {m}"));
    }
    if let Some(s) = spec.scale {
        parts.push(format!("scale {s}"));
    }
    if let Some(p) = &spec.position {
        parts.push(format!("at {p}"));
    }
    if let Some(ws) = &spec.workspaces {
        parts.push(format!("workspaces {ws:?}"));
    }
    if parts.is_empty() {
        "preferred".into()
    } else {
        parts.join(", ")
    }
}

/// Pre-switch capture of every attached monitor. `apply` re-emits a `keyword
/// monitor` line per output that reproduces position/mode/scale/transform —
/// enough to undo a `switch`. Captured fields stay scoped to layout; we
/// don't try to restore DPMS state or workspace bindings (Hyprland's own
/// state survives the switch unless an output got disabled).
struct MonitorSnapshot {
    outputs: Vec<OutputState>,
}

struct OutputState {
    name: String,
    mode: String,
    x: i32,
    y: i32,
    scale: f32,
    transform: u8,
}

impl MonitorSnapshot {
    fn capture(attached: &[Monitor]) -> Self {
        Self {
            outputs: attached
                .iter()
                .map(|m| OutputState {
                    name: m.name.clone(),
                    mode: format!("{}x{}@{}", m.width, m.height, m.refresh_rate),
                    x: m.x,
                    y: m.y,
                    scale: m.scale,
                    transform: m.transform as u8,
                })
                .collect(),
        }
    }

    /// Restore the captured layout. Guarded against producing a zero-display
    /// state: if the snapshot is empty, none of its outputs are still
    /// attached, or the post-revert state has no active displays, falls back
    /// to `apply_all()` (which only enables, never disables).
    fn apply(&self) -> Result<(), String> {
        let attached = hypr::current_monitors()
            .map_err(|e| format!("revert: pre-check query: {e}"))?;
        let attached_names: std::collections::HashSet<&str> =
            attached.iter().map(|m| m.name.as_str()).collect();
        let snapshot_names: std::collections::HashSet<&str> =
            self.outputs.iter().map(|o| o.name.as_str()).collect();
        let snapshot_still_attached = self
            .outputs
            .iter()
            .any(|o| attached_names.contains(o.name.as_str()));

        if self.outputs.is_empty() || !snapshot_still_attached {
            warn!("snapshot empty or all snapshot outputs unplugged; falling back to apply-all");
            return apply_all();
        }

        // Re-enable everything that was active first so we never pass through
        // a zero-monitor state. Sort by x-position so left-to-right placement
        // doesn't transiently overlap during the apply.
        let mut sorted: Vec<&OutputState> = self.outputs.iter().collect();
        sorted.sort_by_key(|o| o.x);
        for o in sorted {
            let mut line = format!(
                "{name},{mode},{x}x{y},{scale}",
                name = o.name,
                mode = o.mode,
                x = o.x,
                y = o.y,
                scale = o.scale,
            );
            if o.transform != 0 {
                line.push_str(&format!(",transform,{}", o.transform));
            }
            hypr::set_monitor(&line).map_err(|e| format!("revert {}: {e}", o.name))?;
        }

        // Verify at least one display came back active before disabling
        // anything. If Hyprland refused our keyword (e.g., monitor unplugged
        // since snapshot), apply_all is the safer landing.
        let mid = hypr::current_monitors()
            .map_err(|e| format!("revert: mid-check query: {e}"))?;
        if !mid.iter().any(|m| m.dpms_status) {
            error!("revert restore left no active displays; falling back to apply-all");
            return apply_all();
        }

        // Disable anything currently active that wasn't in the snapshot —
        // those outputs got enabled by the apply we're undoing and would
        // otherwise be left stacked at the origin overlapping each other.
        for m in &mid {
            if !snapshot_names.contains(m.name.as_str()) {
                hypr::set_monitor(&format!("{},disable", m.name))
                    .map_err(|e| format!("revert disable {}: {e}", m.name))?;
            }
        }

        // Final safety net.
        let final_state = hypr::current_monitors()
            .map_err(|e| format!("revert: final-check query: {e}"))?;
        if !final_state.iter().any(|m| m.dpms_status) {
            error!("revert left no active displays after disabling strays; falling back to apply-all");
            return apply_all();
        }
        notify_waybar();
        Ok(())
    }
}
