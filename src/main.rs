use clap::Parser;
use tracing_subscriber::EnvFilter;

mod auth;
mod cli;
mod config;
mod dbus;
mod hypr;
mod ui;

#[derive(Parser)]
#[command(name = "nixpille", version, about = "Unified shell for the nixpille NixOS system")]
struct TopLevel {
    /// Trace-level logs. Equivalent to --log "debug,nixpille=trace".
    #[clap(long, short = 'v', global = true, conflicts_with_all = ["quiet", "log"])]
    verbose: bool,

    /// Errors only. Equivalent to --log error.
    #[clap(long, short = 'q', global = true, conflicts_with_all = ["verbose", "log"])]
    quiet: bool,

    /// Explicit `tracing` filter (RUST_LOG syntax). Default: `info,nixpille=info`.
    #[clap(long, env = "RUST_LOG", global = true)]
    log: Option<String>,

    #[clap(subcommand)]
    cmd: cli::Command,
}

fn main() {
    // argv[0] dispatch: if we're invoked via a symlink whose basename matches
    // a subcommand name, synthesise the equivalent `nixpille <sub> …`
    // invocation before clap parses. Lets the Nix module expose each
    // subcommand as a standalone tool in $PATH without building N binaries.
    let argv: Vec<String> = std::env::args().collect();
    let argv0 = std::path::Path::new(&argv[0])
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let cli = if argv0 != "nixpille" && cli::ARGV0_ALIASES.contains(&argv0) {
        let mut rewritten = vec!["nixpille".to_string(), argv0.to_string()];
        rewritten.extend(argv.into_iter().skip(1));
        TopLevel::parse_from(rewritten)
    } else {
        TopLevel::parse()
    };

    init_logging(&cli);

    if let Err(e) = cli::run(cli.cmd) {
        // Final user-facing error: always shown, even if logging is silent.
        eprintln!("nixpille: {e}");
        std::process::exit(1);
    }
}

fn init_logging(cli: &TopLevel) {
    // Priority: --log (also reads RUST_LOG via #[clap(env)]) → --verbose → --quiet → default.
    let filter = if let Some(spec) = cli.log.as_deref() {
        EnvFilter::try_new(spec).unwrap_or_else(|_| EnvFilter::new("info,nixpille=info"))
    } else if cli.verbose {
        EnvFilter::new("debug,nixpille=trace")
    } else if cli.quiet {
        EnvFilter::new("error")
    } else {
        EnvFilter::new("info,nixpille=info")
    };

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .with_writer(std::io::stderr)
        .compact()
        .init();
}
