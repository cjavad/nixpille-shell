pub mod greeter;
pub mod locker;
pub mod monitors;
pub mod shelld;

use clap::Subcommand;

#[derive(Subcommand)]
pub enum Command {
    /// greetd greeter front-end (layer-shell).
    Greeter(greeter::Args),
    /// Session locker (gtk4-session-lock).
    Locker(locker::Args),
    /// Long-lived daemon: Hyprland events, UPower, D-Bus service.
    Shelld(shelld::Args),
    /// Hyprland monitor-group switcher.
    Monitors(monitors::Args),
}

pub fn run(command: Command) -> Result<(), String> {
    match command {
        Command::Greeter(args) => greeter::run(args),
        Command::Locker(args) => locker::run(args),
        Command::Shelld(args) => shelld::run(args),
        Command::Monitors(args) => monitors::run(args),
    }
}

/// Subcommand names exposed as standalone executables via argv[0] dispatch.
/// Nix module drops a symlink per entry so the user can type `monitors` and
/// get `nixpille monitors` transparently.
pub const ARGV0_ALIASES: &[&str] = &[
    "greeter",
    "locker",
    "monitors",
    "shelld",
];
