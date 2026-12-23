//! The larger blocks: `ui/EmptyState.tsx`, `ui/Skeleton.tsx` and the page header `TitleContainer.tsx`.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{Button, Dropdown, icon, label, text, tracked};
use crate::css::{css, tw};
use crate::layers::{Menu, Menus};
use crate::motion::{self, Curve, ms};
use crate::theme::Tokens;
use crate::words::Words;

/// `EmptyState`: what is missing and how to fill it, centred.
#[derive(IntoElement)]
pub struct EmptyState {
    icon: &'static str,
    title: SharedString,
    description: Option<SharedString>,
    action: Option<AnyElement>,
}

impl EmptyState {
    pub fn new(icon: &'static str, title: impl Into<SharedString>) -> Self {
        Self { icon, title: title.into(), description: None, action: None }
    }

    pub fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Usually a primary [`Button`] that does exactly that.
    pub fn action(mut self, action: impl IntoElement) -> Self {
        self.action = Some(action.into_any_element());
        self
    }
}

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(tw(3.0))
            .px(tw(8.0))
            .py(tw(16.0))
            .child(
                div()
                    .mb(tw(1.0))
                    .size(tw(14.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded_full()
                    .bg(t.surface_2)
                    .child(icon(self.icon, 28.0, false, t.ink_dim)),
            )
            .child(text(self.title, 15.0, 20.0, 600.0, t.ink).whitespace_normal().text_center())
            .when_some(self.description, |b, description| {
                let description = text(description, 13.5, 18.0, 400.0, t.ink_dim).whitespace_normal();
                b.child(description.max_w(css(416.0)).text_center())
            })
            .when_some(self.action, |b, action| {
                b.child(div().mt(tw(2.0)).flex().items_center().gap(tw(2.0)).child(action))
            })
    }
}

/// How much of a placeholder is seen now.
#[derive(Clone, Copy, Debug)]
pub struct Pulse(f32);

impl Pulse {
    /// `animate-skeleton`: between all and 55% of it, over 1.4 s.
    pub fn skeleton(window: &mut Window, cx: &mut App) -> Self {
        Self(1.0 - 0.45 * motion::pulse("skeleton", ms(1400), Curve::EaseInOut, window, cx))
    }

    /// `animate-pulse`: between all and a half of it, over 2 s.
    pub fn slow(window: &mut Window, cx: &mut App) -> Self {
        Self(1.0 - 0.5 * motion::pulse("pulse", ms(2000), Curve::Pulse, window, cx))
    }
}

/// `Skeleton`: a placeholder block, surface-2 with a 6 px radius.
pub fn skeleton(t: &Tokens, pulse: Pulse) -> Div {
    div().rounded(css(6.0)).bg(t.surface_2).opacity(pulse.0)
}

/// `SkeletonTiles`: placeholder cards, a cover and two lines.
pub fn skeleton_tiles(t: &Tokens, count: usize, pulse: Pulse) -> Div {
    div().w_full().flex().gap(tw(5.0)).children((0..count).map(|_| {
        let cover = skeleton(t, pulse).w_full().aspect_square();
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(tw(2.0))
            .child(cover)
            .child(skeleton(t, pulse).h(tw(3.0)).w(relative(2.0 / 3.0)))
            .child(skeleton(t, pulse).h(css(10.0)).w(relative(0.5)))
    }))
}

