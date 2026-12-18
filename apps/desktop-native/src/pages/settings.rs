//! `SettingsPage.tsx`: every setting in one long page, and the list of its sections beside it. The
//! sections that keep a state of their own are views; the others are drawn from what is saved.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

mod about;
mod agents;
mod appearance;
mod equalizer;
mod headphones;
mod jobs;
mod playback;
mod saved;
mod simple;
mod storage;
mod theme_preview;

use super::PageView;
use crate::css::{css, css_line, tw};
use crate::motion::Scrolling;
use crate::parts::Parts;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Checkbox, glyph, icon, label, text, tracked};
use crate::shell::Size;
use crate::theme::Tokens;
use crate::words::Words;
use saved::{Saved, Setting};

/// The room between the top of the page and the section it was scrolled to (`scroll-mt-2`).
const SECTION_ROOM: f32 = 8.0;

/// Draws what stands under a section's title.
type Draw = fn(&Entity<Saved>, &mut Window, &mut App) -> Div;

struct Section {
    /// What opens the page at it.
    id: &'static str,
    icon: &'static str,
    title: &'static str,
    body: Draw,
}

const SECTIONS: [Section; 15] = [
    Section { id: "appearance", icon: "dark_mode", title: "settingsPage.appearance", body: appearance::body },
    Section { id: "language", icon: "translate", title: "settingsPage.language", body: simple::language },
    Section { id: "playback", icon: "slow_motion_video", title: "settingsPage.audioPlayback", body: playback::body },
    Section { id: "accounts", icon: "account_circle", title: "settingsPage.accounts", body: simple::accounts },
    Section { id: "lyrics", icon: "notes", title: "settingsPage.lyrics", body: simple::lyrics },
    Section { id: "equalizer", icon: "graphic_eq", title: "settingsPage.equalizer", body: equalizer::body },
    Section { id: "defaultPage", icon: "home", title: "settingsPage.defaultPage", body: simple::default_page },
    Section { id: "preferences", icon: "tune", title: "settingsPage.preferences", body: simple::preferences },
    Section {
        id: "accessibility",
        icon: "settings_accessibility",
        title: "settingsPage.accessibility",
        body: simple::accessibility,
    },
    Section { id: "performance", icon: "offline_bolt", title: "settingsPage.performance", body: simple::performance },
    Section {
        id: "startup",
        icon: "restart_alt",
        title: "settingsPage.startupAndWindowCustomization",
        body: simple::startup,
    },
    Section { id: "storage", icon: "hard_drive", title: "settingsPage.storage", body: storage::body },
    Section { id: "agents", icon: "smart_toy", title: "agentsSettings.title", body: agents::body },
    Section { id: "advanced", icon: "handyman", title: "settingsPage.advanced", body: simple::advanced },
    Section { id: "about", icon: "info", title: "settingsPage.about", body: about::body },
];

/// Where a section lies in what is scrolled: its top and its bottom.
type Places = Rc<RefCell<Vec<(Pixels, Pixels)>>>;

pub struct SettingsPage {
    saved: Entity<Saved>,
    /// Of every section as it was last drawn.
    places: Places,
    /// The section the page is opened at and where that has put the page. It is kept there while the
    /// sections above it are still read and grow, until the user scrolls.
    goes_to: Option<(usize, Option<Pixels>)>,
    scroll: Scroller,
    /// The way to a section asked for in the contents.
    scrolling: Scrolling,
}

impl SettingsPage {
    pub fn new(section: Option<&str>, parts: &Parts, cx: &mut Context<Self>) -> Self {
        let saved = cx.new(|cx| Saved::new(parts, cx));
        cx.observe(&saved, |_, _, cx| cx.notify()).detach();
        Self {
            saved,
            places: Rc::new(RefCell::new(vec![Default::default(); SECTIONS.len()])),
            goes_to: section.and_then(|id| Some((SECTIONS.iter().position(|section| section.id == id)?, None))),
            scroll: Scroller::steady(),
            scrolling: Scrolling::default(),
        }
    }

