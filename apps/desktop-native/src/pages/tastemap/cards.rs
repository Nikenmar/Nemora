//! The cards over the map: what the songs picked add up to and what can be done with them, the song
//! under the mouse and why it is where it is, and the way across the map.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::*;
use nemora_core::tastemap::{LINK_ARTIST, LINK_SESSION};
use nemora_core::time::parse_day;
use nemora_i18n::Options;
use nemora_shell::clock::local_day;

use super::chart::Sum;
use super::frame::{faded, name_and_more};
use super::{TasteMapPage, paint};
use crate::css::{css, css_line, tw};
use crate::layers::shadow_float;
use crate::primitives::button::Variant;
use crate::primitives::link::cut;
use crate::primitives::{Button, TextField, glyph, icon, tabular, text};
use crate::theme::Tokens;
use crate::words::Words;

/// Half the width of the card of a song, with what is left beside it.
const HALF: f32 = 128.0;
const BESIDE: f32 = 8.0;
/// What the card of a song needs below it; without that it goes above.
const BELOW: f32 = 150.0;
const FROM_SONG: f32 = 16.0;

fn small(words: impl Into<SharedString>, ink: Rgba) -> Div {
    text(words, 12.0, 16.0, 400.0, ink)
}

/// Small words that go on to the next line.
fn lines(words: impl Into<SharedString>, ink: Rgba) -> Div {
    small(words, ink).w_full().whitespace_normal()
}

/// "Last heard" with the day by its name or by how long ago it was.
fn last_heard(day: Option<i64>, words: &Words) -> String {
    let today = parse_day(&local_day()).unwrap_or(0);
    let when = match day.map(|day| today - day) {
        None => words.t("tasteMap.never"),
        Some(..=0) => words.t("tasteMap.today"),
        Some(days) => words.count("tasteMap.daysAgo", days as usize),
    };
    format!("{} {when}", words.t("tasteMap.lastHeard"))
}

impl TasteMapPage {
    pub(super) fn picked_count(&self, words: &Words) -> SharedString {
        let count = self.sum.as_ref().map_or(0, |sum| sum.songs.len());
        words.with("tasteMap.selection", &Options::new().count(count as f64))
    }

    /// The name of the island that is picked or under the mouse.
    pub(super) fn picked_name(&self, words: &Words) -> Option<SharedString> {
        self.names(words).get(self.sum.as_ref()?.island?).cloned()
    }

    pub(super) fn cards(
        &mut self,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let mut cards = Vec::new();
        if let Some(song) = self.hovered.filter(|_| !self.is_dragged()) {
            cards.extend(self.song_card(song, t, words).map(IntoElement::into_any_element));
        }
        if let Some(sum) = self.sum.clone() {
            cards.push(self.sum_card(&sum, t, words, window, cx).into_any_element());
        }
        if let Some(from) = self.journey_from {
            cards.extend(self.journey_bar(from, t, words, cx).map(IntoElement::into_any_element));
        }
        cards
    }

    /// `pointer-events-none w-64 -translate-x-1/2 rounded-lg bg-surface-3 px-3 py-2 text-small`.
    fn song_card(&self, song: usize, t: &Tokens, words: &Words) -> Option<Div> {
        let chart = self.chart()?;
        let (found, at) = (&chart.songs[song], self.camera.on_screen(chart.dots[song].at));
        let (x, y) = (at.x as f32, at.y as f32);
        let (wide, high) = (self.view.width as f32, self.view.height as f32);
        let middle = x.min(wide - HALF - BESIDE).max(HALF + BESIDE);
        let plays = words.count("tasteMap.plays", found.plays.max(0) as usize).to_string();
        let more = [found.tier.clone(), Some(plays), Some(last_heard(found.last_day, words))];
        let more: Vec<String> = more.into_iter().flatten().filter(|part| !part.is_empty()).collect();
        let why = found.neighbours.iter().zip(&found.link_kinds).take(3).map(|(near, kinds)| {
            let title = chart.by_id.get(near).map_or(near, |near| &chart.songs[*near].title);
            let kind = words.t(match paint::strongest(*kinds) {
                LINK_SESSION => "tasteMap.linkSession",
                LINK_ARTIST => "tasteMap.linkArtist",
                _ => "tasteMap.linkTier",
            });
            name_and_more(title, 400.0, &format!(" · {kind}"), t)
        });
        let why: Vec<Div> = why.collect();
        let reasons = (!why.is_empty()).then(|| {
            let line = div().mt(tw(1.5)).pt(tw(1.5)).border_t(css(1.0)).border_color(t.line);
            line.child(small(words.t("tasteMap.whyHere"), t.ink_dim)).children(why)
        });
        let card = div()
            .debug_selector(|| "taste-map-song".into())
            .absolute()
            .left(css(middle - HALF))
            .w(css(HALF * 2.0))
            .rounded(css(8.0))
            .bg(t.surface_3)
            .px(tw(3.0))
            .py(tw(2.0))
            .shadow(vec![shadow_float(t)])
            .child(cut(text(found.title.clone(), 12.0, 16.0, 500.0, t.ink)))
            .children(found.artist.clone().map(|artist| cut(small(artist, t.ink_dim))))
            .child(lines(more.join(" · "), t.ink_dim).mt(tw(1.0)))
            .children(reasons);
        let is_above = y + FROM_SONG > high - BELOW;
        Some(if is_above { card.bottom(css(high - y + FROM_SONG)) } else { card.top(css(y + FROM_SONG)) })
    }

