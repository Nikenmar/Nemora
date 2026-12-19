//! What the internet says of a song (`SongMetadataResultsSelectPrompt.tsx`,
//! `SongMetadataResult.tsx`) and which of it the tag editor takes
//! (`CustomizeSelectedMetadataPrompt.tsx`).

use std::rc::Rc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::lyrics::is_synced;
use nemora_i18n::{Component, Options, Own, Piece};

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts, shadow_float};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Rich, TextField, Variant, icon, text};
use crate::shell::Size;
use crate::tags::{Candidate, Taken, search_online};
use crate::theme::Tokens;
use crate::words::Words;

/// Hears what was taken.
type Take = Rc<dyn Fn(Taken, &mut App)>;

/// What has come of a search.
enum State {
    UnderWay,
    Found(Vec<Candidate>),
    Failed,
}

struct Results {
    parts: Parts,
    /// The song as it was when the dialog opened.
    name: String,
    title: Entity<InputState>,
    artists: Entity<InputState>,
    state: State,
    searching: Task<()>,
    take: Take,
}

/// The dialog, which searches at once for the song called so.
pub fn prompt(
    title: String,
    artists: Vec<String>,
    parts: &Parts,
    take: impl Fn(Taken, &mut App) + 'static,
    window: &mut Window,
    cx: &mut App,
) -> Prompt {
    let view = cx.new(|cx| Results::new(title, &artists.join(", "), parts, Rc::new(take), window, cx));
    Prompt::new(move |_, _| view.clone())
}

