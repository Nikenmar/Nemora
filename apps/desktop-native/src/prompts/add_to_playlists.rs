//! `SongsPage/AddSongsToPlaylistsPrompt.tsx`: the playlists the songs go to.

use std::collections::HashSet;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_i18n::{Options, Value};
use nemora_shell::native::Native;
use nemora_shell::{Host, commands};

use super::confirm::buttons;
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts, Tip};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Variant, scrollbar, text};
use crate::shelf;
use crate::theme::Tokens;
use crate::things::{self, Thing};
use crate::words::Words;

/// The corners of a card.
const PANEL: f32 = 12.0;
/// The least width of a card, and the room between two.
const LEAST: f32 = 150.0;
const GAP: f32 = 8.0;
/// What of the dialog's height its frame, the title and the buttons take.
const AROUND: f32 = 250.0;

/// The dialog for these songs.
pub fn open(songs: Vec<String>, parts: &Parts, window: &mut Window, cx: &mut App) {
    let shelf = parts.shelf.clone();
    let view = cx.new(|cx| {
        let mut prompt = AddToPlaylists {
            songs,
            playlists: Vec::new(),
            chosen: HashSet::new(),
            is_under_way: false,
            parts: parts.clone(),
            scroll: ScrollHandle::new(),
            _reading: Task::ready(()),
        };
        // A song alone shows where it is by now.
        let alone = Some(&prompt.songs).filter(|songs| songs.len() == 1).map(|songs| songs[0].clone());
        prompt._reading = shelf::ask(
            &mut prompt,
            &shelf,
            cx,
            move |reader| things::made_by_user(reader, alone.as_deref()),
            |prompt, read, cx| {
                match read {
                    Ok(read) => (prompt.playlists, prompt.chosen) = read,
                    Err(error) => log::warn!("the playlists to add to: {error}"),
                }
                cx.notify();
            },
        );
        prompt
    });
    Prompts::show(Prompt::new(move |_, _| view.clone()), window, cx);
}

/// Adds the songs to one playlist and says so.
pub fn add(songs: Vec<String>, playlist: String, parts: &Parts, cx: &mut App) {
    let count = songs.len();
    let add = move |host: &Native| commands::playlist_add_songs(host.clone(), host.app(), playlist, songs);
    parts.work("add songs to a playlist", cx, add, move |added, parts, cx| {
        let said = told(count, usize::from(added.is_ok()), usize::from(added.is_err()), cx.global::<Words>());
        parts.tell(said, cx);
    });
}

/// What came of adding `songs` songs to so many playlists.
fn told(songs: usize, added: usize, failed: usize, words: &Words) -> Notice {
    let say = |key: &str, counts: &[(&'static str, usize)]| {
        let options = counts.iter().fold(Options::new(), |options, (name, count)| match *name {
            "count" => options.count(*count as f64),
            name => options.with(name, Value::Number(*count as f64)),
        });
        words.with(&format!("addSongsToPlaylistsPrompt.{key}"), &options)
    };
    let seven = std::time::Duration::from_secs(7);
    let mut told = match (added, failed) {
        (added, 0) => {
            let said = say("songsAddedToPlaylists", &[("count", songs), ("playlistCount", added)]);
            return notice("songAddedtoPlaylists", said).icon("playlist_add");
        }
        (0, failed) => Notice::new("songAddedtoPlaylistsFailed", say("addFailed", &[("count", failed)])).icon("error"),
        (added, failed) => {
            let said = say("partialAddFailure", &[("succeededCount", added), ("failedCount", failed)]);
            Notice::new("songAddedtoPlaylistsPartial", said).icon("warning")
        }
    };
    told.duration = Some(seven);
    told
}

struct AddToPlaylists {
    songs: Vec<String>,
    playlists: Vec<Thing>,
    chosen: HashSet<String>,
    is_under_way: bool,
    parts: Parts,
    scroll: ScrollHandle,
    _reading: Task<()>,
}

impl AddToPlaylists {
    fn toggle(&mut self, id: &str, cx: &mut Context<Self>) {
        if self.is_under_way {
            return;
        }
        if !self.chosen.remove(id) {
            self.chosen.insert(id.to_owned());
        }
        cx.notify();
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_under_way {
            return;
        }
        if self.chosen.is_empty() {
            return Prompts::dismiss(window, cx);
        }
        let (songs, count) = (self.songs.clone(), self.songs.len());
        let chosen: Vec<String> =
            self.playlists.iter().map(|list| list.id.to_string()).filter(|id| self.chosen.contains(id)).collect();
        let total = chosen.len();
        let add = move |host: &Native| {
            let is_left = |id: &String| {
                let added = commands::playlist_add_songs(host.clone(), host.app(), id.clone(), songs.clone());
                added.inspect_err(|error| log::warn!("add songs to {id}: {error}")).is_err()
            };
            Ok(chosen.into_iter().filter(is_left).collect::<HashSet<_>>())
        };
        self.is_under_way = true;
        cx.notify();
        let (prompt, window) = (cx.weak_entity(), window.window_handle());
        self.parts.work("add songs to playlists", cx, add, move |left, parts, cx| {
            let left = left.unwrap_or_default();
            parts.tell(told(count, total - left.len(), left.len(), cx.global::<Words>()), cx);
            let is_done = left.is_empty();
            // Those that failed stay chosen, to be tried again.
            let is_there = prompt.update(cx, |prompt, cx| {
                (prompt.is_under_way, prompt.chosen) = (false, left);
                cx.notify();
            });
            if is_done && is_there.is_ok() {
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
            }
        });
    }

    fn card(
        &self,
        at: usize,
        list: &Thing,
        width: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let t = cx.global::<Tokens>().clone();
        let is_chosen = self.chosen.contains(list.id.as_ref());
        let id = ElementId::from(("to-playlist", at));
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(-2.0, Some(PANEL), 0.0, window, cx));
        let toggle = |id: SharedString| cx.listener(move |prompt, _: &ClickEvent, _, cx| prompt.toggle(&id, cx));
        let check = {
            let (prompt, id) = (cx.weak_entity(), list.id.clone());
            Checkbox::new(("to-playlist-check", at), is_chosen).on_change(move |_, _, cx| {
                cx.stop_propagation();
                let _ = prompt.update(cx, |prompt, cx| prompt.toggle(&id, cx));
            })
        };
        let cover = self.parts.covers.picture(list.cover.as_deref(), list.stock, css(8.0));
        let (ink, hover) = (if is_chosen { t.ink } else { t.ink_dim }, t.surface_2);
        let count = cx.global::<Words>().count("common.songWithCount", list.song_count);
        div()
            .id(id)
            .debug_selector(|| format!("to-playlist-{at}"))
            .relative()
            .flex_none()
            .w(width)
            .p(tw(2.5))
            .flex()
            .flex_col()
            .gap(tw(2.0))
            .rounded(css(PANEL))
            .cursor_pointer()
            .map(|d| if is_chosen { d.bg(t.accent_soft) } else { d.hover(move |s| s.bg(hover)) })
            .track_focus(&focus.handle)
            .on_click(toggle(list.id.clone()))
            .child(
                div()
                    .relative()
                    .size(width - tw(2.5) * 2.0)
                    .child(cover)
                    // Over a bright cover an empty box alone is not seen.
                    .child(
                        div()
                            .absolute()
                            .bottom(tw(2.0))
                            .right(tw(2.0))
                            .rounded(css(5.0))
                            .bg(Rgba { a: 0.75, ..t.surface_1 })
                            .child(check),
                    ),
            )
            .child(
                div()
                    .min_w_0()
                    .child(
                        cut(text(list.title.clone(), 13.5, 18.0, 500.0, t.ink))
                            .child(Tip::of_cut_text(("to-playlist-tip", at), list.title.clone())),
                    )
                    .child(text(count, 12.0, 16.0, 400.0, ink).mt(tw(0.5))),
            )
            .children(ring)
    }
}

