//! What was heard most and skipped most, how the rounds of Song Guessr went and what the duels say
//! (`TopSongRow.tsx`, `TopNameRow.tsx`, `SongGuessrStatsSection.tsx`).

use gpui_kit::*;
use nemora_app::guessr::{RECENT_ROUNDS_CAP, Song as Guessed};
use nemora_core::stats::NameEntry;
use nemora_i18n::Options;
use nemora_i18n::intl::DateSet;
use nemora_shell::clock::utc_offset_min;

use super::{SECTIONS, StatsPage, card, faded, section, tile, tiles, unfiltered};
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::games::standing;
use crate::layers::Tip;
use crate::navigation::Page;
use crate::primitives::link::{cut, link, piece};
use crate::primitives::{icon, tabular, text};
use crate::shell::Size;
use crate::stats::{Duel, Rated, Side, Song, Stats};
use crate::theme::Tokens;
use crate::words::Words;

/// The last rounds of Song Guessr shown, and the songs missed most.
const ROUNDS: usize = 10;
const MISSED: isize = 5;

/// Cards beside one another. The view has them so in a narrow window and one under another in a wide
/// one: its breakpoints are the widest windows, not the narrowest (3.0.5).
fn beside(columns: u16, size: Size, cards: Vec<Div>) -> Div {
    let grid = div().grid().gap(tw(SECTIONS));
    grid.grid_cols(if size.is_narrow() { columns } else { 1 }).children(cards.into_iter().map(Div::min_w_0))
}

/// A list with its name above it.
fn named(title: &SharedString, rows: Vec<Div>, t: &Tokens) -> Div {
    div().child(section(title, t)).child(card(t).p(tw(4.0)).children(rows))
}

fn heading(title: SharedString, t: &Tokens) -> Div {
    text(title, 16.0, 24.0, 500.0, t.ink).mb(tw(1.0))
}

fn rank(at: usize, t: &Tokens) -> Div {
    text((at + 1).to_string(), 16.0, 24.0, 500.0, faded(t.ink, 0.6)).flex_none().w(tw(6.0)).text_right()
}

fn row() -> Div {
    div().flex().items_center().gap(tw(3.0)).py(tw(1.0))
}

fn count(count: i64, t: &Tokens) -> Div {
    tabular(text(count.to_string(), 16.0, 24.0, 500.0, t.ink_dim)).flex_none()
}

fn names(names: &[NameEntry], t: &Tokens) -> Vec<Div> {
    let line = |(at, name): (usize, &NameEntry)| {
        let words = cut(text(name.name.clone(), 16.0, 24.0, 400.0, t.ink));
        let words = words.flex_1().child(Tip::of_cut_text("stats-name", name.name.clone()));
        row().child(rank(at, t)).child(words).child(count(name.plays, t))
    };
    names.iter().enumerate().map(line).collect()
}

impl StatsPage {
    pub(super) fn tops(
        &self,
        stats: &Stats,
        size: Size,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let figures = &stats.figures;
        let songs = stats.songs.iter().enumerate();
        let songs: Vec<Div> =
            songs.map(|(at, song)| self.song("top", at, song, None, song.plays, t, window, cx)).collect();
        let skipped = stats.skipped.iter().enumerate();
        let skipped = skipped.map(|(at, song)| {
            let heard = words.count("songInfoPage.listensCount", song.plays as usize);
            self.song("skipped", at, song, Some(heard.into()), song.skips, t, window, cx)
        });
        let skipped: Vec<Div> = skipped.collect();
        let list = |title: &str, rows: Vec<Div>| named(&words.t(title), rows, t);
        let heard = vec![
            list("statsPage.topSongs", songs),
            list("statsPage.topArtists", names(&figures.top_artists, t)),
            list("statsPage.topAlbums", names(&figures.top_albums, t)),
        ];
        let others =
            vec![list("statsPage.topGenres", names(&figures.top_genres, t)), list("statsPage.mostSkipped", skipped)];
        div().child(beside(3, size, heard).mb(tw(SECTIONS))).child(beside(2, size, others).mb(tw(SECTIONS)))
    }