impl Results {
    fn new(
        name: String,
        artists: &str,
        parts: &Parts,
        take: Take,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        // The view has the second of these in English alone.
        let hint = cx.global::<Words>().t("common.songTitle");
        let mut field = |hint: SharedString, value: String| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(hint).default_value(value));
            cx.subscribe(&field, |results: &mut Self, _, event: &InputEvent, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    results.search(cx);
                }
            })
            .detach();
            field
        };
        let title = field(hint, name.clone());
        let artists = field("Artists (split using ',')".into(), artists.to_owned());
        let parts = parts.clone();
        let mut results = Self { parts, name, title, artists, state: State::Failed, searching: Task::ready(()), take };
        results.search(cx);
        results
    }

    /// Asks for what the fields say; an answer to an earlier question is not waited for.
    fn search(&mut self, cx: &mut Context<Self>) {
        let title = self.title.read(cx).value().trim().to_owned();
        if title.is_empty() {
            return;
        }
        let artists: Vec<String> =
            self.artists.read(cx).value().split(',').map(|name| name.trim().to_owned()).collect();
        let artists: Vec<String> = artists.into_iter().filter(|name| !name.is_empty()).collect();
        let ask = move |host: &nemora_shell::native::Native| search_online(host, &title, &artists);
        let asked = self.parts.live(cx).and_then(|live| live.ask_internet("what is known of a song", cx, ask));
        cx.notify();
        let Some(asked) = asked else { return self.state = State::Failed };
        self.state = State::UnderWay;
        self.searching = cx.spawn(async move |results, cx| {
            let found = asked.await;
            let _ = results.update(cx, |results, cx| {
                results.state = found.map_or(State::Failed, State::Found);
                cx.notify();
            });
        });
    }

    fn heading(&self, cx: &App) -> Rich {
        let words = cx.global::<Words>();
        let marks = [Component { name: "span", own: Own::Nothing }];
        let pieces = words.catalog().trans("songMetadataResultSelectPrompt.title", &Options::new(), Some(&marks));
        pieces.iter().fold(Rich::new("song-metadata-title", 24.0, 32.0), |line, piece| match piece {
            Piece::Text(said) => line.plain(said),
            _ => line.echo(&format!("\"{}\"", self.name)),
        })
    }

    fn query(&self, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let field = |id: &'static str, key: &str, input: &Entity<InputState>| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .child(text(format!("{} : ", words.t(key)), 13.5, 18.0, 400.0, t.ink).flex_none().mr(tw(2.0)))
                .child(TextField::new(id, input))
        };
        let search = Button::new("song-metadata-search")
            .label(words.t("common.search"))
            .variant(Variant::Primary)
            .disabled(matches!(self.state, State::UnderWay))
            .pending(true)
            .wide(128.0)
            .on_click(cx.listener(|results, _, _, cx| results.search(cx)));
        div()
            .my(tw(2.0))
            .flex()
            .items_center()
            .gap(tw(6.0))
            .child(field("song-metadata-name", "common.title", &self.title))
            .child(field("song-metadata-artists", "common.artist_other", &self.artists))
            .child(search)
    }

    fn card(&self, at: usize, found: &Candidate, cx: &mut Context<Self>) -> Stateful<Div> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let cover = self.parts.covers.online_picture(found.pictures.last(), None, Stock::Song, css(6.0));
        let small = |words: String| cut(text(words, 14.0, 20.0, 300.0, t.ink));
        let has_lyrics = found.of.lyrics.is_some().then(|| {
            div()
                .flex()
                .items_center()
                .child(div().mr(tw(2.0)).child(icon("verified", 16.0, false, t.echo)))
                .child(text(words.t("songTagsEditingPage.lyricsIncluded"), 14.0, 20.0, 300.0, t.ink))
        });
        let dot =
            (found.year.is_some() && has_lyrics.is_some()).then(|| text("•", 14.0, 20.0, 300.0, t.ink).mx(tw(2.0)));
        let about = div()
            .min_w_0()
            .flex()
            .flex_col()
            .justify_center()
            .child(cut(text(found.of.title.clone(), 20.0, 28.0, 400.0, t.ink)))
            .child(cut(text(found.of.artists.join(", "), 16.0, 24.0, 300.0, t.ink)))
            .children(found.of.album.clone().map(small))
            .child(
                div()
                    .flex()
                    .items_center()
                    .children(found.year.map(|year| small(year.to_string())))
                    .children(dot)
                    .children(has_lyrics),
            );
        let (take, taken) = (self.take.clone(), found.all(found.pictures.last().cloned()));
        let add = Button::new(("song-metadata-add", at))
            .icon("add")
            .label(words.t("songTagsEditingPage.addToMetadata"))
            .variant(Variant::Primary)
            .on_click(move |_, window, cx| {
                Prompts::dismiss(window, cx);
                take(taken.clone(), cx);
            });
        let (found, parts, take) = (found.clone(), self.parts.clone(), self.take.clone());
        let tune = Button::new(("song-metadata-tune", at))
            .icon("tune")
            .tooltip(words.t("songTagsEditingPage.customizeMetadata"))
            .on_click(move |_, window, cx| {
                Prompts::show(customize(found.clone(), &parts, take.clone(), cx), window, cx);
            });
        div()
            .id(("song-metadata", at))
            .mb(tw(2.0))
            .w_full()
            .h(css(128.0))
            .flex()
            .items_center()
            .justify_between()
            .p(tw(1.0))
            .rounded(css(6.0))
            .bg(Rgba { a: 0.7, ..t.surface_2 })
            .hover(|s| s.bg(t.surface_2))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .child(div().flex_none().size(css(112.0)).m(tw(1.0)).mr(tw(4.0)).child(cover))
                    .child(about),
            )
            .child(div().flex_none().mx(tw(4.0)).flex().items_center().gap(tw(2.0)).child(add).child(tune))
    }
}