    /// How far down the page is with the section at its top.
    fn place_of(&self, section: usize) -> Pixels {
        let (top, _) = self.places.borrow()[section];
        (top - css(SECTION_ROOM)).clamp(px(0.0), self.scroll.handle().max_offset().y.max(px(0.0)))
    }

    fn go_to(&self, section: usize) {
        self.scroll.handle().set_offset(point(px(0.0), -self.place_of(section)));
    }

    /// Puts the page at the section it is opened at, and again when the sections above have grown.
    fn hold(&mut self, window: &mut Window) {
        let Some((section, put_at)) = self.goes_to else { return };
        let handle = self.scroll.handle().clone();
        if put_at.is_some_and(|put_at| (handle.offset().y - put_at).abs() > px(1.0)) {
            self.goes_to = None;
            return;
        }
        let is_laid_out = self.places.borrow()[section].1 > px(0.0) && handle.max_offset().y > px(0.0);
        if is_laid_out {
            self.go_to(section);
            self.goes_to = Some((section, Some(handle.offset().y)));
        }
        if put_at.is_none() {
            window.request_animation_frame();
        }
    }

    /// The first section that is seen in the upper part of the window.
    fn shown(&self, window: &Window) -> usize {
        let handle = self.scroll.handle();
        let top = -handle.offset().y;
        let end = top + window.viewport_size().height * 0.3 - handle.bounds().top();
        let places = self.places.borrow();
        places.iter().position(|(from, to)| *to > top && *from < end).unwrap_or(0)
    }

    fn section(&self, index: usize, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let section = &SECTIONS[index];
        let title = div()
            .flex()
            .items_center()
            .mb(css(8.0))
            .child(icon(section.icon, 18.0, false, t.ink_dim).mr(css(8.0)))
            .child(text(cx.global::<Words>().t(section.title), 15.0, 20.0, 600.0, t.ink));
        let (places, handle) = (self.places.clone(), self.scroll.handle().clone());
        let place = canvas(
            move |bounds, window, _| {
                let top = bounds.top() - handle.bounds().top() - handle.offset().y;
                let end = top + bounds.size.height;
                let before = std::mem::replace(&mut places.borrow_mut()[index], (top, end));
                // What is shown of the list of sections goes by these places.
                if (before.0 - top).abs() > px(0.5) || (before.1 - end).abs() > px(0.5) {
                    window.request_animation_frame();
                }
            },
            |_, _, _, _| (),
        );
        div()
            .relative()
            .rounded(css(12.0))
            .bg(t.surface_1)
            .px(css(24.0))
            .pt(css(20.0))
            .pb(css(12.0))
            .child(place.absolute().inset_0())
            .child(title)
            .child((section.body)(&self.saved, window, cx))
    }

    fn contents(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let shown = self.shown(window);
        let links: Vec<_> = SECTIONS
            .iter()
            .enumerate()
            .map(|(index, section)| {
                let is_shown = index == shown;
                let id = ElementId::from(SharedString::from(format!("to-{}", section.id)));
                let focus = focus(&id, window, cx);
                let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
                let name = id.to_string();
                let hover = t.surface_2;
                let words = label(words.t(section.title), 13.5, 18.0, if is_shown { 500.0 } else { 400.0 });
                div()
                    .id(id)
                    .debug_selector(|| name)
                    .relative()
                    .flex()
                    .items_center()
                    .gap(css(10.0))
                    .h(css(32.0))
                    .px(css(12.0))
                    .rounded_full()
                    .cursor_pointer()
                    .text_color(if is_shown { t.ink } else { t.ink_dim })
                    .when(is_shown, |d| d.bg(t.surface_2))
                    .hover(move |s| s.bg(hover))
                    .track_focus(&focus.handle)
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.goes_to = None;
                        // `scrollIntoView({ behavior: 'smooth', block: 'start' })`.
                        let to = -page.place_of(index);
                        page.scrolling.to(page.scroll.handle(), to, cx);
                        cx.notify();
                    }))
                    .child(glyph(section.icon, 18.0, false))
                    .child(cut(words))
                    .children(ring)
            })
            .collect();
        div()
            .absolute()
            .left(css(26.0))
            .top(css(20.0))
            .w(css(208.0))
            .flex()
            .flex_col()
            .gap(css(2.0))
            .child(tracked(text(words.t("settingsPage.settings"), 30.0, 34.0, 600.0, t.ink), -0.01).mb(css(16.0)))
            .children(links)
    }
}