    /// `details` follow the artists.
    #[allow(clippy::too_many_arguments)]
    fn song(
        &self,
        list: &str,
        at: usize,
        song: &Song,
        details: Option<String>,
        figure: i64,
        t: &Tokens,
        window: &mut Window,
        cx: &mut App,
    ) -> Div {
        let id = ElementId::Name(format!("stats-{list}-{at}").into());
        let title = cut(text(song.title.clone(), 16.0, 24.0, 400.0, t.ink));
        let title = title.child(Tip::of_cut_text(id.clone(), song.title.clone()));
        let about =
            details.map_or_else(|| song.artists.clone(), |details| format!("{} · {details}", song.artists).into());
        let cover = self.parts.covers.picture(song.cover.as_deref(), Stock::Song, css(6.0));
        let words = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .child(self.open_song(id, &song.id, title, window, cx))
            .child(cut(text(about, 12.0, 16.0, 400.0, faded(t.ink, 0.6))).max_w_full());
        row()
            .child(rank(at, t))
            .child(div().flex_none().size(tw(10.0)).child(cover))
            .child(words)
            .child(count(figure, t))
    }

    fn open_song(&self, id: ElementId, song: &str, words: Div, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let (parts, page) = (self.parts.clone(), Page::Song { id: song.into() });
        link(id, words, move |_, cx| parts.open(page.clone(), cx), window, cx).max_w_full()
    }

    /// A song of a round: its title and, fainter, whose it is.
    fn guessed(&self, id: String, song: &Guessed, t: &Tokens, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let artists = (!song.artists.is_empty()).then(|| format!("\u{a0}— {}", song.artists.join(", ")));
        let title = piece(cut(text(song.title.clone(), 16.0, 24.0, 400.0, t.ink)), 0);
        let artists = artists.map(|artists| piece(cut(text(artists, 16.0, 24.0, 400.0, faded(t.ink, 0.6))), 1));
        let words = div().flex().min_w_0().child(title).children(artists);
        self.open_song(ElementId::Name(id.into()), &song.song_id, words, window, cx)
    }