impl Render for Results {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let says = |words: &'static str, ink: Rgba| text(words, 13.5, 18.0, 400.0, ink).text_center();
        let results = match &self.state {
            State::UnderWay => vec![Button::new("song-metadata-wait").disabled(true).pending(true).into_any_element()],
            // The view has these in English alone.
            State::Failed => {
                let words = "Metadata providers are unavailable. Check your connection and try again.";
                vec![says(words, t.danger).into_any_element()]
            }
            State::Found(found) if found.is_empty() => {
                vec![says("We couldn't find any results.", t.ink_dim).into_any_element()]
            }
            State::Found(found) => {
                found.iter().enumerate().map(|(at, found)| self.card(at, found, cx).into_any_element()).collect()
            }
        };
        div()
            .child(div().mb(tw(4.0)).font_weight(FontWeight(500.0)).child(self.heading(cx)))
            .child(self.query(cx))
            .child(
                div().mt(tw(2.0)).min_h(css(240.0)).flex().flex_col().items_center().justify_center().children(results),
            )
    }
}

/// What can be taken or left, beside the picture.
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Title,
    Artists,
    Album,
    Genres,
    Year,
    Lyrics,
}

impl Part {
    /// Its name and the key of its words.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Part::Title => ("take-title", "common.songTitle"),
            Part::Artists => ("take-artists", "common.artist_other"),
            Part::Album => ("take-album", "common.album_one"),
            Part::Genres => ("take-genres", "common.genre_other"),
            Part::Year => ("take-year", "common.releasedYear"),
            Part::Lyrics => ("take-lyrics", "common.lyrics"),
        }
    }

    /// What is said of it; none when there is none.
    fn of(self, all: &Taken) -> Option<String> {
        let list = |names: &[String]| (!names.is_empty()).then(|| names.join(", "));
        match self {
            Part::Title => all.title.clone(),
            Part::Artists => list(&all.artists),
            Part::Album => all.album.clone(),
            Part::Genres => list(&all.genres),
            Part::Year => all.year.map(|year| year.to_string()),
            Part::Lyrics => all.lyrics.clone(),
        }
    }

    fn leave(self, taken: &mut Taken) {
        match self {
            Part::Title => taken.title = None,
            Part::Artists => taken.artists.clear(),
            Part::Album => taken.album = None,
            Part::Genres => taken.genres.clear(),
            Part::Year => taken.year = None,
            Part::Lyrics => taken.lyrics = None,
        }
    }
}

const PARTS: [Part; 6] = [Part::Title, Part::Artists, Part::Album, Part::Genres, Part::Year, Part::Lyrics];

struct Customize {
    parts: Parts,
    found: Candidate,
    /// The picture that is taken, by its place among them.
    picture: Option<usize>,
    /// What is left out.
    left: Vec<Part>,
    are_lyrics_shown: bool,
    take: Take,
}

fn customize(found: Candidate, parts: &Parts, take: Take, cx: &mut App) -> Prompt {
    let picture = found.pictures.len().checked_sub(1);
    let parts = parts.clone();
    let view = cx.new(|_| Customize { parts, found, picture, left: Vec::new(), are_lyrics_shown: false, take });
    Prompt::new(move |_, _| view.clone())
}

/// `all` without the parts that are left out.
fn without(mut all: Taken, left: &[Part]) -> Taken {
    left.iter().for_each(|part| part.leave(&mut all));
    all
}

impl Customize {
    fn all(&self) -> Taken {
        self.found.all(self.picture.and_then(|at| self.found.pictures.get(at).cloned()))
    }

    fn finish(&self, taken: Taken, window: &mut Window, cx: &mut App) {
        Prompts::dismiss(window, cx);
        (self.take)(taken, cx);
    }

