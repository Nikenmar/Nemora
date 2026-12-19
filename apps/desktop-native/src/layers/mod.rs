//! What sits over the page (`ui/topLayer.ts`, `PromptMenu`, `ContextMenu`, `Tooltip`).

use gpui_kit::{App, BoxShadow, FocusHandle, Rgba, Window, px};

use crate::css::css;
use crate::theme::{Appearance, Tokens};

pub mod menu;
pub mod notices;
pub mod prompt;
pub mod showcase;
pub mod tooltip;
pub mod update;

pub use menu::{Menu, MenuHead, MenuItem, Menus};
pub use notices::NoticeBoard;
pub use prompt::{Prompt, Prompts};
pub use tooltip::{Tip, Tips};
pub use update::UpdateCard;

/// To the next control inside what has this focus, or the one before: round and round in it.
pub fn walk_within(inside: &FocusHandle, is_back: bool, window: &mut Window, cx: &mut App) {
    let mut first_outside = None;
    loop {
        if is_back {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
        if inside.contains_focused(window, cx) && !inside.is_focused(window) {
            return;
        }
        // Round the whole window and nothing inside takes the focus.
        let now = window.focused(cx);
        if now.is_none() || now == first_outside {
            return window.focus(inside, cx);
        }
        first_outside = first_outside.or(now);
    }
}

/// A shadow a tenth as strong as the shade: how far it falls, how blurred and how spread it is.
pub fn lifted((down, blur, spread): (f32, f32, f32), t: &Tokens) -> BoxShadow {
    let ink = Rgba { a: 0.1, ..t.shade };
    BoxShadow::new(px(0.0), css(down), ink.into()).blur_radius(css(blur) / 2.0).spread_radius(css(spread))
}

/// `shadow-lg`.
pub fn shadow_lg(t: &Tokens) -> Vec<BoxShadow> {
    vec![lifted((10.0, 15.0, -3.0), t), lifted((4.0, 6.0, -4.0), t)]
}

/// `--shadow-float`: 0 18px 50px, black at 55% dark and 18% light; CSS blurs by half the radius as a
/// sigma, GPUI takes the sigma.
pub fn shadow_float(t: &Tokens) -> BoxShadow {
    let alpha = match t.appearance {
        Appearance::Dark => 0.55,
        Appearance::Light => 0.18,
    };
    BoxShadow::new(px(0.0), css(18.0), Rgba { a: alpha, ..t.shade }.into()).blur_radius(css(50.0) / 2.0)
}
