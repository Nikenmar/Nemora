//! What stands round the map: the title with the search, what the dots tell, the tools, the box the
//! map is in and the small map in its corner.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::tastemap::FEW_PLAYS;

use super::chart::Chart;
use super::paint::Mode;
use super::plane::{Spot, spot};
use super::{SMALL, TasteMapPage, Tool, hand};
use crate::css::{css, css_line, tw};
use crate::layers::shadow_float;
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Button, TextField, label, text, tracked};
use crate::theme::Tokens;
use crate::words::Words;

const TOOLS: [(Tool, &str); 3] =
    [(Tool::Island, "tasteMap.toolIsland"), (Tool::Area, "tasteMap.toolArea"), (Tool::Lasso, "tasteMap.toolLasso")];

/// The colour at this share of its strength.
pub fn faded(color: Rgba, share: f32) -> Rgba {
    Rgba { a: color.a * share, ..color }
}

/// A name, and what is said of it in a quieter colour, in one line that is cut where it ends.
pub fn name_and_more(name: &str, weight: f32, more: &str, t: &Tokens) -> Div {
    let words = SharedString::from(format!("{name}{more}"));
    let quiet = HighlightStyle { color: Some(t.ink_dim.into()), ..HighlightStyle::default() };
    let strong = HighlightStyle { font_weight: Some(FontWeight(weight)), ..HighlightStyle::default() };
    let looks = [(0..name.len(), strong), (name.len()..words.len(), quiet)];
    div()
        .min_w_0()
        .text_size(css(12.0))
        .line_height(css_line(16.0))
        .text_color(t.ink)
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(StyledText::new(words).with_highlights(looks.into_iter().filter(|(range, _)| !range.is_empty())))
}

/// A choice in a row of them (`h-7 rounded-full px-3 text-small`).
fn chip(
    words: SharedString,
    is_on: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let t = cx.global::<Tokens>().clone();
    let name = SharedString::from(format!("chip: {words}"));
    let id = ElementId::Name(name.clone());
    let focus = focus(&id, window, cx);
    let ring = focus.visible.then(|| outline(0.0, None, 0.0, window, cx));
    let (fill, ink) = if is_on { (t.accent, t.on_accent) } else { (t.surface_2, t.ink) };
    let lit = faded(t.line, 0.7);
    div()
        .id(id)
        .debug_selector(move || name.to_string())
        .track_focus(&focus.handle)
        .relative()
        .flex_none()
        .h(tw(7.0))
        .flex()
        .items_center()
        .px(tw(3.0))
        .rounded_full()
        .bg(fill)
        .text_color(ink)
        .cursor_pointer()
        .when(!is_on, |chip| chip.hover(move |chip| chip.bg(lit)))
        .on_click(on_click)
        .child(label(words, 12.0, 16.0, 400.0))
        .children(ring)
}

impl TasteMapPage {
    fn search_field(&mut self, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(search) = &self.search {
            return search.clone();
        }
        let placeholder = words.t("tasteMap.searchPlaceholder");
        let search = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe_in(&search, window, |page: &mut Self, search, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let words = search.read(cx).value();
                page.found = page.chart().map(|chart| chart.find(&words)).unwrap_or_default();
                cx.notify();
            }
            InputEvent::PressEnter { .. } => {
                if let Some(first) = page.found.first() {
                    page.go_to_found(*first, window, cx);
                }
            }
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        self.search = Some(search.clone());
        search
    }

    fn go_to_found(&mut self, song: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_search(window, cx);
        self.fly_to(song, cx);
        (self.hovered, self.hovered_island) = (Some(song), None);
        self.add_up();
        window.focus(&self.focus, cx);
    }

