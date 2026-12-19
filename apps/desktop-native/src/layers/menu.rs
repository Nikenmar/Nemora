//! `ContextMenu/`: the one menu of the application, under the mouse or at the control that opens it.
//! Whoever opens it builds a [`Menu`]; [`Menus`] draws it and takes it away.
//!
//! A submenu opens in place of its menu, with a way back. The keys walk it as they do a system menu:
//! the arrows, Home and End, Enter or Space, Right and Left for a submenu, Escape.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::shadow_float;
use crate::css::{css, tw};
use crate::motion::{CLEAR, Curve, Passage, Timing, ms, passing, scaled};
use crate::primitives::{icon, label, text};
use crate::theme::Tokens;
use crate::words::Words;

/// How near the window's top a menu that opens upwards may come, so it stays clear of the title
/// bar's controls; in CSS pixels, as the lengths below.
const TOP: f32 = 40.0;
const PADDING: f32 = 5.0;
const BORDER: f32 = 1.0;
const ROW: f32 = 32.0;
const LINE: f32 = 9.0;
const HEAD: f32 = 55.0;

type OnPick = Rc<dyn Fn(&mut Window, &mut App)>;

#[derive(Clone)]
enum Act {
    Pick(OnPick),
    Open(Rc<Menu>),
    /// To the menu this submenu opened from.
    Back,
    /// Nothing but to be dragged: a press only closes the menu.
    Drag(OnPick),
}

#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    icon: Option<&'static str>,
    is_filled: bool,
    is_danger: bool,
    act: Act,
}

impl MenuItem {
    pub fn new(label: impl Into<SharedString>, on_pick: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::of(label.into(), Act::Pick(Rc::new(on_pick)))
    }

    /// Opens `menu` in place of the one it is in.
    pub fn submenu(label: impl Into<SharedString>, menu: Menu) -> Self {
        Self::of(label.into(), Act::Open(Rc::new(menu)))
    }

    /// Does its work when it is dragged off the menu, the button still held.
    pub fn handle(label: impl Into<SharedString>, on_drag: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        Self::of(label.into(), Act::Drag(Rc::new(on_drag)))
    }

    fn of(label: SharedString, act: Act) -> Self {
        Self { label, icon: None, is_filled: false, is_danger: false, act }
    }

    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }

    /// A choice among several: the taken one has a check.
    pub fn checked(mut self, is_checked: bool) -> Self {
        self.icon = is_checked.then_some("check");
        self
    }

    /// Its icon is filled: the state it speaks of is on.
    pub fn filled(mut self, is_filled: bool) -> Self {
        self.is_filled = is_filled;
        self
    }

    pub fn danger(mut self) -> Self {
        self.is_danger = true;
        self
    }
}

#[derive(Clone)]
enum Row {
    Item(MenuItem),
    Line,
}

/// What the menu is about, above its items.
#[derive(Clone)]
pub struct MenuHead {
    pub title: SharedString,
    pub subtitle: SharedString,
    pub second: Option<SharedString>,
    pub picture: Option<ImageSource>,
    /// The picture is of an artist.
    pub is_round: bool,
}

/// The items of a menu, in order. What cannot be done now is left out rather than shown grey.
#[derive(Clone, Default)]
pub struct Menu {
    head: Option<MenuHead>,
    rows: Vec<Row>,
}

impl Menu {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn head(mut self, head: MenuHead) -> Self {
        self.head = Some(head);
        self
    }

    pub fn item(mut self, item: MenuItem) -> Self {
        self.rows.push(Row::Item(item));
        self
    }

    pub fn items(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.rows.extend(items.into_iter().map(Row::Item));
        self
    }

    pub fn line(mut self) -> Self {
        self.rows.push(Row::Line);
        self
    }

    fn height(&self) -> Pixels {
        let rows = self.rows.iter().map(|row| match row {
            Row::Item(_) => ROW,
            Row::Line => LINE,
        });
        let head = if self.head.is_some() { HEAD } else { 0.0 };
        css(2.0 * (PADDING + BORDER) + head + rows.sum::<f32>())
    }

    fn act(&self, row: usize) -> Option<&Act> {
        match self.rows.get(row)? {
            Row::Item(item) => Some(&item.act),
            Row::Line => None,
        }
    }

    /// The next item from `from`, round the end; the first one from nowhere.
    fn step(&self, from: Option<usize>, is_down: bool) -> Option<usize> {
        let count = self.rows.len();
        let start = from.unwrap_or(if is_down { count.wrapping_sub(1) } else { 0 });
        (1..=count)
            .map(|step| (start + if is_down { step } else { count - step }) % count)
            .find(|row| self.act(*row).is_some())
    }
}

