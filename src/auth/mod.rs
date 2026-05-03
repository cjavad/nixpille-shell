pub mod greetd;
pub mod pam;
pub mod state;

use crate::dbus::fprintd;
use state::{AuthKind, AuthPhase, ScanComplete, State};
use std::os::unix::net::UnixStream;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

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
    match &state.kind {
        AuthKind::Locker => match pam::authenticate(&state.username, &response) {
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
        AuthKind::Greeter { .. } => {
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

/// Called from the UI when the scan completes and the user interacts.
/// Takes the result from the background thread and applies it to state.
pub fn apply_scan_complete(state: &mut State) {
    let complete = state.scan_result.lock().unwrap().take();
    if let Some(complete) = complete {
        state.stream = Some(complete.stream);
        match complete.result {
            Ok(result) => apply_greetd_result(state, result),
            Err(e) => {
                state.phase = AuthPhase::Failed { reason: e };
            }
        }
    }
}

pub fn handle_retry(state: &mut State) {
    state.status_message = None;
    state.finger_detected.store(false, Ordering::Release);
    match &state.kind {
        AuthKind::Greeter { .. } => {
            state.stream = None;
            state.phase = AuthPhase::AwaitingUsername;
        }
        AuthKind::Locker => {
            state.phase = AuthPhase::AwaitingAuthResponse {
                prompt: "Password".into(),
                is_secret: true,
            };
        }
    }
}

fn apply_greetd_result(state: &mut State, result: greetd::GreetdResult) {
    match result {
        greetd::GreetdResult::AuthPrompt { prompt, is_secret } => {
            state.phase = AuthPhase::AwaitingAuthResponse { prompt, is_secret };
        }
        greetd::GreetdResult::Info { message } | greetd::GreetdResult::Error { message } => {
            state.status_message = Some(message);
            state.finger_detected.store(false, Ordering::Release);

            if let Some(stream) = state.stream.take() {
                let scan_result = state.scan_result.clone();
                let cmd = if let AuthKind::Greeter { cmd } = &state.kind {
                    Some(cmd.clone())
                } else {
                    None
                };
                std::thread::spawn(move || {
                    run_scan(stream, scan_result, cmd);
                });

                let finger_detected = state.finger_detected.clone();
                std::thread::spawn(move || {
                    fprintd::wait_for_verify_signal(finger_detected);
                });

                state.phase = AuthPhase::Scanning;
            }
        }
        greetd::GreetdResult::Success => {
            if let AuthKind::Greeter { cmd } = &state.kind {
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

fn run_scan(
    mut stream: UnixStream,
    scan_result: Arc<Mutex<Option<ScanComplete>>>,
    cmd: Option<String>,
) {
    let result = greetd::post_auth_response(&mut stream, None);

    if let Ok(greetd::GreetdResult::Success) = &result {
        if let Some(cmd) = cmd {
            let cmd_parts: Vec<String> = cmd.split_whitespace().map(String::from).collect();
            match greetd::start_session(&mut stream, cmd_parts) {
                Ok(greetd::GreetdResult::Success) => {
                    std::process::exit(0);
                }
                Ok(greetd::GreetdResult::Failure { description }) => {
                    *scan_result.lock().unwrap() = Some(ScanComplete {
                        result: Err(description),
                        stream,
                    });
                    return;
                }
                other => {
                    *scan_result.lock().unwrap() = Some(ScanComplete {
                        result: Err(other
                            .map(|_| "Unexpected response from greetd".to_string())
                            .unwrap_or_else(|e| e)),
                        stream,
                    });
                    return;
                }
            }
        }
    }

    *scan_result.lock().unwrap() = Some(ScanComplete { result, stream });
}