    fn forget_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.found.clear();
        if let Some(search) = &self.search {
            search.update(cx, |search, cx| search.set_value("", window, cx));
        }
        cx.notify();
    }

    /// The field that looks for a song, with what it found under it.
    fn search(&mut self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let field = self.search_field(words, window, cx);
        let is_focused = field.read(cx).focus_handle(cx).is_focused(window);
        let chart = self.chart().filter(|_| is_focused && !self.found.is_empty()).cloned();
        let found = chart.map(|chart| {
            let rows: Vec<_> = self.found.iter().map(|&song| self.found_row(song, &chart, t, cx)).collect();
            let list = div()
                .id("taste-map-found")
                .occlude()
                .absolute()
                .left_0()
                .top(tw(9.0))
                .w(tw(72.0))
                .py(tw(1.0))
                .rounded(css(8.0))
                .overflow_hidden()
                .bg(t.surface_3)
                .shadow(vec![shadow_float(t)])
                .children(rows);
            // Over the map, which is drawn after it.
            div().absolute().top_0().left_0().child(deferred(list))
        });
        let forget = cx.listener(|page, event: &KeyDownEvent, window, cx| {
            let is_empty = page.search.as_ref().is_none_or(|search| search.read(cx).value().is_empty());
            if event.keystroke.key == "escape" && !is_empty {
                page.forget_search(window, cx);
                cx.stop_propagation();
            }
        });
        div()
            .relative()
            .w(tw(56.0))
            .capture_key_down(forget)
            .child(TextField::new("taste-map-search", &field).pill())
            .children(found)
    }

    fn found_row(&self, song: usize, chart: &Chart, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let found = &chart.songs[song];
        let artist = found.artist.as_ref().map(|artist| format!(" · {artist}")).unwrap_or_default();
        let lit = faded(t.line, 0.6);
        let name = SharedString::from(format!("found: {}", found.title));
        div()
            .id(("found", song))
            .debug_selector(move || name.to_string())
            .w_full()
            .px(tw(3.0))
            .py(tw(1.5))
            .cursor_pointer()
            .hover(move |row| row.bg(lit))
            .child(name_and_more(&found.title, 500.0, &artist, t))
            // Before the field loses the keyboard, and the list with it.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |page, _, window, cx| {
                    window.prevent_default();
                    cx.stop_propagation();
                    page.go_to_found(song, window, cx);
                }),
            )
    }

    pub(super) fn header(&mut self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_spread = self.parts.navigation.read(cx).is_spread();
        let button = |id: &'static str, icon: &'static str| Button::new(id).icon(icon).label_size(14.0);
        let all = button("taste-map-fit", "fit_screen").label(words.t("tasteMap.fit"));
        let redraw = words.t(if self.is_redrawing { "tasteMap.redrawing" } else { "tasteMap.redraw" });
        let redraw = button("taste-map-redraw", "refresh")
            .label(redraw)
            .tooltip(words.t("tasteMap.redrawHint"))
            .disabled(self.is_redrawing);
        let (icon, said) = if is_spread {
            ("close_fullscreen", "tasteMap.exitFullScreen")
        } else {
            ("open_in_full", "tasteMap.fullScreen")
        };
        let spread = button("taste-map-full-screen", icon).square(32.0).tooltip(words.t(said));
        // What stands under the title has its letters as close as the title's are, whatever their size.
        let spaced = |control: Div, size: f32| tracked(control, -0.3 / size);
        let search = spaced(self.search(t, words, window, cx), 12.0);
        let buttons = div()
            .flex()
            .items_center()
            .gap(tw(2.0))
            .child(all.on_click(cx.listener(|page, _, _, cx| page.fly(page.fitted, cx))))
            .child(redraw.on_click(cx.listener(|page, _, _, cx| page.redraw(cx))))
            .child(spread.on_click(cx.listener(move |page, _, window, cx| page.set_spread(!is_spread, window, cx))));
        let controls = div().flex().items_center().gap(tw(2.0)).child(search).child(spaced(buttons, 14.0));
        let title = tracked(text(words.t("tasteMap.title"), 30.0, 34.0, 600.0, t.ink), -0.01);
        div().mb(tw(2.0)).flex().flex_col().items_start().gap(tw(2.0)).child(title).child(controls)
    }

    /// The map laid out from nothing, its islands where they fall.
    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.is_redrawing = true;
        self.read(true, cx);
        cx.notify();
    }

    /// Gives the map the whole window, or takes it back.
    pub(super) fn set_spread(&mut self, is_spread: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.parts.navigation.update(cx, |navigation, cx| navigation.spread(is_spread, cx));
        window.focus(&self.focus, cx);
    }

    pub(super) fn chips(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let modes = Mode::ALL.map(|mode| {
            let choose = cx.listener(move |page, _: &ClickEvent, _, cx| {
                page.mode = mode;
                cx.notify();
            });
            chip(words.t(mode.keys().0), self.mode == mode, choose, window, cx)
        });
        let tools = TOOLS.map(|(tool, name)| {
            let choose = cx.listener(move |page, _: &ClickEvent, _, cx| {
                page.tool = tool;
                cx.notify();
            });
            chip(words.t(name), self.tool == tool, choose, window, cx)
        });
        let title = text(words.t("tasteMap.tools"), 12.0, 16.0, 400.0, t.ink_dim).ml(tw(3.0)).mr(tw(1.0));
        let row = div().mb(tw(2.0)).flex().flex_wrap().items_center().gap(tw(2.0));
        row.children(modes).child(title).children(tools)
    }

    pub(super) fn legend(&self, t: &Tokens, words: &Words) -> Div {
        let few = self.chart().filter(|chart| chart.plays < FEW_PLAYS);
        let few = few.map(|chart| format!("{} ", words.count("tasteMap.fewPlays", chart.plays))).unwrap_or_default();
        let legend = format!("{few}{} {}", words.t(self.mode.keys().1), words.t("tasteMap.howTo"));
        text(legend, 12.0, 16.0, 400.0, t.ink_dim).mb(tw(3.0)).whitespace_normal()
    }

    /// The map with what stands on it.
    pub(super) fn map_box(&mut self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let page = cx.entity();
        let map = canvas(
            // As large as it is laid out: rounded to pixels, it would be another scale of the map.
            |bounds, window, _| Bounds::new(bounds.origin, bounds.size + window.last_layout_size_residual()),
            move |_, bounds, window, cx| {
                let scene = page.update(cx, |page, cx| page.scene(bounds, window, cx));
                if let Some(scene) = scene {
                    let t = cx.global::<Tokens>().clone();
                    scene.paint(bounds.origin, &t, window, cx);
                }
                hand::follow(page.downgrade(), window);
            },
        );
        let is_lit = self.focus.is_focused(window) && window.last_input_was_keyboard();
        let ring = is_lit.then(|| outline(0.0, Some(12.0), 0.0, window, cx));
        let cards = self.cards(t, words, window, cx);
        let map = self
            .touched(div().id("taste-map"), cx)
            .debug_selector(|| "taste-map".into())
            .track_focus(&self.focus)
            .relative()
            .size_full()
            .overflow_hidden()
            .rounded(css(12.0))
            .bg(t.surface_1)
            .child(map.absolute().top_0().left_0().size_full())
            .child(self.small_map(t, cx))
            .children(cards);
        div().relative().flex_1().min_h_0().mb(tw(4.0)).child(map).children(ring)
    }

    /// The whole map in the corner, with the part of it that is in the box.
    fn small_map(&self, t: &Tokens, cx: &mut Context<Self>) -> Stateful<Div> {
        let picture = self.pictures.as_ref().map(|pictures| pictures.small.clone());
        let (camera, view, accent) = (self.camera, self.view, t.accent);
        let small = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                if let Some(picture) = picture
                    && let Err(error) = window.paint_image(bounds, bounds, Corners::default(), picture, 0, false)
                {
                    log::warn!("the small taste map: {error}");
                }
                let place = |at: Spot| {
                    let on_map = camera.on_map(at);
                    bounds.origin + point(css(SMALL * on_map.x as f32), css(SMALL * on_map.y as f32))
                };
                let seen = Bounds::from_corners(place(spot(0.0, 0.0)), place(spot(view.width, view.height)));
                window.with_free_edges(|window| {
                    let (frame, nothing) = (seen.dilate(css(0.75)), transparent_black());
                    window.paint_quad(quad(frame, px(0.0), nothing, css(1.5), accent, BorderStyle::Solid));
                });
            },
        );
        div()
            .id("taste-map-small")
            .debug_selector(|| "taste-map-small".into())
            .occlude()
            .absolute()
            .right(tw(3.0))
            .bottom(tw(3.0))
            .size(css(SMALL))
            .rounded(css(8.0))
            .overflow_hidden()
            .bg(faded(t.surface_2, 0.8))
            .shadow(vec![shadow_float(t)])
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press_small))
            .child(small.size_full())
    }
}