/// A menu on screen: the last of `levels`, with the ones it was reached through before it.
struct Open {
    levels: Vec<Level>,
    at: Point<Pixels>,
    window: WindowId,
    /// What had the keyboard's focus before.
    before: Option<FocusHandle>,
}

struct Level {
    menu: Rc<Menu>,
    /// The row under the mouse or the keys.
    row: Option<usize>,
}

/// The application's menu, as a view over the window.
pub struct Menus {
    open: Option<Open>,
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// The corner it grows from, as shares of its box.
    corner: Point<f32>,
}

/// The application's one [`Menus`].
struct Layer(Entity<Menus>);

impl Global for Layer {}

impl Menus {
    /// The application's menu; every window draws it.
    pub fn of_app(cx: &mut App) -> Entity<Self> {
        if let Some(layer) = cx.try_global::<Layer>() {
            return layer.0.clone();
        }
        let menus = cx.new(|cx| Self {
            open: None,
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            corner: Point::default(),
        });
        cx.set_global(Layer(menus.clone()));
        menus
    }

    /// Opens `menu` with its corner at `at`, in place of the one that was open.
    pub fn show(menu: Menu, at: Point<Pixels>, window: &mut Window, cx: &mut App) {
        if menu.rows.is_empty() {
            return;
        }
        // Opened on no cover, unless whoever opens it says so after this.
        crate::motion::menu_opened_on(None, cx);
        Self::of_app(cx).update(cx, |menus, cx| {
            let before = match menus.open.take() {
                Some(open) => open.before,
                None => window.focused(cx),
            };
            let window_id = window.window_handle().window_id();
            let level = Level { menu: Rc::new(menu), row: None };
            menus.open = Some(Open { levels: vec![level], at, window: window_id, before });
            menus.scroll = ScrollHandle::new();
            window.focus(&menus.focus, cx);
            cx.notify();
        });
    }

    /// [`show`](Self::show) under the control that opens it.
    pub fn show_under(menu: Menu, control: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        Self::show(menu, point(control.left(), control.bottom() + css(6.0)), window, cx);
    }

    /// [`show_under`](Self::show_under), from the right edge of the control: to the left of it where
    /// there is no room to the right.
    pub fn show_under_end(menu: Menu, control: Bounds<Pixels>, window: &mut Window, cx: &mut App) {
        Self::show(menu, point(control.right(), control.bottom() + css(6.0)), window, cx);
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The labels on screen.
    pub fn labels(&self) -> Vec<SharedString> {
        let rows = self.level().map(|level| level.menu.rows.as_slice()).unwrap_or_default();
        rows.iter()
            .filter_map(|row| match row {
                Row::Item(item) => Some(item.label.clone()),
                Row::Line => None,
            })
            .collect()
    }

    fn level(&self) -> Option<&Level> {
        self.open.as_ref()?.levels.last()
    }

    /// The menu goes; the keyboard is where it was before.
    pub fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(open) = self.open.take() else { return };
        if self.focus.is_focused(window) {
            match open.before {
                Some(before) => window.focus(&before, cx),
                None => window.blur(cx),
            }
        }
        cx.notify();
    }

    fn select(&mut self, row: Option<usize>, cx: &mut Context<Self>) {
        if let Some(level) = self.open.as_mut().and_then(|open| open.levels.last_mut())
            && level.row != row
        {
            level.row = row;
            cx.notify();
        }
    }

    /// Does what a row is for. `by_key`: the keyboard goes on from the first item of a submenu.
    fn pick(&mut self, row: usize, by_key: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(act) = self.level().and_then(|level| level.menu.act(row)).cloned() else { return };
        match act {
            Act::Pick(on_pick) => {
                self.close(window, cx);
                // After this update, so that the item may open a menu of its own.
                window.defer(cx, move |window, cx| on_pick(window, cx));
            }
            Act::Back => self.back(cx),
            Act::Drag(_) => self.close(window, cx),
            Act::Open(inner) => {
                let Some(open) = &mut self.open else { return };
                let mut menu = Menu::new()
                    .item(MenuItem {
                        label: cx.global::<Words>().t("common.back"),
                        icon: Some("arrow_back"),
                        is_filled: false,
                        is_danger: false,
                        act: Act::Back,
                    })
                    .line();
                menu.head = open.levels.first().and_then(|level| level.menu.head.clone());
                menu.rows.extend(inner.rows.iter().cloned());
                let row = by_key.then(|| menu.step(Some(0), true)).flatten();
                open.levels.push(Level { menu: Rc::new(menu), row });
                self.scroll = ScrollHandle::new();
                cx.notify();
            }
        }
    }

