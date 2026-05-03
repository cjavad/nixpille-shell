use clap::Args as ClapArgs;
use ori_native::prelude::*;
use std::cell::OnceCell;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use crate::auth::state::{AuthKind, AuthPhase, State};

#[derive(ClapArgs)]
pub struct Args {
    /// Run in a regular window instead of layer shell (dev mode).
    #[clap(long, short = 'w')]
    pub window: bool,
}

pub fn run(args: Args) -> Result<(), String> {
    let mut state = State {
        kind: AuthKind::Locker,
        window: args.window,
        sock_path: String::new(),
        stream: None,
        phase: AuthPhase::AwaitingAuthResponse {
            prompt: "Password".into(),
            is_secret: true,
        },
        username: std::env::var("USER").unwrap_or_default(),
        status_message: None,
        lock_instance: OnceCell::new(),
        scan_result: Arc::new(Mutex::new(None)),
        finger_detected: Arc::new(AtomicBool::new(false)),
    };

    App::new()
        .run(&mut state, crate::ui::ui)
        .map_err(|e| format!("{e:?}"))
}
