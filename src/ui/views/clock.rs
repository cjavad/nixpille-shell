use crate::auth::state::State;
use crate::ui::theme;
use chrono::Local;
use ori_native::prelude::*;
use ori_native::Weight;

pub fn clock_view() -> impl View<State> + use<> {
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
