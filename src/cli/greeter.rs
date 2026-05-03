use clap::Args as ClapArgs;
use ori_native::prelude::*;
use std::cell::OnceCell;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::auth::state::{AuthKind, AuthPhase, State};

#[derive(ClapArgs)]
pub struct Args {
    /// Session command to start after authentication.
    #[clap(long, default_value = "sway")]
    pub cmd: String,

    /// Run in a regular window instead of layer shell (dev mode).
    #[clap(long, short = 'w')]
    pub window: bool,

    /// Path to greetd socket.
    #[clap(long, short = 's', env = "GREETD_SOCK")]
    pub sock: Option<String>,
}

pub fn run(args: Args) -> Result<(), String> {
    let mut state = State {
        kind: AuthKind::Greeter { cmd: args.cmd },
        window: args.window,
        sock_path: args.sock.unwrap_or_default(),
        stream: None,
        phase: AuthPhase::AwaitingUsername,
        username: String::new(),
        status_message: None,
        lock_instance: OnceCell::new(),
        scan_result: Arc::new(Mutex::new(None)),
        finger_detected: Arc::new(AtomicBool::new(false)),
    };

    App::new()
        .run(&mut state, crate::ui::ui)
        .map_err(|e| format!("{e:?}"))
}
