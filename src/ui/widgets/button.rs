use crate::auth::state::State;
use crate::ui::theme;
use ori_native::prelude::*;
use ori_native::Color;

pub fn styled_button(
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
            .corner(8.0)
            .background(color)
            .justify_content(Justify::Center)
    })
    .on_press(move |state: &mut State| {
        on_press_fn(state);
    })
}
