pub mod theme;
pub mod views;
pub mod widgets;

use crate::auth::state::{AuthKind, State};
use gdk4::prelude::*;
use ori_native::prelude::*;
use ori_native::AnyView;

pub fn ui(state: &State) -> Box<dyn AnyView<Context, State, ()>> {
    let content = views::auth::content(state);

    match state {
        State { window: true, .. } => Box::new(window(content)),
        State {
            kind: AuthKind::Greeter { .. },
            ..
        } => Box::new(
            layer_shell(content)
                .layer(Layer::Top)
                .exclusive_zone(ExclusiveZone::Fixed(-1))
                .anchor_bottom(true)
                .anchor_left(true)
                .anchor_right(true)
                .anchor_top(true)
                .keyboard(KeyboardInput::Exclusive),
        ),
        State {
            kind: AuthKind::Locker,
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

            Box::new(session_lock(content, instance, monitor))
        }
    }
}