impl Render for AddToPlaylists {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let playlists = self.playlists.clone();
        // The cards share the whole width, less the scrollbar's.
        let (room, gap) = (Prompt::room(window) - px(scrollbar::ROOM), css(GAP));
        let columns = ((room + gap) / (css(LEAST) + gap)).floor().max(1.0);
        let width = ((room - gap * (columns - 1.0)) / columns).floor();
        let cards: Vec<_> =
            playlists.iter().enumerate().map(|(at, list)| self.card(at, list, width, window, cx)).collect();
        let tallest = (window.viewport_size().height * 0.86 - css(AROUND)).max(css(LEAST));
        let list = div()
            .id("to-playlists")
            .debug_selector(|| "to-playlists".into())
            .max_h(tallest)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_wrap()
            .gap(gap)
            .children(cards);
        let bar = scrollbar::scrollbar("to-playlists-scrollbar", &self.scroll, cx);
        let title = words.count("addSongsToPlaylistsPrompt.selectPlaylistsToAdd", self.songs.len());
        let about = (self.songs.len() > 1).then(|| {
            let said = words.t("addSongsToPlaylistsPrompt.duplicationNotice");
            text(said, 13.5, 18.0, 400.0, t.ink_dim).mb(tw(4.0)).whitespace_normal()
        });
        let chosen = words.count("common.selectionWithCount", self.chosen.len());
        div()
            .w_full()
            .flex()
            .flex_col()
            .child(text(title, 20.0, 26.0, 600.0, t.ink).mt(tw(1.0)).mb(tw(4.0)).pr(tw(4.0)).whitespace_normal())
            .children(about)
            .when(!playlists.is_empty(), |d| d.child(div().relative().child(list).child(bar)))
            .child(
                buttons()
                    .mt(tw(5.0))
                    .pr(px(scrollbar::ROOM))
                    .child(text(chosen, 13.5, 18.0, 400.0, t.echo).mr(tw(8.0)))
                    .child(
                        Button::new("to-playlists-cancel")
                            .label(words.t("common.cancel"))
                            .icon("close")
                            .disabled(self.is_under_way)
                            .on_click(|_, window, cx| Prompts::dismiss(window, cx)),
                    )
                    .child(
                        Button::new("to-playlists-add")
                            .label(words.t("song.addToPlaylists"))
                            .icon("playlist_add")
                            .variant(Variant::Primary)
                            .sides(24.0)
                            .disabled(self.is_under_way)
                            .on_click(cx.listener(|prompt, _, window, cx| prompt.save(window, cx))),
                    ),
            )
    }
}
