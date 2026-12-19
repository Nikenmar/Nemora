//! The choice controls: `ui/Segmented.tsx`, `ui/Toggle.tsx`, `Checkbox.tsx`, `Dropdown.tsx` and the
//! one-line field of `ui/classes.ts` (`fieldClass`).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::focus::{Focus, focus, outline};
use super::touch::{Touched, sunk, touch};
use super::{glyph, icon, label, text};
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Menus, Tip};
use crate::motion::{Curve, Glide, SHORT, Timing, glide, glide_colour, ms};
use crate::theme::Tokens;

fn with_alpha(color: Rgba, alpha: f32) -> Hsla {
    Rgba { a: color.a * alpha, ..color }.into()
}

/// How the colours of a control change (`transition-colors duration-150`).
const COLOURS: Timing = Timing::new(ms(150), Curve::Colour);

type OnPick = Rc<dyn Fn(usize, &mut Window, &mut App)>;

/// `Segmented`: two to four options side by side in a bordered pill; the chosen one sits on a
/// surface-2 thumb, which slides to another one.
#[derive(IntoElement)]
pub struct Segmented {
    id: ElementId,
    options: Vec<SharedString>,
    /// Beside the options, where they have any.
    icons: Vec<&'static str>,
    is_small: bool,
    selected: usize,
    on_pick: Option<OnPick>,
}

impl Segmented {
    pub fn new(
        id: impl Into<ElementId>,
        options: impl IntoIterator<Item = impl Into<SharedString>>,
        selected: usize,
    ) -> Self {
        let options = options.into_iter().map(Into::into).collect();
        Self { id: id.into(), options, icons: Vec::new(), is_small: false, selected, on_pick: None }
    }

    /// The icons of the options, in their order; that of the chosen one is filled.
    pub fn icons(mut self, icons: impl IntoIterator<Item = &'static str>) -> Self {
        self.icons = icons.into_iter().collect();
        self
    }

    /// `size="sm"`.
    pub fn small(mut self) -> Self {
        self.is_small = true;
        self
    }

