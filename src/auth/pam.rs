use std::ffi::{CStr, CString};

use pam_client::{Context, ConversationHandler, ErrorCode, Flag};

struct Conversation {
    username: String,
    password: String,
    messages: Vec<String>,
}

impl ConversationHandler for Conversation {
    fn prompt_echo_off(&mut self, _msg: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.password.as_bytes()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn prompt_echo_on(&mut self, _msg: &CStr) -> Result<CString, ErrorCode> {
        CString::new(self.username.as_bytes()).map_err(|_| ErrorCode::CONV_ERR)
    }

    fn text_info(&mut self, msg: &CStr) {
        if let Ok(s) = msg.to_str() {
            self.messages.push(s.to_string());
        }
    }

    fn error_msg(&mut self, msg: &CStr) {
        if let Ok(s) = msg.to_str() {
            self.messages.push(s.to_string());
        }
    }
}

pub fn authenticate(username: &str, password: &str) -> Result<(), String> {
    let conversation = Conversation {
        username: username.to_string(),
        password: password.to_string(),
        messages: Vec::new(),
    };

    let mut context = Context::new("finger-this", Some(username), conversation)
        .map_err(|e| format!("PAM init failed: {e}"))?;

    context
        .authenticate(Flag::NONE)
        .map_err(|e| format!("Authentication failed: {e}"))?;

    context
        .acct_mgmt(Flag::NONE)
        .map_err(|e| format!("Account check failed: {e}"))?;

    Ok(())
}