    /// `left-3 top-3 w-72 rounded-lg bg-surface-3/95 px-4 py-3 text-small`.
    fn sum_card(
        &mut self,
        sum: &Sum,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let digits = if sum.hours < 10.0 { 1 } else { 0 };
        let hours = Options::new().text("hours", format!("{:.digits$}", sum.hours));
        let about = [
            words.count("tasteMap.songsCount", sum.songs.len()).to_string(),
            words.with("tasteMap.hours", &hours).to_string(),
            last_heard(sum.last_day, words),
        ];
        let share = |key: &str, share: f64| {
            let value = tabular(small(format!("{:.1} %", share * 100.0), t.ink));
            div().flex().justify_between().child(small(words.t(key), t.ink)).child(value)
        };
        let verdict = if sum.of_shuffle > sum.of_library * 1.15 {
            "tasteMap.shareMore"
        } else if sum.of_shuffle < sum.of_library * 0.85 {
            "tasteMap.shareLess"
        } else {
            "tasteMap.shareEven"
        };
        let artists: Vec<String> = sum.artists.iter().map(|(artist, count)| format!("{artist} ({count})")).collect();
        let tiers: Vec<String> = sum.tiers.iter().map(|(tier, count)| format!("{tier} {count}")).collect();
        let card = div()
            .id("taste-map-sum")
            .debug_selector(|| "taste-map-sum".into())
            .occlude()
            .cursor_default()
            .absolute()
            .left(tw(3.0))
            .top(tw(3.0))
            .w(tw(72.0))
            .rounded(css(8.0))
            .bg(faded(t.surface_3, 0.95))
            .px(tw(4.0))
            .py(tw(3.0))
            .shadow(vec![shadow_float(t)])
            .child(self.sum_head(sum, t, words, window, cx))
            .child(lines(about.join(" · "), t.ink_dim).mt(tw(1.0)))
            .child(share("tasteMap.libraryShare", sum.of_library).mt(tw(2.0)))
            .child(share("tasteMap.shuffleShare", sum.of_shuffle))
            .child(lines(words.t(verdict), t.ink_dim).mt(tw(1.0)))
            .children((!artists.is_empty()).then(|| cut(small(artists.join(", "), t.ink_dim)).mt(tw(2.0))))
            .children((!tiers.is_empty()).then(|| cut(small(tiers.join(" · "), t.ink_dim))));
        if self.picked.is_none() {
            return card;
        }
        let button = |id: &'static str, key: &str, icon: &'static str| {
            Button::new(id).label(words.t(key)).icon(icon).label_size(14.0)
        };
        let play = button("taste-map-play", "tasteMap.play", "auto_fix").variant(Variant::Primary);
        let lean = button("taste-map-lean", "tasteMap.lean", "filter_center_focus");
        let save = button("taste-map-save", "tasteMap.savePlaylist", "playlist_add");
        let clear = button("taste-map-clear", "tasteMap.clear", "close");
        let buttons = div()
            .mt(tw(3.0))
            .flex()
            .flex_wrap()
            .gap(tw(1.5))
            .child(play.on_click(cx.listener(|page, _, _, cx| page.play_picked(cx))))
            .child(lean.on_click(cx.listener(|page, _, _, cx| page.lean_to_picked(cx))))
            .child(save.on_click(cx.listener(|page, _, _, cx| page.save_picked(cx))))
            .child(clear.on_click(cx.listener(|page, _, _, cx| {
                page.unpick();
                cx.notify();
            })));
        card.child(buttons)
    }