    fn pictures(&self, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        if self.found.pictures.is_empty() {
            return div()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .py(tw(4.0))
                .opacity(0.8)
                .child(icon("macro_off", 30.0, false, t.ink).mb(tw(2.0)))
                .child(text(words.t("customizeSelectedMetadataPrompt.noArtworksFound"), 13.5, 18.0, 400.0, t.ink));
        }
        let pictures = self.found.pictures.iter().enumerate().map(|(at, online)| {
            let is_chosen = self.picture == Some(at);
            let toggle = move |dialog: &mut Self, cx: &mut Context<Self>| {
                dialog.picture = (dialog.picture != Some(at)).then_some(at);
                cx.notify();
            };
            let (look, key) = match is_chosen {
                true => (Variant::Primary, "customizeSelectedMetadataPrompt.selected"),
                false => (Variant::Secondary, "customizeSelectedMetadataPrompt.select"),
            };
            let picture = self.parts.covers.online_picture(Some(online), None, Stock::Song, css(6.0));
            let button = Button::new(("take-picture", at)).label(words.t(key)).variant(look).on_click(cx.listener(
                move |dialog, _, _, cx| {
                    cx.stop_propagation();
                    toggle(dialog, cx);
                },
            ));
            div()
                .id(("picture", at))
                .flex()
                .flex_col()
                .items_center()
                .p(tw(4.0))
                .rounded(css(8.0))
                .cursor_pointer()
                .map(|d| match is_chosen {
                    true => d.bg(t.surface_2).shadow(vec![shadow_float(&t)]),
                    false => d.hover(|s| s.bg(Rgba { a: 0.5, ..t.surface_2 })),
                })
                .on_click(cx.listener(move |dialog, _, _, cx| toggle(dialog, cx)))
                .child(div().size(css(160.0)).child(picture))
                .child(div().mt(tw(4.0)).child(button))
        });
        div().flex().flex_wrap().gap(tw(4.0)).children(pictures)
    }

    fn row(&self, at: usize, part: Part, value: String, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let is_taken = !self.left.contains(&part);
        let (id, key) = part.names();
        let mark = Checkbox::new(id, is_taken).on_change({
            let dialog = cx.weak_entity();
            move |is_taken, _, cx| {
                let is_taken = *is_taken;
                let _ = dialog.update(cx, |dialog, cx| {
                    dialog.left.retain(|one| *one != part);
                    if !is_taken {
                        dialog.left.push(part);
                    }
                    cx.notify();
                });
            }
        });
        let data = if part == Part::Lyrics {
            self.lyrics(value, cx)
        } else {
            text(value, 18.0, 28.0, 400.0, t.ink).whitespace_normal()
        };
        div()
            .mb(tw(4.0))
            .flex()
            .items_center()
            .rounded(css(8.0))
            .p(tw(2.0))
            .when(at.is_multiple_of(2), |d| d.bg(Rgba { a: 0.5, ..t.surface_2 }))
            .child(div().flex_none().ml(tw(4.0)).mr(tw(6.0)).child(mark))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .when(!is_taken, |d| d.opacity(0.5))
                    .child(text(words.t(key), 12.0, 16.0, 400.0, t.ink).opacity(0.5))
                    .child(data),
            )
    }

    /// Lyrics are told of, and shown if the user wants to see them.
    fn lyrics(&self, lyrics: String, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let has_times = is_synced(&lyrics);
        let key = if has_times { "syncedLyricsAvailable" } else { "unsyncedLyricsAvailable" };
        let says = words.t(&format!("customizeSelectedMetadataPrompt.{key}"));
        let eye = Button::new("take-lyrics-show")
            .icon(if self.are_lyrics_shown { "visibility_off" } else { "visibility" })
            .on_click(cx.listener(|dialog, _, _, cx| {
                dialog.are_lyrics_shown = !dialog.are_lyrics_shown;
                cx.notify();
            }));
        let head = div()
            .flex()
            .items_center()
            .when(has_times, |d| d.child(div().mr(tw(2.0)).child(icon("verified", 18.0, false, t.echo))))
            .child(text(says, 18.0, 28.0, 400.0, t.ink))
            .child(div().ml(tw(4.0)).child(eye));
        div().child(head).when(self.are_lyrics_shown, |d| {
            d.child(
                div()
                    .id("take-lyrics-text")
                    .mt(tw(4.0))
                    .max_h(css(400.0))
                    .overflow_y_scroll()
                    .p(tw(2.0))
                    .bg(t.canvas)
                    .child(text(lyrics, 14.0, 20.0, 400.0, t.ink).whitespace_normal()),
            )
        })
    }
}