    /// Given the place of the option that was pressed, unless it is the chosen one.
    pub fn on_pick(mut self, handler: impl Fn(usize, &mut Window, &mut App) + 'static) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// What lies under the chosen option.
#[derive(Default)]
struct Thumb {
    option: Bounds<Pixels>,
    left: Glide<Pixels>,
    width: Glide<Pixels>,
}

impl Thumb {
    fn draw(thumb: Rc<RefCell<Self>>, color: Rgba) -> impl IntoElement {
        let paint = move |row: Bounds<Pixels>, (): (), window: &mut Window, cx: &mut App| {
            let Thumb { option, left, width } = &mut *thumb.borrow_mut();
            let slides = Timing::new(SHORT, Curve::Spring);
            // Where it is in the row does not change as the page is scrolled.
            let left = left.to(option.left() - row.left(), slides, window, cx) + row.left();
            let width = width.to(option.size.width, slides, window, cx);
            let shown = Bounds { origin: point(left, option.top()), size: size(width, option.size.height) };
            window.paint_quad(fill(shown, color).corner_radii(option.size.height / 2.0));
        };
        canvas(|_, _, _| (), paint).absolute().top_0().left_0()
    }
}

impl RenderOnce for Segmented {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let thumb = window.use_keyed_state((self.id.clone(), "thumb"), cx, |_, _| Rc::<RefCell<Thumb>>::default());
        let thumb = thumb.read(cx).clone();
        // Every option is a button of its own in the Tab order (`focus-visible:outline-offset-1`).
        let focuses: Vec<Focus> = window.with_id(self.id.clone(), |window| {
            self.options.iter().map(|option| focus(&option.clone().into(), window, cx)).collect()
        });
        let rings: Vec<Option<Canvas<()>>> =
            focuses.iter().map(|focus| focus.visible.then(|| outline(1.0, None, 0.0, window, cx))).collect();
        let group = self.id.to_string();
        let inks: Vec<Hsla> = (0..self.options.len())
            .map(|at| {
                let ink = if at == self.selected { t.ink } else { t.ink_dim };
                glide_colour((self.id.clone(), format!("ink-{at}")), ink, COLOURS, window, cx)
            })
            .collect();
        div()
            .id(self.id)
            .flex_none()
            .flex()
            .items_center()
            .h(tw(if self.is_small { 7.0 } else { 8.0 }))
            .p(css(2.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(t.line)
            .child(Thumb::draw(thumb.clone(), t.surface_2))
            .children(self.options.into_iter().zip(focuses.into_iter().zip(rings)).enumerate().map(
                |(index, (option, (focus, ring)))| {
                    let on = index == self.selected;
                    let ink = inks[index];
                    let hover_ink: Hsla = t.ink.into();
                    let on_pick = self.on_pick.clone().filter(|_| !on);
                    let name = format!("{group}: {option}");
                    // Ids nest under the group's: the option's own text is enough.
                    div()
                        .id(option.clone())
                        .h_full()
                        .flex()
                        .items_center()
                        .gap(tw(1.5))
                        .px(tw(3.0))
                        .rounded_full()
                        .text_color(ink)
                        .when(on, |b| {
                            let thumb = thumb.clone();
                            let place =
                                canvas(move |bounds, _, _| thumb.borrow_mut().option = bounds, |_, (), _, _| ());
                            b.child(place.absolute().top_0().left_0().size_full())
                        })
                        .when(!on, |b| b.cursor_pointer().hover(move |s| s.text_color(hover_ink)))
                        .track_focus(&focus.handle)
                        .debug_selector(|| name)
                        .when_some(on_pick, |b, pick| b.on_click(move |_, window, cx| pick(index, window, cx)))
                        .children(self.icons.get(index).map(|name| glyph(name, 16.0, on)))
                        .child(label(option, 13.0, 19.5, 500.0))
                        .children(ring)
                },
            ))
    }
}

/// `Toggle`: an on/off switch, a blue track when on.
#[derive(IntoElement)]
pub struct Toggle {
    id: ElementId,
    on: bool,
    disabled: bool,
}

impl Toggle {
    pub fn new(id: impl Into<ElementId>, on: bool) -> Self {
        Self { id: id.into(), on, disabled: false }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Toggle {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let focus = (!self.disabled).then(|| focus(&self.id, window, cx));
        let ring = focus.as_ref().filter(|focus| focus.visible).map(|_| outline(2.0, None, 0.0, window, cx));
        // Tailwind's `shadow-sm`: 0 1px 2px 0 rgb(0 0 0 / 0.05).
        let knob_shadow = BoxShadow::new(px(0.0), css(1.0), with_alpha(t.shade, 0.05)).blur_radius(css(2.0) / 2.0);
        let track = if self.on { t.accent } else { t.line };
        let track = glide_colour((self.id.clone(), "track"), track, COLOURS, window, cx);
        let way = if self.on { 16.0 } else { 0.0 };
        let way = glide((self.id.clone(), "knob"), way, Timing::new(ms(200), Curve::Out), window, cx);
        div()
            .id(self.id)
            .flex_none()
            .relative()
            .flex()
            .items_center()
            .w(css(38.0))
            .h(css(22.0))
            .rounded_full()
            .bg(track)
            .when(self.disabled, |b| b.opacity(0.4))
            .when(!self.disabled, |b| b.cursor_pointer())
            .when_some(focus, |b, focus| b.track_focus(&focus.handle))
            .children(ring)
            .child(
                div()
                    .absolute()
                    .left(css(3.0 + way))
                    .size(tw(4.0))
                    .rounded_full()
                    .bg(if self.on { t.on_accent } else { t.ink })
                    .shadow(vec![knob_shadow]),
            )
    }
}

/// `Checkbox`: an 18 px box with a check, and its label.
#[derive(IntoElement)]
pub struct Checkbox {
    id: ElementId,
    checked: bool,
    label: Option<SharedString>,
    disabled: bool,
    on_change: Option<OnChange>,
}

type OnChange = Box<dyn Fn(&bool, &mut Window, &mut App)>;

impl Checkbox {
    pub fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self { id: id.into(), checked, label: None, disabled: false, on_change: None }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Hears what the box is to be after a click.
    pub fn on_change(mut self, on_change: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(on_change));
        self
    }
}

impl RenderOnce for Checkbox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        // The label around box and text takes the focus (`rounded-md`, offset 2).
        let focus = (!self.disabled).then(|| focus(&self.id, window, cx));
        let ring = focus.as_ref().filter(|focus| focus.visible).map(|_| outline(2.0, Some(6.0), 0.0, window, cx));
        let group: SharedString = format!("checkbox-{:?}", self.id).into();
        let hover_border: Hsla = t.ink.into();
        let edge = if self.checked { t.accent } else { t.ink_dim };
        let edge = glide_colour((self.id.clone(), "edge"), edge, COLOURS, window, cx);
        let filled = if self.checked { t.accent } else { Rgba { a: 0.0, ..t.accent } };
        let filled = glide_colour((self.id.clone(), "filled"), filled, COLOURS, window, cx);
        let mark = div()
            .id((self.id.clone(), "mark"))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .size(css(18.0))
            .rounded(css(5.0))
            .border(css(1.5))
            .border_color(edge)
            .bg(filled)
            .map(|b| {
                if self.checked {
                    b.child(icon("check", 14.0, true, t.on_accent))
                } else {
                    b.group_hover(group.clone(), move |s| s.border_color(hover_border))
                }
            });
        let (checked, name) = (self.checked, self.id.to_string());
        div()
            .id(self.id)
            .debug_selector(|| name)
            .group(group.clone())
            .flex_none()
            .flex()
            .items_center()
            .rounded(css(6.0))
            .text_color(t.ink)
            .when(self.disabled, |b| b.opacity(0.5))
            .when(!self.disabled, |b| b.cursor_pointer())
            .when_some(self.on_change.filter(|_| !self.disabled), |b, on_change| {
                b.on_click(move |_, window, cx| on_change(&!checked, window, cx))
            })
            .when_some(focus, |b, focus| b.track_focus(&focus.handle))
            .child(mark)
            .when_some(self.label, |b, content| b.child(div().ml(tw(3.0)).child(label(content, 13.5, 18.0, 400.0))))
            .children(ring)
    }
}

/// `Dropdown`: the chosen option as a chip with its icon and a chevron; it opens the app's menu.
#[derive(IntoElement)]
pub struct Dropdown {
    id: ElementId,
    icon: &'static str,
    value: SharedString,
    disabled: bool,
    is_wide: bool,
    tooltip: Option<SharedString>,
    menu: Option<OnList>,
}

/// Gives the menu of the choices.
type OnList = Box<dyn Fn() -> Menu>;

impl Dropdown {
    /// `icon`: `swap_vert` for a sort, `filter_list` for a filter, `tune` otherwise (`guessIcon`).
    pub fn new(id: impl Into<ElementId>, icon: &'static str, value: impl Into<SharedString>) -> Self {
        let value = value.into();
        Self { id: id.into(), icon, value, disabled: false, is_wide: false, tooltip: None, menu: None }
    }

