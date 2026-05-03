use std::cell::OnceCell;
use std::os::unix::net::UnixStream;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

/// Which authenticator flow the UI is driving — set by the top-level
/// subcommand (`nixpille greeter` vs `nixpille locker`) and threaded into
/// [`State`] so the view code can branch on it.
pub enum AuthKind {
    Greeter { cmd: String },
    Locker,
}

pub enum AuthPhase {
    AwaitingUsername,
    AwaitingAuthResponse { prompt: String, is_secret: bool },
    Scanning,
    Success,
    Failed { reason: String },
}

pub struct ScanComplete {
    pub result: Result<super::greetd::GreetdResult, String>,
    pub stream: UnixStream,
}

pub struct State {
    pub kind: AuthKind,
    pub window: bool,
    pub sock_path: String,
    pub stream: Option<UnixStream>,
    pub phase: AuthPhase,
    pub username: String,
    pub status_message: Option<String>,
    pub lock_instance: OnceCell<gtk4_session_lock::Instance>,
    pub scan_result: Arc<Mutex<Option<ScanComplete>>>,
    /// Set by fprintd D-Bus listener when fingerprint sensor engages.
    pub finger_detected: Arc<AtomicBool>,
}
