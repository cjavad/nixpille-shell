use crate::theme;
use crate::{
    AuthPhase, Mode, State, handle_auth_submit, handle_info_acknowledge, handle_retry,
    handle_username_submit,
};
use chrono::Local;
use gdk4::prelude::*;
use ori_native::prelude::*;
use ori_native::{AnyView, Weight};

type AnyEffect<T> = Box<dyn AnyView<Context, T, ()>>;

pub fn ui(state: &State) -> AnyEffect<State> {
    let content = content(state);

    match state {
        State { window: true, .. } => Box::new(window(content)),
        State {
            mode: Mode::Greeter { .. },
            ..
        } => Box::new(window_layer_shell(
            content,
            LayerShell {
                layer: Layer::Top,
                keyboard_mode: KeyboardMode::Exclusive,
                exclusive_zone: ExclusiveZone::Fixed(-1),
                anchor_top: true,
                anchor_right: true,
                anchor_bottom: true,
                anchor_left: true,
                ..Default::default()
            },
        )),
        State {
            mode: Mode::Locker { .. },
            ..
        } => {
            let instance = state
                .lock_instance
                .get_or_init(|| {
                    let instance = gtk4_session_lock::Instance::new();
                    instance.lock();
                    instance
                })
                .clone();

            let display = gdk4::Display::default().unwrap();
            let monitor: gdk4::Monitor =
                display.monitors().item(0).unwrap().downcast().unwrap();

            Box::new(window_session_lock(
                content,
                SessionLock { instance, monitor },
            ))
        }
    }
}

fn content(state: &State) -> impl View<State> + use<> {
    let is_username = matches!(state.phase, AuthPhase::AwaitingUsername);
    let is_success = matches!(state.phase, AuthPhase::Success);

    let auth_prompt = if let AuthPhase::AwaitingAuthResponse { prompt, is_secret } = &state.phase {
        Some((prompt.clone(), *is_secret))
    } else {
        None
    };

    let info_data = if let AuthPhase::InfoMessage { message, is_error } = &state.phase {
        Some((message.clone(), *is_error))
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
            is_username.then(username_input),
            auth_prompt.map(|(prompt, is_secret)| auth_input(prompt, is_secret)),
            info_data.map(|(msg, is_error)| info_view(msg, is_error)),
            is_success.then(success_view),
            failed_reason.map(failed_view),
            status_msg.map(|m| text(m).color(theme::TEXT_DIM).size(12.0)),
        ))
        .width(350.0)
        .gap(12.0)
        .align_items(Align::Stretch),
    ))
    .flex(1.0)
    .gap(48.0)
    .justify_contents(Justify::Center)
    .align_items(Align::Center)
    .background_color(theme::BG)
}

fn clock_view() -> impl View<State> + use<> {
    let now = Local::now();
    let time_str = now.format("%H:%M").to_string();
    let date_str = now.format("%A, %B %-d").to_string();

    column((
        text(time_str)
            .size(96.0)
            .weight(Weight::LIGHT)
            .color(theme::TEXT),
        text(date_str).size(16.0).color(theme::TEXT_DIM),
    ))
    .gap(8.0)
    .align_items(Align::Center)
}

fn username_input() -> impl View<State> + use<> {
    with(
        |_| String::new(),
        |name, _| {
            row(textinput()
                .text(name)
                .placeholder("Username")
                .newline(Newline::None)
                .color(theme::TEXT)
                .size(16.0)
                .placeholder_color(theme::TEXT_DIM)
                .on_change(|(name, _), t| *name = t)
                .on_submit(|(_, state), text| {
                    handle_username_submit(state, text);
                })
                .flex(1.0))
            .padding(14.0)
            .corners(8.0)
            .background_color(theme::INPUT_BG)
            .align_items(Align::Stretch)
        },
    )
}

fn auth_input(prompt: String, _is_secret: bool) -> impl View<State> + use<> {
    with(
        |_| String::new(),
        move |input, _| {
            row(textinput()
                .text(input)
                .placeholder(prompt.as_str())
                .newline(Newline::None)
                .color(theme::TEXT)
                .size(16.0)
                .placeholder_color(theme::TEXT_DIM)
                .on_change(|(input, _), t| *input = t)
                .on_submit(|(_, state), text| {
                    handle_auth_submit(state, text);
                })
                .flex(1.0))
            .padding(14.0)
            .corners(8.0)
            .background_color(theme::INPUT_BG)
            .align_items(Align::Stretch)
        },
    )
}

fn info_view(message: String, is_error: bool) -> impl View<State> + use<> {
    let color = if is_error { theme::ERROR } else { theme::TEXT };

    column((
        text(message).color(color).size(14.0),
        styled_button("OK", theme::INPUT_BG, |state: &mut State| {
            handle_info_acknowledge(state);
        }),
    ))
    .gap(12.0)
    .align_items(Align::Stretch)
}

fn success_view() -> impl View<State> + use<> {
    text("Authenticated").color(theme::SUCCESS).size(16.0)
}

fn failed_view(reason: String) -> impl View<State> + use<> {
    column((
        text(reason).color(theme::ERROR).size(14.0),
        styled_button("Try Again", theme::ACCENT, |state: &mut State| {
            handle_retry(state);
        }),
    ))
    .gap(12.0)
    .align_items(Align::Stretch)
}

fn styled_button(
    label: &'static str,
    bg: Color,
    mut on_press_fn: impl FnMut(&mut State) + 'static,
) -> impl View<State> {
    pressable(move |_, press_state| {
        let color = if press_state.hovered {
            bg.lighten(0.05)
        } else {
            bg
        };
        row(text(label).color(theme::TEXT).size(14.0))
            .padding(12.0)
            .corners(8.0)
            .background_color(color)
            .justify_contents(Justify::Center)
    })
    .on_press(move |state: &mut State| {
        on_press_fn(state);
    })
}