/// `SkeletonRows`: placeholder song rows, a cover, two lines and the length.
pub fn skeleton_rows(t: &Tokens, count: usize, pulse: Pulse) -> Div {
    div().w_full().flex().flex_col().gap(tw(1.0)).children((0..count).map(|_| {
        div()
            .h(css(50.0))
            .flex()
            .items_center()
            .gap(css(14.0))
            .px(css(10.0))
            .child(skeleton(t, pulse).flex_none().size(css(38.0)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(css(6.0))
                    .child(skeleton(t, pulse).h(tw(3.0)).w(relative(1.0 / 3.0)))
                    .child(skeleton(t, pulse).h(css(10.0)).w(relative(1.0 / 5.0))),
            )
            .child(skeleton(t, pulse).flex_none().h(css(10.0)).w(tw(10.0)))
    }))
}

/// The head of a card that is folded and unfolded by any place of it (`label.title-container`): an
/// icon with words on the left, the arrow on the right.
pub fn fold_head(
    id: impl Into<SharedString>,
    (mark, words): (&'static str, SharedString),
    weight: (f32, f32, f32),
    is_open: bool,
    on_fold: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Stateful<Div> {
    let t = cx.global::<Tokens>();
    let id = id.into();
    let (arrow, tip) =
        if is_open { ("arrow_drop_up", "common.hideSuggestion") } else { ("arrow_drop_down", "common.showSuggestion") };
    let on_fold = Rc::new(on_fold);
    let by_arrow = on_fold.clone();
    let name = format!("{id}-head");
    let (size, line, weight) = weight;
    div()
        .id(SharedString::from(name.clone()))
        .debug_selector(|| name)
        .flex()
        .items_center()
        .justify_between()
        .cursor_pointer()
        .text_color(t.echo)
        .on_click(move |event, window, cx| on_fold(event, window, cx))
        .child(
            div()
                .flex()
                .items_center()
                .gap(tw(2.0))
                .child(icon(mark, 24.0, false, t.echo))
                .child(label(words, size, line, weight)),
        )
        .child(Button::new(id).icon(arrow).icon_size(30.0).square(30.0).tooltip(cx.global::<Words>().t(tip)).on_click(
            move |event, window, cx| {
                cx.stop_propagation();
                by_arrow(event, window, cx);
            },
        ))
}

/// The `TitleContainer` of a part of a page: a smaller title with its meta, and what it offers on the
/// right of it or under it.
#[derive(IntoElement)]
pub struct SectionTitle {
    title: SharedString,
    meta: Option<(SharedString, bool)>,
    controls: Vec<AnyElement>,
    is_stacked: bool,
    weight: f32,
}

impl SectionTitle {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), meta: None, controls: Vec::new(), is_stacked: false, weight: 600.0 }
    }

    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some((meta.into(), false));
        self
    }

    /// How many are chosen, in place of the meta.
    pub fn chosen(mut self, words: impl Into<SharedString>) -> Self {
        self.meta = Some((words.into(), true));
        self
    }

    pub fn control(mut self, control: impl IntoElement) -> Self {
        self.controls.push(control.into_any_element());
        self
    }

    /// A title of what is less than the rest of the page.
    pub fn light(mut self) -> Self {
        self.weight = 400.0;
        self
    }

    /// The controls stand under the title.
    pub fn stacked(mut self) -> Self {
        self.is_stacked = true;
        self
    }
}

impl RenderOnce for SectionTitle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>();
        let title = div()
            .flex()
            .min_w_0()
            .items_start()
            .gap(tw(3.0))
            .child(tracked(text(self.title, 24.0, 32.0, self.weight, t.ink), -0.01))
            .when_some(self.meta, |b, (meta, is_chosen)| {
                let ink = if is_chosen { t.echo } else { Rgba { a: 0.7 * t.ink.a, ..t.ink } };
                b.child(text(meta, 14.0, 20.0, 400.0, ink).mt(px(SECTION_META_DROP)))
            });
        // An empty row of controls would take a gap of its own.
        let controls = (!self.controls.is_empty())
            .then(|| div().flex().flex_wrap().items_center().gap(tw(2.0)).children(self.controls));
        let block = div().flex().gap(tw(3.0)).mt(tw(1.0)).mb(tw(4.0)).child(title);
        if self.is_stacked {
            block.flex_col().children(controls)
        } else {
            // Under the title they stay on the right.
            block.flex_wrap().items_center().pr(tw(4.0)).children(controls.map(|controls| controls.ml_auto()))
        }
    }
}

/// As [`META_DROP`], of a 24 px title over a 32 px line and a 14 px meta over a 20 px one.
const SECTION_META_DROP: f32 = 9.0;

/// `TitleContainer`: a list page's title with its meta, then the main actions, quiet icon actions
/// and a ⋯ button on the left, sort and filter on the right.
#[derive(IntoElement)]
pub struct TitleContainer {
    /// None where the page's own head tells it.
    title: Option<SharedString>,
    meta: Option<(SharedString, bool)>,
    labelled: Vec<Button>,
    icons: Vec<Button>,
    overflow: Option<OnMore>,
    dropdowns: Vec<Dropdown>,
    /// The steps before each dropdown when they follow the buttons.
    dropdowns_after: Option<f32>,
    /// After the dropdowns that follow the buttons.
    last: Option<Button>,
    /// How far it has settled as the list under it moved, 0 to 1.
    settled: f32,
}

/// Gives the ⋯ menu.
type OnMore = Box<dyn Fn(&App) -> Menu>;

