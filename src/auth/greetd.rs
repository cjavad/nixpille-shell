use greetd_ipc::codec::SyncCodec;
use greetd_ipc::{AuthMessageType, Request, Response};
use std::os::unix::net::UnixStream;

pub enum GreetdResult {
    AuthPrompt { prompt: String, is_secret: bool },
    Info { message: String },
    Error { message: String },
    Success,
    Failure { description: String },
}

pub fn connect(sock_path: &str) -> Result<UnixStream, String> {
    UnixStream::connect(sock_path).map_err(|e| format!("Failed to connect to greetd: {e}"))
}

fn send_request(stream: &mut UnixStream, request: Request) -> Result<GreetdResult, String> {
    request
        .write_to(stream)
        .map_err(|e| format!("Failed to send request: {e}"))?;
    let response =
        Response::read_from(stream).map_err(|e| format!("Failed to read response: {e}"))?;
    match response {
        Response::Success => Ok(GreetdResult::Success),
        Response::Error {
            error_type: _,
            description,
        } => Ok(GreetdResult::Failure { description }),
        Response::AuthMessage {
            auth_message_type,
            auth_message,
        } => match auth_message_type {
            AuthMessageType::Secret => Ok(GreetdResult::AuthPrompt {
                prompt: auth_message,
                is_secret: true,
            }),
            AuthMessageType::Visible => Ok(GreetdResult::AuthPrompt {
                prompt: auth_message,
                is_secret: false,
            }),
            AuthMessageType::Info => Ok(GreetdResult::Info {
                message: auth_message,
            }),
            AuthMessageType::Error => Ok(GreetdResult::Error {
                message: auth_message,
            }),
        },
    }
}

pub fn create_session(stream: &mut UnixStream, username: String) -> Result<GreetdResult, String> {
    send_request(stream, Request::CreateSession { username })
}

pub fn post_auth_response(
    stream: &mut UnixStream,
    response: Option<String>,
) -> Result<GreetdResult, String> {
    send_request(
        stream,
        Request::PostAuthMessageResponse { response },
    )
}

pub fn start_session(stream: &mut UnixStream, cmd: Vec<String>) -> Result<GreetdResult, String> {
    send_request(stream, Request::StartSession { cmd, env: vec![] })
}

#[allow(dead_code)]
pub fn cancel_session(stream: &mut UnixStream) -> Result<(), String> {
    Request::CancelSession
        .write_to(stream)
        .map_err(|e| format!("Failed to send cancel: {e}"))?;
    let _ = Response::read_from(stream);
    Ok(())
}
