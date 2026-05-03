use crate::auth;
use crate::auth::state::{AuthPhase, State};
use crate::ui::theme;
use crate::ui::views::clock::clock_view;
use crate::ui::widgets::button::styled_button;
use crate::ui::widgets::text_input::styled_text_input;
use ori_native::prelude::*;
use std::sync::atomic::Ordering;
use std::time::Duration;

pub fn content(state: &State) -> impl View<State> + use<> {
    let is_username = matches!(state.phase, AuthPhase::AwaitingUsername);
    let is_scanning = matches!(state.phase, AuthPhase::Scanning);
    let is_success = matches!(state.phase, AuthPhase::Success);

    let auth_prompt = if let AuthPhase::AwaitingAuthResponse { prompt, is_secret } = &state.phase {
        Some((prompt.clone(), *is_secret))
    } else {
        None
    };

    let failed_reason = if let AuthPhase::Failed { reason } = &state.phase {
        Some(reason.clone())
    } else {
        None
    };

    let status_msg = state.status_message.clone();

    column((
        clock_view(),
        column((
            is_username.then(|| {
                styled_text_input("Username".into(), false, auth::handle_username_submit)
            }),
            auth_prompt.map(|(prompt, is_secret)| {
                styled_text_input(prompt, is_secret, auth::handle_auth_submit)
            }),
            is_scanning.then(|| scanning_view(status_msg.clone())),
            is_success.then(success_view),
            failed_reason.map(failed_view),
            (!is_scanning).then(|| {
                status_msg.map(|m| text(m).color(theme::TEXT_DIM).size(12.0))
            }),
        ))
        .width(350.0)
        .gap(12.0)
        .align_items(Align::Stretch),
    ))
    .flex(1.0)
    .gap(48.0)
    .justify_content(Justify::Center)
    .align_items(Align::Center)
    .background(theme::BG)
}

/// Fingerprint scanning animation. Idles with a slow pulse while waiting for
/// the sensor, and speeds up once fprintd reports finger activity.
fn scanning_view(message: Option<String>) -> impl View<State> + use<> {
    animate(Pulse { message })
}

struct Pulse {
    message: Option<String>,
}

struct PulseState {
    t: f32,
    message: String,
}

impl Animation<State> for Pulse {
    type State = PulseState;
    type View = BoxedView<State>;

    fn build(self, _: &mut State) -> (Self::State, bool) {
        let message = self
            .message
            .unwrap_or_else(|| "Place finger on sensor".into());
        (PulseState { t: 0.0, message }, true)
    }

    fn rebuild(self, state: &mut Self::State, _: &mut State) -> bool {
        if let Some(message) = self.message {
            state.message = message;
        }
        true
    }

    fn animate(state: &mut Self::State, data: &mut State, delta: Duration) -> bool {
        let speed = if data.finger_detected.load(Ordering::Acquire) {
            3.0
        } else {
            1.0
        };
        state.t = (state.t + delta.as_secs_f32() * speed) % std::f32::consts::TAU;
        true
    }

    fn view(state: &mut Self::State, data: &State) -> Self::View {
        let detected = data.finger_detected.load(Ordering::Acquire);
        let pulse = (state.t.sin() + 1.0) / 2.0;
        let done = data.scan_result.lock().unwrap().is_some();

        let (color, bg) = if detected {
            (
                Lerp::lerp(&theme::TEXT_DIM, &theme::TEXT, pulse),
                Lerp::lerp(&theme::INPUT_BG, &Color::hex("#2a2a2a"), pulse),
            )
        } else {
            (
                Lerp::lerp(&theme::TEXT_DIM, &theme::TEXT, pulse * 0.5),
                Lerp::lerp(&theme::INPUT_BG, &Color::hex("#1e1e1e"), pulse),
            )
        };

        let label: String = if done {
            "Tap to continue".into()
        } else if detected {
            "Scanning...".into()
        } else {
            state.message.clone()
        };
        let label_color = if done {
            theme::SUCCESS
        } else if detected {
            color
        } else {
            theme::TEXT_DIM
        };

        Box::new(
            pressable(move |_, _| {
                column((
                    text("\u{25CF}").color(color).size(48.0),
                    text(label.clone()).color(label_color).size(14.0),
                ))
                .padding(14.0)
                .corner(8.0)
                .gap(12.0)
                .background(bg)
                .align_items(Align::Center)
            })
            .on_press(|state: &mut State| {
                auth::apply_scan_complete(state);
            }),
        )
    }
}

fn success_view() -> impl View<State> + use<> {
    text("Authenticated").color(theme::SUCCESS).size(16.0)
}

fn failed_view(reason: String) -> impl View<State> + use<> {
    column((
        text(reason).color(theme::ERROR).size(14.0),
        styled_button("Try Again", theme::ACCENT, |state: &mut State| {
            auth::handle_retry(state);
        }),
    ))
    .gap(12.0)
    .align_items(Align::Stretch)
}
