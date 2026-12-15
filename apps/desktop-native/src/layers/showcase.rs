//! `ui/Showcase.tsx`: every primitive with its states in one dialog, the stand's surface
//! `00-primitives` (`prompt showcase`); not reachable from the app's own interface.

use gpui_kit::*;

use super::Menu;
use crate::css::{css, tw};
use crate::primitives::{
    Button, Checkbox, Dropdown, EmptyState, Field, Pulse, Segmented, TitleContainer, Toggle, Variant, icon,
    skeleton_rows, text,
};
use crate::theme::Tokens;

/// The showcase's content, for a [`Prompt`](super::Prompt).
#[derive(IntoElement)]
pub struct Showcase {
    pulse: Pulse,
}

impl Showcase {
    pub fn new() -> Self {
        Self { pulse: Pulse::REST }
    }

    /// The skeletons' opacity, for a frame taken mid-pulse.
    pub fn pulse(mut self, pulse: Pulse) -> Self {
        self.pulse = pulse;
        self
    }
}

impl Default for Showcase {
    fn default() -> Self {
        Self::new()
    }
}

fn section() -> Div {
    div().flex().flex_wrap().items_center()
}

/// Two equal columns (`grid grid-cols-2 gap-4`).
fn two_columns(left: impl IntoElement, right: impl IntoElement) -> Div {
    div()
        .flex()
        .gap(tw(4.0))
        .child(div().flex_1().min_w_0().flex().child(left))
        .child(div().flex_1().min_w_0().flex().child(right))
}

impl RenderOnce for Showcase {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let header = TitleContainer::new("Summer 2026")
            .meta("42 ranked, 36 in pool")
            .button(Button::new("title-play").label("Play").icon("play_arrow").variant(Variant::Primary))
            .button(Button::new("title-shuffle").label("Shuffle").icon("shuffle"))
            .icon_button(Button::new("title-add").icon("add"))
            .icon_button(Button::new("title-tune").icon("tune"))
            .icon_button(Button::new("title-share").icon("ios_share"))
            .overflow(|_| Menu::new())
            .dropdown(Dropdown::new("title-sort", "swap_vert", "Newest"));
        let buttons = section()
            .gap(tw(2.0))
            .child(Button::new("play").label("Play").icon("play_arrow").variant(Variant::Primary))
            .child(Button::new("shuffle").label("Shuffle").icon("shuffle"))
            .child(Button::new("export").label("Export image").variant(Variant::Outline))
            .child(Button::new("cancel").label("Cancel").variant(Variant::Ghost))
            .child(Button::new("delete").label("Delete").icon("delete").variant(Variant::Danger))
            .child(Button::new("saving").label("Saving").icon("save").disabled(true).pending(true))
            .child(Button::new("like").icon("favorite").active(true))
            .child(Button::new("repeat").icon("repeat"))
            .child(Button::new("disabled").label("Disabled").disabled(true));
        let choices = section()
            .gap(tw(4.0))
            .child(Segmented::new("labels", ["Track", "Artist + track"], 0))
            .child(Toggle::new("cover-light", true))
            .child(Checkbox::new("show-missing", true).label("Show missing songs"))
            .child(Dropdown::new("filter", "filter_list", "All songs"));
        let colors = div()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .child(text("Text", 13.5, 18.0, 400.0, t.ink))
            .child(text("Secondary", 13.5, 18.0, 400.0, t.ink_dim))
            .child(text("Disabled", 13.5, 18.0, 400.0, t.ink_faint))
            .child(text("Playing now", 13.5, 18.0, 400.0, t.echo))
            .child(text("Error", 13.5, 18.0, 400.0, t.danger))
            .child(icon("graphic_eq", 13.5, true, t.echo));
        let empty = div().w_full().rounded(css(12.0)).bg(t.surface_1).child(
            EmptyState::new("library_music", "No songs yet")
                .description("Add a music folder and Nemora scans it.")
                .action(
                    Button::new("add-folder").label("Add folder").icon("create_new_folder").variant(Variant::Primary),
                ),
        );
        let skeletons =
            div().w_full().rounded(css(12.0)).bg(t.surface_1).p(tw(2.0)).child(skeleton_rows(&t, 5, self.pulse));
        div()
            .w(css(1024.0))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(tw(6.0))
            .text_color(t.ink)
            // TitleContainer's `mt-1 mb-5`.
            .child(div().mt(tw(1.0)).mb(tw(5.0)).child(header))
            .child(buttons)
            .child(choices)
            .child(two_columns(Field::new("search", "Search songs"), colors))
            .child(two_columns(empty, skeletons))
    }
}
