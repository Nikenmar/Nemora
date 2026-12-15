//! `LyricsSearchResultsContainer.tsx`: the songs with a line that has the words searched for.

use gpui_kit::*;

use super::SearchPage;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::{Button, text};
use crate::search::Line;
use crate::theme::Tokens;
use crate::words::Words;

pub fn lines(lines: &[Line], parts: &Parts, cx: &mut Context<SearchPage>) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let rows: Vec<_> = lines.iter().enumerate().map(|(at, line)| row(at, line, &t, &words, parts)).collect();
    div()
        .child(text(words.t("lyricsSearch.title"), 20.0, 26.0, 600.0, t.ink).mb(tw(3.0)))
        .child(div().flex().flex_col().gap(tw(1.0)).pr(tw(4.0)).children(rows))
}

fn row(at: usize, line: &Line, t: &Tokens, words: &Words, parts: &Parts) -> Stateful<Div> {
    let faint = Rgba { a: 0.7 * t.ink_dim.a, ..t.ink_dim };
    let near = |said: &Option<String>| {
        said.as_ref().filter(|said| !said.is_empty()).map(|said| cut(text(said.clone(), 11.5, 14.0, 400.0, faint)))
    };
    let mut song = line.song.title.to_string();
    if !line.song.artists.is_empty() {
        song = format!("{song} · {}", line.song.artists.join(", "));
    }
    let said = div()
        .flex_1()
        .min_w_0()
        .child(cut(text(song, 12.0, 16.0, 400.0, t.ink_dim)))
        .children(near(&line.before))
        .child(cut(text(line.text.clone(), 16.0, 24.0, 500.0, t.ink)))
        .children(near(&line.after));
    let cover = div().flex_none().size(tw(12.0)).rounded(css(6.0)).child(parts.covers.picture(
        line.song.cover.as_deref(),
        Stock::Song,
        css(6.0),
    ));
    let (song, start, deck) = (line.song.id.to_string(), line.start, parts.deck.clone());
    let play = Button::new(("play-line", at))
        .label(words.t(if start.is_some() { "lyricsSearch.playFromLine" } else { "lyricsSearch.play" }))
        .icon("play_arrow")
        .on_click(move |_, _, cx| {
            deck.update(cx, |deck, cx| deck.play_from(song.clone(), start.unwrap_or_default(), cx));
        });
    let hover = Rgba { a: 0.6 * t.surface_2.a, ..t.surface_2 };
    div()
        .id(("lyrics-hit", at))
        .flex()
        .items_center()
        .gap(tw(4.0))
        .px(tw(3.0))
        .py(tw(2.0))
        .rounded(css(8.0))
        .hover(move |s| s.bg(hover))
        .child(cover)
        .child(said)
        .child(div().flex_none().child(play))
}
