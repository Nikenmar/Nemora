//! `TierlistsPage/TierSuggestionsPrompt.tsx`: the songs whose duels put them a tier away from where
//! they stand. A song moves only when the user says so, and a suggestion sent away does not return.

use std::collections::HashMap;

use gpui_kit::*;
use nemora_core::suggest::{self, TierSuggestion};
use nemora_i18n::{Options, Value};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands, duels};

use super::confirm::title;
use crate::css::{css, tw};
use crate::layers::{Prompt, Tip};
use crate::parts::Parts;
use crate::primitives::blocks::skeleton;
use crate::primitives::link::cut;
use crate::primitives::{Button, EmptyState, Pulse, Variant, scrollbar, text};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

pub fn prompt(parts: &Parts, cx: &mut App) -> Prompt {
    let shelf = parts.shelf.clone();
    let view = cx.new(|cx| {
        let mut prompt = TierSuggestions {
            rows: None,
            scroll: ScrollHandle::new(),
            parts: parts.clone(),
            _reading: Task::ready(()),
        };
        prompt._reading = shelf::ask(
            &mut prompt,
            &shelf,
            cx,
            |reader| {
                let found = reader.db(suggest::tier_suggestions)?;
                let songs: Vec<String> = found.iter().map(|one| one.song_id.clone()).collect();
                let rows = reader.db(|db| commands::rows_for(db, &songs))?;
                let titles: HashMap<String, String> = rows.into_iter().map(|row| (row.song_id, row.title)).collect();
                let title = |one: &TierSuggestion| titles.get(&one.song_id).unwrap_or(&one.song_id).clone();
                Ok(found.into_iter().map(|one| (SharedString::from(title(&one)), one)).collect())
            },
            |prompt, rows, cx| {
                prompt.rows = Some(rows.unwrap_or_else(|error| {
                    log::warn!("the tier suggestions: {error}");
                    Vec::new()
                }));
                cx.notify();
            },
        );
        prompt
    });
    Prompt::new(move |_, _| view.clone()).width(640.0)
}

struct TierSuggestions {
    /// The songs' titles with what their duels say; none until it is read.
    rows: Option<Vec<(SharedString, TierSuggestion)>>,
    scroll: ScrollHandle,
    parts: Parts,
    _reading: Task<()>,
}

impl TierSuggestions {
    /// Moves the song, or never offers this again; the line goes once it is done.
    fn settle(&self, at: usize, is_taken: bool, cx: &mut Context<Self>) {
        let Some((_, one)) = self.rows.as_ref().and_then(|rows| rows.get(at)) else { return };
        let (list, song, to) = (one.tierlist_id.clone(), one.song_id.clone(), one.to);
        let (done_list, done_song) = (list.clone(), song.clone());
        let settle = move |host: &Native| {
            if is_taken {
                duels::tier_suggestion_apply(host.clone(), host.app(), list, song, to).map(|_| ())
            } else {
                duels::tier_suggestion_dismiss(host.app(), list, song, to)
            }
        };
        let prompt = cx.weak_entity();
        self.parts.work("settle a tier suggestion", cx, settle, move |settled, _, cx| {
            if settled.is_err() {
                return;
            }
            let _ = prompt.update(cx, |prompt, cx| {
                if let Some(rows) = &mut prompt.rows {
                    rows.retain(|(_, one)| one.tierlist_id != done_list || one.song_id != done_song);
                }
                cx.notify();
            });
        });
    }

    fn row(&self, at: usize, title: &SharedString, one: &TierSuggestion, cx: &mut Context<Self>) -> Stateful<Div> {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        let options = Options::new()
            .text("tierlist", &one.tierlist)
            .text("from", &one.from_name)
            .text("to", &one.to_name)
            .with("games", Value::Number(one.games as f64));
        let key = if one.to < one.from { "tierSuggestions.up" } else { "tierSuggestions.down" };
        let why = words.with(key, &options);
        let line =
            |id: &'static str, words: SharedString, line: Div| cut(line).child(Tip::of_cut_text((id, at), words));
        let said = div()
            .flex_1()
            .min_w_0()
            .child(line("tier-move-title", title.clone(), text(title.clone(), 13.5, 18.0, 500.0, t.ink)))
            .child(line("tier-move-why", why.clone(), text(why.clone(), 12.0, 16.0, 400.0, t.ink_dim)));
        let apply = words.with("tierSuggestions.apply", &Options::new().text("to", &one.to_name));
        let apply = Button::new(("tier-move", at))
            .label(apply)
            .label_size(14.0)
            .variant(Variant::Primary)
            .on_click(cx.listener(move |prompt, _, _, cx| prompt.settle(at, true, cx)));
        let dismiss = Button::new(("tier-stay", at))
            .icon("close")
            .tooltip(words.t("tierSuggestions.dismiss"))
            .on_click(cx.listener(move |prompt, _, _, cx| prompt.settle(at, false, cx)));
        div()
            .id(ElementId::Name(format!("tier-move-{}-{}", one.tierlist_id, one.song_id).into()))
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .px(tw(3.0))
            .py(tw(2.0))
            .rounded(css(8.0))
            .bg(t.surface_2)
            .child(said)
            .child(apply)
            .child(dismiss)
    }
}

impl Render for TierSuggestions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let about = text(words.t("tierSuggestions.description"), 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal();
        let content =
            div().w_full().child(title(words.t("tierSuggestions.title"), &t).mb(tw(2.0))).child(about.mb(tw(5.0)));
        let Some(rows) = self.rows.take() else {
            return content.child(skeleton(&t, Pulse::slow(window, cx)).h(tw(24.0)).w_full().rounded(css(12.0)));
        };
        if rows.is_empty() {
            self.rows = Some(rows);
            let empty = EmptyState::new("check_circle", words.t("tierSuggestions.none"));
            return content.child(div().py(tw(6.0)).child(empty));
        }
        let lines: Vec<_> = rows.iter().enumerate().map(|(at, (title, one))| self.row(at, title, one, cx)).collect();
        self.rows = Some(rows);
        let is_long = self.scroll.max_offset().y >= scrollbar::LEAST;
        let list = div()
            .id("tier-moves")
            .max_h(window.viewport_size().height * 0.6)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .gap(tw(2.0))
            .pr(tw(1.0) + if is_long { px(scrollbar::ROOM) } else { px(0.0) })
            .children(lines);
        let bar = scrollbar::scrollbar("tier-moves-scrollbar", &self.scroll, cx);
        content.child(div().relative().child(list).child(bar))
    }
}
