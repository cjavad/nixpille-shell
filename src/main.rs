use clap::Parser;
use ori_native::prelude::*;
use std::cell::OnceCell;
use std::os::unix::net::UnixStream;

mod greetd;
mod pam;
mod theme;
mod ui;

#[derive(Parser, Clone)]
pub enum Mode {
    Greeter {
        /// Session command to start after authentication
        #[clap(long, default_value = "sway")]
        cmd: String,
    },
    Locker,
}

#[derive(Parser)]
struct Args {
    #[clap(subcommand)]
    mode: Mode,

    /// Run in a regular window instead of layer shell
    #[clap(long, short = 'w', global = true)]
    window: bool,

    /// Path to greetd socket
    #[clap(long, short = 's', env = "GREETD_SOCK", global = true)]
    sock: Option<String>,
}

pub enum AuthPhase {
    AwaitingUsername,
    AwaitingAuthResponse { prompt: String, is_secret: bool },
    InfoMessage { message: String, is_error: bool },
    Success,
    Failed { reason: String },
}

pub struct State {
    pub mode: Mode,
    pub window: bool,
    pub sock_path: String,
    pub stream: Option<UnixStream>,
    pub phase: AuthPhase,
    pub username: String,
    pub status_message: Option<String>,
    pub lock_instance: OnceCell<gtk4_session_lock::Instance>,
}

pub fn handle_username_submit(state: &mut State, username: String) {
    if username.trim().is_empty() {
        return;
    }

    state.username = username.clone();

    match greetd::connect(&state.sock_path) {
        Ok(mut stream) => match greetd::create_session(&mut stream, username) {
            Ok(result) => {
                state.stream = Some(stream);
                apply_greetd_result(state, result);
            }
            Err(e) => {
                state.phase = AuthPhase::Failed { reason: e };
            }
        },
        Err(e) => {
            state.phase = AuthPhase::Failed { reason: e };
        }
    }
}

pub fn handle_auth_submit(state: &mut State, response: String) {
    match &state.mode {
        Mode::Locker => match pam::authenticate(&state.username, &response) {
            Ok(()) => {
                state.phase = AuthPhase::Success;
                if state.window {
                    std::process::exit(0);
                } else if let Some(instance) = state.lock_instance.get() {
                    instance.unlock();
                }
            }
            Err(e) => {
                state.phase = AuthPhase::Failed { reason: e };
            }
        },
        Mode::Greeter { .. } => {
            if let Some(ref mut stream) = state.stream {
                match greetd::post_auth_response(stream, Some(response)) {
                    Ok(result) => apply_greetd_result(state, result),
                    Err(e) => {
                        state.phase = AuthPhase::Failed { reason: e };
                    }
                }
            }
        }
    }
}

pub fn handle_info_acknowledge(state: &mut State) {
    if let Some(ref mut stream) = state.stream {
        match greetd::post_auth_response(stream, None) {
            Ok(result) => apply_greetd_result(state, result),
            Err(e) => {
                state.phase = AuthPhase::Failed { reason: e };
            }
        }
    }
}

fn apply_greetd_result(state: &mut State, result: greetd::GreetdResult) {
    match result {
        greetd::GreetdResult::AuthPrompt { prompt, is_secret } => {
            state.phase = AuthPhase::AwaitingAuthResponse { prompt, is_secret };
        }
        greetd::GreetdResult::Info { message } => {
            state.phase = AuthPhase::InfoMessage {
                message,
                is_error: false,
            };
        }
        greetd::GreetdResult::Error { message } => {
            state.phase = AuthPhase::InfoMessage {
                message,
                is_error: true,
            };
        }
        greetd::GreetdResult::Success => {
            if let Mode::Greeter { cmd } = &state.mode {
                let cmd_parts: Vec<String> =
                    cmd.split_whitespace().map(String::from).collect();
                if let Some(ref mut stream) = state.stream {
                    match greetd::start_session(stream, cmd_parts) {
                        Ok(greetd::GreetdResult::Success) => {
                            state.phase = AuthPhase::Success;
                            std::process::exit(0);
                        }
                        Ok(greetd::GreetdResult::Failure { description }) => {
                            state.phase = AuthPhase::Failed {
                                reason: description,
                            };
                        }
                        Ok(_) => {
                            state.phase = AuthPhase::Failed {
                                reason: "Unexpected response from greetd".into(),
                            };
                        }
                        Err(e) => {
                            state.phase = AuthPhase::Failed { reason: e };
                        }
                    }
                }
            }
        }
        greetd::GreetdResult::Failure { description } => {
            state.stream = None;
            state.phase = AuthPhase::Failed {
                reason: description,
            };
        }
    }
}

pub fn handle_retry(state: &mut State) {
    match &state.mode {
        Mode::Greeter { .. } => {
            state.stream = None;
            state.phase = AuthPhase::AwaitingUsername;
        }
        Mode::Locker => {
            state.phase = AuthPhase::AwaitingAuthResponse {
                prompt: "Password".into(),
                is_secret: true,
            };
        }
    }
}

fn main() {
    tracing_subscriber::fmt::init();

    let args = Args::parse();
    let sock_path = args.sock.unwrap_or_default();

    let mut state = State {
        mode: args.mode,
        window: args.window,
        sock_path,
        stream: None,
        phase: AuthPhase::AwaitingUsername,
        username: String::new(),
        status_message: None,
        lock_instance: OnceCell::new(),
    };

    if matches!(state.mode, Mode::Locker) {
        state.username = std::env::var("USER").unwrap_or_default();
        state.phase = AuthPhase::AwaitingAuthResponse {
            prompt: "Password".into(),
            is_secret: true,
        };
    }

    App::new().run(&mut state, ui::ui);
}