impl PageView for SettingsPage {}

impl Render for SettingsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.hold(window);
        self.scrolling.step(self.scroll.handle(), window, cx);
        let t = cx.global::<Tokens>().clone();
        let is_narrow = Size::of(window).is_narrow();
        let sections: Vec<_> = (0..SECTIONS.len()).map(|index| self.section(index, &t, window, cx)).collect();
        let content = div()
            .flex()
            .flex_col()
            .gap(css(20.0))
            .pl(css(if is_narrow { 26.0 } else { 26.0 + 208.0 + 32.0 }))
            .pr(tw(8.0))
            .pt(css(20.0))
            .pb(css(40.0))
            .children(sections);
        div()
            .id("settings-place")
            .relative()
            .size_full()
            .on_scroll(cx.listener(|page, _, _, _| page.scrolling.stop()))
            .child(self.scroll.show("settings", content, cx))
            .when(!is_narrow, |d| d.child(self.contents(&t, window, cx)))
    }
}

/// The settings of a section one under another, with a line between them.
fn rows(t: &Tokens, rows: impl IntoIterator<Item = Div>) -> Div {
    div().flex().flex_col().children(
        rows.into_iter()
            .enumerate()
            .map(|(index, row)| row.py(tw(4.0)).when(index > 0, |row| row.border_t(px(1.0)).border_color(t.line))),
    )
}

/// Where the build with the web view keeps its log; this one keeps none of its own yet.
fn web_logs() -> Option<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")?;
    Some(PathBuf::from(local).join("com.cmrdevs.nemora").join("logs"))
}

/// What a setting does, in the section's grey words.
fn description(words: impl Into<SharedString>, t: &Tokens) -> Div {
    div().text_size(css(13.5)).line_height(css_line(18.0)).text_color(t.ink_dim).child(words.into())
}

/// The box that turns a setting on and off.
fn check(saved: &Entity<Saved>, setting: Setting, words: &str, cx: &App) -> Div {
    check_if(saved, setting, words, true, cx)
}

/// [`check`], which answers only while `is_open`.
fn check_if(saved: &Entity<Saved>, setting: Setting, words: &str, is_open: bool, cx: &App) -> Div {
    let turn = move |saved: &mut Saved, is_on, cx: &mut Context<Saved>| saved.turn(setting, is_on, cx);
    placed(checkbox(saved, setting, words, cx, turn).disabled(!is_open))
}

/// [`check`], of which more comes than the setting kept.
fn check_with(
    saved: &Entity<Saved>,
    setting: Setting,
    words: &str,
    cx: &App,
    turn: impl Fn(&mut Saved, bool, &mut Context<Saved>) + 'static,
) -> Div {
    placed(checkbox(saved, setting, words, cx, turn))
}

fn checkbox(
    saved: &Entity<Saved>,
    setting: Setting,
    words: &str,
    cx: &App,
    turn: impl Fn(&mut Saved, bool, &mut Context<Saved>) + 'static,
) -> Checkbox {
    let (words, is_on) = (cx.global::<Words>().t(words), saved.read(cx).is_on(setting));
    let saved = saved.clone();
    Checkbox::new(setting.key(), is_on)
        .label(words)
        .on_change(move |is_on, _, cx| saved.update(cx, |saved, cx| turn(saved, *is_on, cx)))
}

/// Where the box of a setting stands under its description.
fn placed(check: Checkbox) -> Div {
    div().flex().ml(tw(2.0)).mt(tw(4.0)).child(check)
}