    /// The name of what is summed up, with the way to give an island another one.
    fn sum_head(&mut self, sum: &Sum, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let head = div().flex().items_center().justify_between().gap(tw(2.0));
        if let Some(naming) = &self.naming {
            let cancel = cx.listener(|page, event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    page.naming = None;
                    window.focus(&page.focus, cx);
                    cx.stop_propagation();
                    cx.notify();
                }
            });
            let field = TextField::new("taste-map-name", naming).small();
            return head.child(div().flex_1().min_w_0().capture_key_down(cancel).child(field));
        }
        let name = self.picked_name(words).unwrap_or_else(|| self.picked_count(words));
        let head = head.child(cut(text(name, 16.0, 24.0, 600.0, t.ink)));
        let island = sum.island.filter(|_| self.picked.is_some());
        let island = island.zip(self.chart()).map(|(island, chart)| (island, chart.islands[island].clone()));
        let Some((island, named)) = island.filter(|(_, island)| !island.loose) else { return head };
        let id = ElementId::from("taste-map-rename");
        let focus = crate::primitives::focus::focus(&id, window, cx);
        let ring = focus.visible.then(|| crate::primitives::focus::outline(0.0, Some(4.0), 0.0, window, cx));
        let ink = t.ink;
        let rename = div()
            .id(id.clone())
            .debug_selector(|| "taste-map-rename".into())
            .track_focus(&focus.handle)
            .relative()
            .flex_none()
            .p(tw(1.0))
            .rounded(css(4.0))
            .cursor_pointer()
            .text_color(t.ink_dim)
            .hover(move |button| button.text_color(ink))
            .child(glyph("edit", 16.0, false))
            .child(crate::layers::Tip::new(id, words.t("tasteMap.rename")).focused(focus.visible))
            .children(ring)
            .on_click(cx.listener(move |page, _, window, cx| {
                let name = named.user_name.clone().unwrap_or_default();
                page.ask_name(island, name, window, cx);
            }));
        head.child(rename)
    }

    /// Asks what the island is to be called.
    fn ask_name(&mut self, island: usize, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let placeholder = cx.global::<Words>().t("tasteMap.renamePlaceholder");
        let field = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder).default_value(name));
        field.update(cx, |field, cx| field.focus(window, cx));
        cx.subscribe_in(&field, window, move |page: &mut Self, field, event: &InputEvent, window, cx| {
            let is_said = matches!(event, InputEvent::PressEnter { .. } | InputEvent::Blur);
            // Enter takes the field away, which blurs it.
            if !is_said || page.naming.as_ref() != Some(field) {
                return;
            }
            page.naming = None;
            if matches!(event, InputEvent::PressEnter { .. }) {
                window.focus(&page.focus, cx);
            }
            let name = field.read(cx).value().trim().to_owned();
            page.name_island(island, name, cx);
            cx.notify();
        })
        .detach();
        self.naming = Some(field);
        cx.notify();
    }

    /// `bottom-3 left-3 max-w-[60%] rounded-lg bg-surface-3/95 px-3 py-2 text-small`.
    fn journey_bar(&self, from: usize, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let title = self.chart()?.songs[from].title.clone();
        let is_there = !self.journey.is_empty();
        let said = if is_there {
            let about = Options::new().text("from", &title).count(self.journey.len() as f64);
            words.with("tasteMap.journeyReady", &about)
        } else {
            words.with("tasteMap.journeyPick", &Options::new().text("name", &title))
        };
        let play = is_there.then(|| {
            Button::new("taste-map-journey-play")
                .label(words.t("tasteMap.journeyPlay"))
                .icon("play_arrow")
                .label_size(14.0)
                .variant(Variant::Primary)
                .on_click(cx.listener(|page, _, _, cx| page.play_journey(cx)))
        });
        let close = Button::new("taste-map-journey-clear").icon("close").tooltip(words.t("tasteMap.clear"));
        let bar = div()
            .id("taste-map-journey")
            .debug_selector(|| "taste-map-journey".into())
            .occlude()
            .cursor_default()
            .absolute()
            .left(tw(3.0))
            .bottom(tw(3.0))
            .max_w(relative(0.6))
            .flex()
            .items_center()
            .gap(tw(2.0))
            .rounded(css(8.0))
            .bg(faded(t.surface_3, 0.95))
            .px(tw(3.0))
            .py(tw(2.0))
            .line_height(css_line(16.0))
            .shadow(vec![shadow_float(t)])
            .child(icon("route", 16.0, false, t.ink))
            .child(cut(small(said, t.ink)))
            .children(play)
            .child(close.on_click(cx.listener(|page, _, _, cx| page.forget_journey(cx))));
        Some(bar)
    }
}