    /// Out of a submenu.
    fn back(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &mut self.open
            && open.levels.len() > 1
        {
            open.levels.pop();
            self.scroll = ScrollHandle::new();
            cx.notify();
        }
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Level { menu, row }) = self.level() else { return };
        let (menu, row) = (menu.clone(), *row);
        let modifiers = event.keystroke.modifiers;
        if modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let to = match event.keystroke.key.as_str() {
            "down" => menu.step(row, true),
            "up" => menu.step(row, false),
            "tab" => menu.step(row, !modifiers.shift),
            "home" => menu.step(None, true),
            "end" => menu.step(None, false),
            "escape" => {
                self.close(window, cx);
                None
            }
            "left" | "backspace" => {
                self.back(cx);
                None
            }
            "right" => {
                if let Some(row) = row.filter(|row| matches!(menu.act(*row), Some(Act::Open(_)))) {
                    self.pick(row, true, window, cx);
                }
                None
            }
            "enter" | "space" => {
                if let Some(row) = row {
                    self.pick(row, true, window, cx);
                }
                None
            }
            _ => return,
        };
        // The window's own keys (Space, Shift with the arrows) wait until the menu is gone.
        cx.stop_propagation();
        if let Some(row) = to {
            self.select(Some(row), cx);
            self.scroll.scroll_to_item(row + usize::from(menu.head.is_some()));
        }
    }

    fn row(&self, index: usize, row: &Row, is_on: bool, t: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let Row::Item(item) = row else {
            // A whole pixel: a shorter one is lost between two where the scale rounds it away.
            let (line, room) = (px(1.0), css(LINE));
            return div().flex_none().mx(tw(1.5)).my((room - line) / 2.0).h(line).bg(t.glass_border).into_any_element();
        };
        let (ink, icon_ink) = if item.is_danger { (t.danger, t.danger) } else { (t.ink, t.ink_dim) };
        let name = format!("menu: {}", item.label);
        let menus = cx.weak_entity();
        let on_drag = match &item.act {
            Act::Drag(on_drag) => Some(on_drag.clone()),
            _ => None,
        };
        div()
            .id(index)
            .debug_selector(|| name)
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .h(css(ROW))
            .px(tw(2.5))
            .rounded(css(6.0))
            .cursor_pointer()
            .when(is_on, |d| d.bg(t.glass_hover))
            // Every item keeps the icon's place, so the labels line up when some have none.
            .child(
                div()
                    .flex_none()
                    .size(css(18.0))
                    .children(item.icon.map(|name| icon(name, 18.0, item.is_filled, icon_ink))),
            )
            .child(
                label(item.label.clone(), 13.5, 18.0, 400.0)
                    .min_w_0()
                    .text_color(ink)
                    .overflow_hidden()
                    .text_ellipsis(),
            )
            .when(matches!(item.act, Act::Open(_)), |d| {
                d.child(div().ml_auto().child(icon("chevron_right", 18.0, false, t.ink_dim)))
            })
            .on_mouse_move(cx.listener(move |menus, _, _, cx| menus.select(Some(index), cx)))
            .on_click(cx.listener(move |menus, event: &ClickEvent, window, cx| {
                menus.pick(index, event.is_keyboard(), window, cx);
            }))
            .when_some(on_drag, |d, on_drag| {
                d.cursor_grab().on_drag(Handle, move |_, _, window, cx| {
                    let (menus, on_drag) = (menus.clone(), on_drag.clone());
                    // The drag itself goes on from here as Windows's own.
                    window.defer(cx, move |window, cx| {
                        let _ = menus.update(cx, |menus, cx| menus.close(window, cx));
                        on_drag(window, cx);
                    });
                    cx.new(|_| Handle)
                })
            })
            .into_any_element()
    }

    fn head(head: &MenuHead, t: &Tokens) -> Div {
        let line = |words: SharedString, size: f32, height: f32, weight: f32, ink: Rgba| {
            text(words, size, height, weight, ink).min_w_0().overflow_hidden().text_ellipsis()
        };
        let second = head.second.clone().filter(|second| !second.is_empty());
        let under = div()
            .flex()
            .gap(tw(1.5))
            .child(line(head.subtitle.clone(), 12.0, 16.0, 400.0, t.ink_dim))
            .when_some(second, |d, second| {
                d.child(text("·", 12.0, 16.0, 400.0, t.ink_dim)).child(line(second, 12.0, 16.0, 400.0, t.ink_dim))
            });
        div()
            .flex_none()
            .mb(tw(1.0))
            .max_w(css(320.0))
            .flex()
            .items_center()
            .gap(tw(2.5))
            .border_b(css(1.0))
            .border_color(t.glass_border)
            .px(tw(2.0))
            .pb(tw(2.0))
            .pt(tw(1.5))
            .children(head.picture.clone().map(|picture| {
                let corner = if head.is_round { tw(4.5) } else { css(6.0) };
                img(picture).flex_none().size(tw(9.0)).rounded(corner).object_fit(ObjectFit::Cover)
            }))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(line(head.title.clone(), 13.5, 18.0, 500.0, t.ink))
                    .child(under),
            )
    }
}