impl TitleContainer {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: Some(title.into()), ..Self::untitled() }
    }

    pub fn untitled() -> Self {
        Self {
            title: None,
            meta: None,
            labelled: Vec::new(),
            icons: Vec::new(),
            overflow: None,
            dropdowns: Vec::new(),
            dropdowns_after: None,
            last: None,
            settled: 0.0,
        }
    }

    /// How far it has settled as the list under it moved (A16, [`motion::settled`]): a hairline
    /// comes under it and the title shrinks to four fifths, from its left.
    pub fn settled(mut self, share: f32) -> Self {
        self.settled = share;
        self
    }

    pub fn meta(mut self, meta: impl Into<SharedString>) -> Self {
        self.meta = Some((meta.into(), false));
        self
    }

    /// How many are chosen, in place of the meta.
    pub fn chosen(mut self, words: impl Into<SharedString>) -> Self {
        self.meta = Some((words.into(), true));
        self
    }

    /// A labelled action, in order of weight.
    pub fn button(mut self, button: Button) -> Self {
        self.labelled.push(button);
        self
    }

    /// A quiet icon action.
    pub fn icon_button(mut self, button: Button) -> Self {
        self.icons.push(button);
        self
    }

    /// The rare and the destructive actions live in the ⋯ menu.
    pub fn overflow(mut self, menu: impl Fn(&App) -> Menu + 'static) -> Self {
        self.overflow = Some(Box::new(menu));
        self
    }

    pub fn dropdown(mut self, dropdown: Dropdown) -> Self {
        self.dropdowns.push(dropdown);
        self
    }

    /// Places the dropdowns right after the buttons, each this many spacing steps from what is on its
    /// left, and not on the right of the page.
    pub fn dropdowns_after(mut self, steps: f32) -> Self {
        self.dropdowns_after = Some(steps);
        self
    }

    /// An action after the [dropdowns that follow the buttons](Self::dropdowns_after).
    pub fn last(mut self, button: Button) -> Self {
        self.last = Some(button);
        self
    }
}

/// The meta's offset under the title's top: the two share a baseline (`items-baseline`), measured
/// on the reference (30 px title over a 34 px line, 12 px meta over a 16 px line).
const META_DROP: f32 = 15.0;

/// The line that comes under a page's header as it settles (`box-shadow: 0 1px 0`): as wide as the
/// header, just under it, which must be `relative`.
pub fn hairline(settled: f32, t: &Tokens) -> Div {
    let line = Rgba { a: t.line.a * settled, ..t.line };
    div().absolute().left_0().right_0().bottom(px(-1.0)).h(px(1.0)).bg(line)
}

impl RenderOnce for TitleContainer {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let has_labelled = !self.labelled.is_empty();
        let title_row = div()
            .flex()
            .min_w_0()
            .items_start()
            .gap(tw(3.0))
            .children(self.title.map(|title| {
                let title = tracked(text(title, 30.0, 34.0, 600.0, t.ink), -0.01);
                group(title).scale(1.0 - 0.2 * self.settled).origin(0.0, 0.5)
            }))
            .when_some(self.meta, |b, (meta, is_chosen)| {
                let (weight, ink) = if is_chosen { (500.0, t.echo) } else { (400.0, t.ink_dim) };
                b.child(text(meta, 12.0, 16.0, weight, ink).mt(px(META_DROP)))
            });
        let mut left = div().min_w_0().flex().flex_wrap().items_center().gap(tw(2.0)).children(self.labelled);
        if !self.icons.is_empty() {
            left = left.child(
                div().flex().items_center().gap(css(2.0)).when(has_labelled, |b| b.ml(tw(1.0))).children(self.icons),
            );
        }
        if let Some(menu) = self.overflow {
            let more =
                Button::new("title-more").icon("more_horiz").tooltip(cx.global::<Words>().t("common.moreOptions"));
            left = left.child(more.on_open(move |button, window, cx| Menus::show_under(menu(cx), button, window, cx)));
        }
        let (left, right) = match self.dropdowns_after {
            Some(steps) => {
                let place = || div().ml(tw(steps - 2.0));
                let dropdowns = self.dropdowns.into_iter().map(|dropdown| place().child(dropdown));
                (left.children(dropdowns).children(self.last.map(|button| place().child(button))), None)
            }
            // An empty row would take a gap of its own.
            None if self.dropdowns.is_empty() => (left, None),
            None => (left, Some(div().flex().flex_wrap().items_center().gap(tw(2.0)).children(self.dropdowns))),
        };
        // What has no room goes over to the next line.
        let controls = div().flex().flex_wrap().items_center().justify_between().gap(tw(2.0));
        // `pr-4` of the pages whose dropdowns follow the buttons.
        let controls = controls.when(self.dropdowns_after.is_some(), |controls| controls.pr(tw(4.0)));
        div()
            .relative()
            .flex()
            .flex_col()
            .gap(tw(3.0))
            .text_color(t.ink)
            .child(title_row)
            .child(controls.child(left).children(right))
            .when(self.settled > 0.0, |d| d.child(hairline(self.settled, &t)))
    }
}