impl Render for Customize {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let word = |key: &str| words.t(&format!("customizeSelectedMetadataPrompt.{key}"));
        let options = Options::new().text("title", self.found.of.title.clone());
        let title = words.with("customizeSelectedMetadataPrompt.title", &options);
        let section = |words: SharedString| text(words, 15.0, 20.0, 600.0, t.ink);
        let all = self.all();
        let there: Vec<(Part, String)> =
            PARTS.into_iter().filter_map(|part| part.of(&all).map(|value| (part, value))).collect();
        let is_everything = self.left.is_empty();
        let (icon, key) =
            if is_everything { ("remove_done", "common.unselectAll") } else { ("checklist", "common.selectAll") };
        let toggle = Button::new("take-everything").icon(icon);
        // `md`: the label goes, the icon stays.
        let toggle = match Size::of(window).is_tight() {
            true => toggle.tooltip(words.t(key)),
            false => toggle.label(words.t(key)).label_size(14.0),
        };
        let toggle = toggle.on_click(cx.listener(move |dialog, _, _, cx| {
            dialog.left = if is_everything { PARTS.to_vec() } else { Vec::new() };
            cx.notify();
        }));
        let rows: Vec<Div> =
            there.into_iter().enumerate().map(|(at, (part, value))| self.row(at, part, value, cx)).collect();
        let selected = without(all.clone(), &self.left);
        let cancel = Button::new("take-cancel")
            .icon("close")
            .label(words.t("common.cancel"))
            .on_click(|_, window, cx| Prompts::dismiss(window, cx));
        let only = Button::new("take-selected")
            .icon("add")
            .label(word("addOnlySelected"))
            .variant(Variant::Primary)
            .disabled(selected == Taken::default())
            .on_click(cx.listener(move |dialog, _, window, cx| dialog.finish(selected.clone(), window, cx)));
        let everything = Button::new("take-all")
            .icon("done")
            .label(word("addAll"))
            .variant(Variant::Primary)
            .on_click(cx.listener(move |dialog, _, window, cx| dialog.finish(all.clone(), window, cx)));
        div()
            .child(text(title, 20.0, 26.0, 600.0, t.ink).whitespace_normal().mt(tw(1.0)).mb(tw(8.0)).pr(tw(4.0)))
            .child(section(word("selectArtwork")).mb(tw(4.0)))
            .child(self.pictures(cx))
            .child(
                div()
                    .mt(tw(10.0))
                    .mb(tw(4.0))
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section(word("customizeOtherMetadata")))
                    .child(toggle),
            )
            .child(div().pl(tw(2.0)).children(rows))
            .child(
                div()
                    .mt(tw(10.0))
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(tw(4.0))
                    .child(cancel)
                    .child(only)
                    .child(everything),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{PARTS, Part, without};
    use crate::tags::Taken;

    fn all() -> Taken {
        Taken {
            title: Some("Title".into()),
            artists: vec!["Ash".into(), "Birch".into()],
            album: Some("Dawn".into()),
            genres: vec!["Rock".into()],
            year: Some(1999),
            lyrics: Some("one".into()),
            picture: None,
        }
    }

    #[test]
    fn what_is_left_out_is_not_taken() {
        let taken = without(all(), &[Part::Title, Part::Genres]);
        assert_eq!((taken.title, taken.genres), (None, Vec::new()));
        assert_eq!(taken.year, Some(1999));
        assert_eq!(without(all(), &PARTS), Taken::default());
    }

    #[test]
    fn every_part_tells_what_it_has() {
        let says: Vec<_> = PARTS.into_iter().filter_map(|part| part.of(&all())).collect();
        assert_eq!(says, ["Title", "Ash, Birch", "Dawn", "Rock", "1999", "one"]);
        assert!(PARTS.into_iter().all(|part| part.of(&Taken::default()).is_none()));
    }
}