/// An item that is being dragged, which nothing is drawn for.
struct Handle;

impl Render for Handle {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

/// Where a menu of this height goes: the corner that holds it, and that corner's height. It opens
/// down, or up when there is no room under `at`, or from under the title bar when there is none
/// above it either.
fn place(at: Pixels, height: Pixels, window: Pixels) -> (Anchor, Pixels) {
    if at + height <= window {
        (Anchor::TopLeft, at)
    } else if at - height > css(TOP) {
        (Anchor::BottomLeft, at)
    } else {
        (Anchor::TopLeft, css(TOP).min(window - height).max(px(0.0)))
    }
}

impl Render for Menus {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = self.list(window, cx);
        let effect = GroupEffect { origin: self.corner, ..scaled(CLEAR, 0.96) };
        let (comes, goes) = (Timing::new(ms(140), Curve::Out), Timing::new(ms(90), Curve::Out));
        let motion = Passage { from: effect, comes, to: effect, goes };
        let (place, list) = match list {
            Some((place, list)) => (place, Some(("menu", list))),
            None => (anchored(), None),
        };
        div().absolute().top_0().left_0().child(place.child(passing("menu-place", list, motion)))
    }
}

impl Menus {
    /// The menu of the level that is open, and where it goes.
    fn list(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<(Anchored, impl IntoElement + use<>)> {
        let t = cx.global::<Tokens>().clone();
        let this_window = window.window_handle().window_id();
        let open = self.open.as_ref().filter(|open| open.window == this_window)?;
        let Level { menu, row } = open.levels.last()?;
        let (menu, on, at, depth) = (menu.clone(), *row, open.at, open.levels.len());
        let viewport = window.viewport_size();
        let most = viewport.height - css(48.0);
        let (anchor, y) = place(at.y, menu.height().min(most), viewport.height);
        // How wide it is, and so whether it goes left of the mouse, is known once it has been laid out.
        let shown = self.scroll.bounds();
        let is_left = !shown.size.width.is_zero() && shown.left() + px(1.0) < at.x;
        let is_up = at.y + menu.height().min(most) > viewport.height;
        self.corner = point(f32::from(u8::from(is_left)), f32::from(u8::from(is_up)));

        let rows: Vec<AnyElement> =
            menu.rows.iter().enumerate().map(|(i, row)| self.row(i, row, on == Some(i), &t, cx)).collect();
        let list = div()
            // Another level is another list: its items are not the ones that were under the mouse.
            .id(("menu", depth))
            .debug_selector(|| "menu".into())
            .occlude()
            .track_focus(&self.focus)
            .track_scroll(&self.scroll)
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .min_w(css(232.0))
            .max_w(css(352.0))
            .max_h(most)
            .rounded(css(10.0))
            .border(css(BORDER))
            .border_color(t.glass_border)
            .bg(t.glass)
            .backdrop_blur(css(26.0))
            .backdrop_saturate(1.7)
            .p(css(PADDING))
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)])
            .on_key_down(cx.listener(Self::on_key))
            .on_hover(cx.listener(|menus, is_over: &bool, _, cx| {
                if !is_over {
                    menus.select(None, cx);
                }
            }))
            .on_mouse_down_out(cx.listener(|menus, _, window, cx| menus.close(window, cx)))
            .children(menu.head.as_ref().map(|head| Self::head(head, &t)))
            .children(rows);
        Some((anchored().anchor(anchor).position(point(at.x, y)), list))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    // Not all of `gpui_kit`: its own `test` would stand for the one inside `gpui_kit::test`.
    use gpui_kit::{
        Anchor, Context, Entity, IntoElement, Modifiers, ParentElement, Render, Styled, TestAppContext,
        VisualTestContext, Window, div, point, px, size,
    };

    use super::{Menu, MenuItem, Menus, place};
    use crate::css::css;
    use crate::theme::Tokens;
    use crate::words::Words;

    struct Page(Entity<Menus>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(self.0.clone())
        }
    }

    type Picked = Rc<RefCell<Vec<&'static str>>>;

    fn stand(cx: &mut TestAppContext) -> (Entity<Menus>, Picked, &mut VisualTestContext) {
        cx.set_global(Tokens::dark());
        cx.set_global(Words::saved(Some("en")));
        let menus = cx.update(Menus::of_app);
        let (_, cx) = cx.add_window_view(|_, _| Page(menus.clone()));
        cx.simulate_resize(size(px(800.0), px(600.0)));
        let picked = Picked::default();
        let item = |name: &'static str| {
            let picked = picked.clone();
            MenuItem::new(name, move |_, _| picked.borrow_mut().push(name))
        };
        let inner = Menu::new().item(item("slow")).item(item("fast"));
        let menu = Menu::new().item(item("play")).line().item(MenuItem::submenu("sound", inner)).item(item("delete"));
        cx.update(|window, cx| Menus::show(menu, point(px(100.0), px(100.0)), window, cx));
        cx.run_until_parked();
        (menus, picked, cx)
    }

    fn labels(menus: &Entity<Menus>, cx: &mut VisualTestContext) -> Vec<String> {
        menus.read_with(cx, |menus, _| menus.labels().iter().map(ToString::to_string).collect())
    }

    #[gpui_kit::test]
    fn the_keys_walk_it_and_a_submenu_leads_back(cx: &mut TestAppContext) {
        let (menus, picked, cx) = stand(cx);
        // Over the line, into the submenu and out of it, then in again.
        cx.simulate_keystrokes("down down right");
        assert_eq!(labels(&menus, cx), ["Back", "slow", "fast"]);
        cx.simulate_keystrokes("left");
        assert_eq!(labels(&menus, cx), ["play", "sound", "delete"]);
        cx.simulate_keystrokes("enter down enter");
        assert_eq!(*picked.borrow(), ["fast"]);
        assert!(labels(&menus, cx).is_empty());
    }

    #[gpui_kit::test]
    fn up_from_nowhere_is_the_last_one_and_escape_leaves(cx: &mut TestAppContext) {
        let (menus, picked, cx) = stand(cx);
        cx.simulate_keystrokes("up space");
        assert_eq!(*picked.borrow(), ["delete"]);
        let (menus_again, picked, cx) = (menus, picked, cx);
        let menu = Menu::new().item(MenuItem::new("one", |_, _| ()));
        cx.update(|window, cx| Menus::show(menu, point(px(0.0), px(0.0)), window, cx));
        cx.simulate_keystrokes("escape");
        assert!(labels(&menus_again, cx).is_empty());
        assert_eq!(picked.borrow().len(), 1);
        cx.update(|window, cx| assert!(window.focused(cx).is_none()));
    }

    #[gpui_kit::test]
    fn the_mouse_picks_and_a_press_outside_closes(cx: &mut TestAppContext) {
        let (menus, picked, cx) = stand(cx);
        let sound = cx.debug_bounds("menu: sound").unwrap().center();
        cx.simulate_click(sound, Modifiers::default());
        let slow = cx.debug_bounds("menu: slow").unwrap().center();
        cx.simulate_click(slow, Modifiers::default());
        assert_eq!(*picked.borrow(), ["slow"]);

        let menu = Menu::new().item(MenuItem::new("one", |_, _| ()));
        cx.update(|window, cx| Menus::show(menu, point(px(100.0), px(100.0)), window, cx));
        cx.run_until_parked();
        assert_eq!(labels(&menus, cx), ["one"]);
        cx.simulate_click(point(px(700.0), px(500.0)), Modifiers::default());
        assert!(labels(&menus, cx).is_empty());
    }

    #[gpui_kit::test]
    fn it_opens_where_there_is_room(_: &mut TestAppContext) {
        let top = css(40.0);
        assert_eq!(place(px(100.0), px(300.0), px(900.0)), (Anchor::TopLeft, px(100.0)));
        assert_eq!(place(px(800.0), px(300.0), px(900.0)), (Anchor::BottomLeft, px(800.0)));
        assert_eq!(place(px(400.0), px(600.0), px(900.0)), (Anchor::TopLeft, top));
    }
}
