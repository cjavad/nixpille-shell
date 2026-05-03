use crate::auth::state::State;
use crate::ui::theme;
use ori_native::prelude::*;

pub fn styled_text_input(
    placeholder: String,
    _is_secret: bool,
    on_submit: fn(&mut State, String),
) -> impl View<State> + use<> {
    with(
        |_| String::new(),
        move |input, _| {
            row(textinput()
                .text(input)
                .placeholder(placeholder.as_str())
                .newline(Newline::None)
                .color(theme::TEXT)
                .size(16.0)
                .placeholder_color(theme::TEXT_DIM)
                .on_change(|(input, _), t| *input = t)
                .on_submit(move |(_, state), text| {
                    on_submit(state, text);
                })
                .flex(1.0))
            .padding(14.0)
            .corner(8.0)
            .background(theme::INPUT_BG)
            .align_items(Align::Stretch)
        },
    )
}
