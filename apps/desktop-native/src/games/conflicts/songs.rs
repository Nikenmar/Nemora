//! The songs of one of the names, in a small window by the button that says how many there are.

use std::collections::HashSet;
use std::ops::Range;
use std::rc::Rc;

use gpui_kit::*;
use nemora_app::sound::song_of;

use super::Conflicts;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Tip, shadow_float};
use crate::motion::{self, CLEAR, Curve, Timing, appear, scaled};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::scrollbar::{self, scrollbar as bar};
use crate::primitives::{Button, Size, tabular, text, windowed};
use crate::selection::Kind;
use crate::shelf::Reader;
use crate::songs::{self, SongItem};
use crate::theme::Tokens;
use crate::things;
use crate::words::Words;

const WIDTH: f32 = 380.0;
const HEAD: f32 = 44.0;
const ROW: f32 = 50.0;
/// Above and below the songs.
const FRAME: f32 = 6.0;
/// As many songs are seen at once: the half says that there are more.
const MOST: f32 = 6.5;
/// With room for so many under its button it stays there: over it the name would be covered.
const ENOUGH: f32 = 4.5;
const BORDER: f32 = 1.0;
/// Between the window and its button, and between the window and the edge of Nemora's.
const GAP: f32 = 6.0;
const MARGIN: f32 = 12.0;

/// The songs under this name from A to Z, each once however many files it has, as they are counted.
pub fn of(reader: &Reader, name: String) -> Result<Vec<SongItem>, String> {
    let ids = things::songs_of(reader, Kind::Artists, &[name])?;
    let mut songs = songs::arranged(reader, &ids, "notSelected", "aToZ")?;
    let mut known = HashSet::new();
    songs.retain(|song| known.insert(song_of(&song.id).to_owned()));
    Ok(songs)
}

pub struct Songs {
    /// Which of the names has them.
    pub at: usize,
    name: SharedString,
    songs: Rc<Vec<SongItem>>,
    scroll: ScrollHandle,
}

impl Songs {
    pub fn new(at: usize, name: SharedString, songs: Vec<SongItem>) -> Self {
        Self { at, name, songs: Rc::new(songs), scroll: ScrollHandle::new() }
    }

    /// Goes through the songs by the keys. Whether this is a key for that.
    pub fn scroll(&self, key: &str) -> bool {
        let (row, page) = (css(ROW), self.scroll.bounds().size.height);
        let (offset, last) = (self.scroll.offset(), self.scroll.max_offset().y);
        let down = match key {
            "up" => -row,
            "down" => row,
            "pageup" => row - page,
            "pagedown" => page - row,
            "home" => -last,
            "end" => last,
            _ => return false,
        };
        self.scroll.set_offset(point(offset.x, (offset.y - down).clamp(-last, px(0.0))));
        true
    }

    /// The window under its button, or over it where there is no room.
    pub fn draw(
        &self,
        button: Bounds<Pixels>,
        parts: &Parts,
        window: &Window,
        cx: &mut Context<Conflicts>,
    ) -> impl IntoElement + use<> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let (viewport, spare) = (window.viewport_size(), css(GAP + MARGIN));
        let tall = |songs: f32| css(HEAD + 2.0 * (FRAME + BORDER) + ROW * songs);
        let count = self.songs.len() as f32;
        let whole = tall(count.min(MOST));
        let (below, above) = (viewport.height - button.bottom() - spare, button.top() - spare);
        let is_below = below >= tall(count.min(ENOUGH)) || below >= above;
        let height = whole.min(if is_below { below } else { above });
        let top = if is_below { button.bottom() + css(GAP) } else { button.top() - css(GAP) - height };
        let most_left = (viewport.width - css(WIDTH + MARGIN)).max(css(MARGIN));
        let left = (button.center().x - css(WIDTH) / 2.0).clamp(css(MARGIN), most_left);

        let said = words.count("common.songWithCount", self.songs.len());
        let close = Button::new("conflict-songs-close").icon("close").size(Size::Small);
        let close = close.tooltip(words.t("eloDuels.close"));
        let head = div()
            .flex_none()
            .h(css(HEAD))
            .flex()
            .items_center()
            .gap(tw(2.0))
            .pl(tw(4.0))
            .pr(tw(2.0))
            .border_b(css(1.0))
            .border_color(t.line)
            .child(cut(text(self.name.clone(), 13.5, 18.0, 600.0, t.ink)))
            .child(tabular(text(said, 12.0, 16.0, 400.0, t.ink_dim)).flex_none())
            .child(div().flex_1())
            .child(close.on_click(cx.listener(|conflicts, _, _, cx| conflicts.hide_songs(cx))));

        let is_long = count > MOST || height < whole;
        let (songs, parts) = (self.songs.clone(), parts.clone());
        let rows = windowed::rows("conflict-songs-rows", songs.len(), css(ROW), move |range, _, cx| {
            rows(&songs, range, &parts, cx.global::<Tokens>())
        });
        let list = div()
            .id("conflict-songs-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .py(css(FRAME))
            .pr(if is_long { css(scrollbar::WIDTH) } else { px(0.0) })
            .child(rows);
        let list = div().relative().flex_1().min_h_0().child(list).child(bar("conflict-songs-bar", &self.scroll, cx));
        let small = div()
            .debug_selector(|| "conflict-songs-window".into())
            .size_full()
            .occlude()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded(css(10.0))
            .border(css(BORDER))
            .border_color(t.glass_border)
            .bg(t.surface_1)
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)])
            .child(head)
            .child(list);
        let comes = Timing::new(motion::SHORT, Curve::Out);
        let small = appear(("conflict-songs-in", self.at), scaled(CLEAR, 0.97), comes, small);
        div().absolute().left(left).top(top).w(css(WIDTH)).h(height).child(small)
    }
}

fn rows(songs: &[SongItem], range: Range<usize>, parts: &Parts, t: &Tokens) -> Vec<AnyElement> {
    let from = range.start;
    let songs = songs.get(range).unwrap_or_default().iter().enumerate();
    songs.map(|(at, song)| row(from + at, song, parts, t)).collect()
}

fn row(at: usize, song: &SongItem, parts: &Parts, t: &Tokens) -> AnyElement {
    let cover = parts.covers.picture(song.cover.as_deref(), Stock::Song, css(6.0));
    let title = song.title.clone();
    let artists = song.artists.iter().map(SharedString::as_ref).collect::<Vec<_>>().join(", ");
    let under = [Some(artists), song.album.as_ref().map(ToString::to_string)].into_iter().flatten();
    let under = under.filter(|words| !words.is_empty()).collect::<Vec<_>>().join(" \u{b7} ");
    let line =
        |id: &'static str, words: SharedString, line: Div| cut(line).w_full().child(Tip::of_cut_text((id, at), words));
    let under = SharedString::from(under);
    div()
        .debug_selector(|| format!("conflict-song-{at}"))
        .size_full()
        .flex()
        .items_center()
        .gap(tw(3.0))
        .px(tw(4.0))
        .child(div().flex_none().size(css(36.0)).rounded(css(6.0)).bg(t.surface_2).child(cover.size_full()))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(line("conflict-song-title", title.clone(), text(title, 13.5, 18.0, 500.0, t.ink)))
                .child(line("conflict-song-under", under.clone(), text(under, 12.0, 16.0, 400.0, t.ink_dim))),
        )
        .child(tabular(text(song.duration.clone(), 12.0, 16.0, 400.0, t.ink_dim)).flex_none())
        .into_any_element()
}