    pub(super) fn game(
        &self,
        stats: &Stats,
        size: Size,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        let game = &stats.game;
        if game.games_played() == 0 {
            return None;
        }
        let average = game.average_win_attempts();
        let since = game.first_played_at().map(|at| {
            let day = (at + utc_offset_min() * 60_000).div_euclid(86_400_000);
            words.with("songGuessr.playingSince", &Options::new().text("date", words.on(day, DateSet::DateMedium)))
        });
        let figure = |name: &str, value: String| tile(value, words.t(name), None, t);
        let figures = vec![
            figure("songGuessr.gamesPlayed", game.games_played().to_string()),
            figure("songGuessr.winPercentage", format!("{}%", game.win_percentage())),
            figure("songGuessr.currentStreak", game.current_streak().to_string()),
            figure("songGuessr.maxStreak", game.max_streak().to_string()),
            figure("songGuessr.averageAttempts", if average > 0.0 { average.to_string() } else { "-".to_owned() }),
            tile(game.skips().to_string(), words.t("songGuessr.skipsUsed"), since, t),
        ];
        let columns = if size.is_small() {
            3
        } else if size.is_narrow() {
            6
        } else {
            2
        };
        let line = || div().relative().flex().items_center().justify_between().gap(tw(2.0)).py(tw(1.0));
        let left = || div().flex().min_w_0().items_center().gap(tw(2.0));
        let result = |words: SharedString| text(words, 14.0, 20.0, 400.0, faded(t.ink, 0.6)).flex_none();
        let rounds = game.recent_rounds(ROUNDS).into_iter().enumerate().map(|(at, round)| {
            let (mark, ink) = if round.won { ("check_circle", t.echo) } else { ("close", t.danger) };
            let song = self.guessed(format!("stats-round-{at}"), &round.song, t, window, cx);
            let took = if round.won { words.count("songGuessr.attemptsWithCount", round.attempts) } else { "-".into() };
            line()
                .child(Tip::new(("stats-round-at", at), words.moment_in_words(round.at_ms)).slow())
                .child(left().child(icon(mark, 16.0, false, ink)).child(song))
                .child(result(took))
        });
        let rounds: Vec<Div> = rounds.collect();
        let missed = game.most_missed(MISSED).into_iter().enumerate().map(|(at, missed)| {
            let place = text((at + 1).to_string(), 14.0, 20.0, 400.0, faded(t.ink, 0.45)).flex_none().w(tw(4.0));
            let song = self.guessed(format!("stats-missed-{at}"), &missed.song, t, window, cx);
            let times = words.count("songGuessr.missesWithCount", missed.misses);
            line().child(left().child(place).child(song)).child(result(times))
        });
        let missed: Vec<Div> = missed.collect();
        let hint =
            text(words.count("songGuessr.mostMissedHint", RECENT_ROUNDS_CAP), 12.0, 16.0, 400.0, faded(t.ink, 0.5));
        let won = heading(words.t("songGuessr.distribution"), t).mb(tw(2.0));
        let cards = vec![
            card(t).p(tw(4.0)).child(won).child(standing(game, None, t, words)),
            card(t).p(tw(4.0)).child(heading(words.t("songGuessr.recentRounds"), t)).children(rounds),
            card(t)
                .p(tw(4.0))
                .child(heading(words.t("songGuessr.mostMissed"), t))
                .child(hint.whitespace_normal().mb(tw(1.0)))
                .children(missed),
        ];
        Some(
            div()
                .mb(tw(SECTIONS))
                .child(section(&words.t("songGuessr.sectionTitle"), t))
                .child(tiles(columns, figures).mb(tw(4.0)))
                .child(beside(3, size, cards)),
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn duels(
        &self,
        stats: &Stats,
        size: Size,
        is_year: bool,
        t: &Tokens,
        words: &Words,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        if stats.duels == 0 {
            return None;
        }
        let rated = stats.rated.iter().enumerate().map(|(at, rated)| {
            self.song("rated", at, &rated.song, Some(record(rated, words)), rated.rating, t, window, cx)
        });
        let rated: Vec<Div> = rated.collect();
        let total = format!("{}: {}", words.t("eloDuels.totalDuels"), stats.duels);
        let total = text(total, 14.0, 20.0, 400.0, faded(t.ink, 0.75)).mb(tw(2.0));
        let latest = stats.latest.iter().enumerate().map(|(at, duel)| played(at, duel, t, words));
        let cards = vec![
            card(t).p(tw(4.0)).child(total).child(heading(words.t("eloDuels.topRated"), t)).children(rated),
            card(t).p(tw(4.0)).child(heading(words.t("eloDuels.recentDuels"), t)).children(latest),
        ];
        Some(
            div()
                .mb(tw(SECTIONS))
                .child(section(&unfiltered("eloDuels.sectionTitle", is_year, words), t))
                .child(beside(2, size, cards)),
        )
    }
}

/// How the duels of a song went: "12W · 3L · 1D · 16g · provisional".
fn record(rated: &Rated, words: &Words) -> String {
    let mut record = vec![format!("{}W", rated.wins), format!("{}L", rated.losses)];
    if rated.draws > 0 {
        record.push(format!("{}D", rated.draws));
    }
    record.push(format!("{}g", rated.games));
    if rated.is_provisional {
        record.push(words.t("eloDuels.provisional").to_string());
    }
    record.join(" · ")
}

fn played(at: usize, duel: &Duel, t: &Tokens, words: &Words) -> Div {
    let dim = faded(t.ink, 0.6);
    let title = |side: &Side| {
        let weight = if side.is_up { 600.0 } else { 400.0 };
        cut(text(side.title.clone(), 16.0, 24.0, weight, t.ink))
    };
    let change = |side: &Side| {
        let (words, ink) = if side.change >= 0 {
            (format!("+{}", side.change), t.success)
        } else {
            (side.change.to_string(), t.danger)
        };
        text(words, 14.0, 20.0, 400.0, ink)
    };
    let [left, right] = &duel.sides;
    let sides = div()
        .flex()
        .min_w_0()
        .child(piece(title(left), 0))
        .child(piece(cut(text("\u{a0}vs\u{a0}", 16.0, 24.0, 400.0, dim)), 1))
        .child(piece(title(right), 2));
    let changes = div()
        .flex()
        .flex_none()
        .child(change(left))
        .child(text("\u{a0}/\u{a0}", 14.0, 20.0, 400.0, dim))
        .child(change(right));
    div()
        .relative()
        .flex()
        .items_center()
        .justify_between()
        .gap(tw(2.0))
        .py(tw(1.0))
        .child(Tip::new(("stats-duel", at), words.moment(duel.at_ms)).slow())
        .child(sides)
        .child(changes)
}