    /// What the choice is about.
    pub fn tooltip(mut self, words: impl Into<SharedString>) -> Self {
        self.tooltip = Some(words.into());
        self
    }

    /// What there is to choose from: words and an id of each. `on_pick` hears the id.
    pub fn choices(
        self,
        choices: Vec<(SharedString, &'static str)>,
        chosen: &str,
        on_pick: impl Fn(&'static str, &mut Window, &mut App) + 'static,
    ) -> Self {
        let (chosen, on_pick) = (chosen.to_owned(), Rc::new(on_pick));
        self.menu(move || {
            Menu::new().items(choices.iter().map(|(words, id)| {
                let (id, on_pick) = (*id, on_pick.clone());
                MenuItem::new(words.clone(), move |window, cx| on_pick(id, window, cx)).checked(id == chosen)
            }))
        })
    }

    /// The menu it opens, for choices that are known only then.
    pub fn menu(mut self, menu: impl Fn() -> Menu + 'static) -> Self {
        self.menu = Some(Box::new(menu));
        self
    }

    /// `h-9 w-full max-w-none`, for a field of a form.
    pub fn wide(mut self) -> Self {
        self.is_wide = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for Dropdown {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let focus = (!self.disabled).then(|| focus(&self.id, window, cx));
        let ring = focus.as_ref().filter(|focus| focus.visible).map(|_| outline(2.0, None, 0.0, window, cx));
        let name = self.id.to_string();
        let touch = touch(&self.id, window, cx);
        let on_it = *touch.read(cx);
        let changes = Timing::new(ms(150), Curve::Out);
        let is_lit = on_it.is_over && !self.disabled;
        let filled = if is_lit { Rgba { a: 0.7 * t.line.a, ..t.line } } else { t.surface_2 };
        let filled = glide_colour((self.id.clone(), "fill"), filled, changes, window, cx);
        let pressed = if self.disabled { 1.0 } else { 0.97 };
        let scale = sunk(&self.id, on_it, (1.0, pressed), changes, window, cx);
        let tip = self.tooltip.map(|words| Tip::new(self.id.clone(), words).slow());
        let place = Rc::new(Cell::new(Bounds::default()));
        let kept = place.clone();
        let button = div()
            .id(self.id)
            .touched(&touch)
            .debug_selector(|| name)
            .child(canvas(move |bounds, _, _| kept.set(bounds), |_, _, _, _| ()).absolute().inset_0())
            .children(tip)
            .when_some(self.menu.filter(|_| !self.disabled), |b, menu| {
                b.on_click(move |_, window, cx| Menus::show_under(menu(), place.get(), window, cx))
            })
            .flex_none()
            .flex()
            .items_center()
            .gap(css(6.0))
            .map(|b| if self.is_wide { b.h(tw(9.0)).w_full() } else { b.h(tw(8.0)).max_w(css(224.0)) })
            .pl(tw(3.0))
            .pr(tw(2.0))
            .rounded_full()
            .bg(filled)
            .text_color(t.ink)
            .when(self.disabled, |b| b.opacity(0.4))
            .when(!self.disabled, |b| b.cursor_pointer())
            .when_some(focus, |b, focus| b.track_focus(&focus.handle))
            .children(ring)
            .child(icon(self.icon, 16.0, false, t.ink_dim))
            .child(
                label(self.value, 13.0, 18.0, 500.0)
                    .when(self.is_wide, |d| d.flex_1().min_w_0())
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .child(icon("expand_more", 18.0, false, t.ink_dim));
        group(button).scale(scale)
    }
}

/// `fieldClass`: a one-line text field, a pill on surface-2; here with its placeholder showing.
#[derive(IntoElement)]
pub struct Field {
    id: ElementId,
    placeholder: SharedString,
}

impl Field {
    pub fn new(id: impl Into<ElementId>, placeholder: impl Into<SharedString>) -> Self {
        Self { id: id.into(), placeholder: placeholder.into() }
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let hover_border: Hsla = t.line.into();
        // `focus:border-line`; no outline, from the keyboard either: the view's stylesheet takes it
        // off text fields, which show their focus with the caret and this border.
        let focus = focus(&self.id, window, cx);
        div()
            .id(self.id)
            .w_full()
            .h(tw(8.0))
            .flex()
            .items_center()
            .px(css(14.0))
            .rounded_full()
            .border(css(1.0))
            .border_color(if focus.focused { hover_border } else { transparent_black() })
            .bg(t.surface_2)
            .hover(move |s| s.border_color(hover_border))
            .track_focus(&focus.handle)
            .child(text(self.placeholder, 13.5, 18.0, 400.0, t.ink_faint))
    }
}
