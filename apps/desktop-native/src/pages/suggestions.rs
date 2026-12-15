//! `SeparateArtistsSuggestion.tsx` and `DuplicateArtistsSuggestion.tsx`: the name of an artist looks
//! like several artists, or several artists have one name. Both are put right in the files' tags.

use std::collections::BTreeSet;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::json::Json;
use nemora_app::view_state::ViewState;
use nemora_core::library;
use nemora_core::search::fold;
use nemora_i18n::{Component, Options, Own, Piece};
use nemora_shell::native::Native;
use nemora_shell::{Host, tags_cmd};

use crate::css::{css, tw};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{Button, Rich, Variant, icon, label};
use crate::shelf::{self, Changed, Reader};
use crate::theme::Tokens;
use crate::words::Words;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// One name of several artists.
    Separate,
    /// Several names of one artist.
    Same,
}

impl Kind {
    /// Where the ignored ones are saved: a slice of the state and a key of it.
    fn place(self) -> (&'static str, Option<&'static str>) {
        match self {
            Kind::Separate => ("ignoredSeparateArtists", None),
            Kind::Same => ("ignoredDuplicates", Some("artists")),
        }
    }
}

/// A suggestion about the artist, and the names it is of.
struct Suggestion {
    kind: Kind,
    names: Vec<String>,
    is_folded: bool,
}

pub struct Suggestions {
    parts: Parts,
    /// The artist of the page.
    name: String,
    found: Vec<Suggestion>,
    is_stale: bool,
    /// The files are being written.
    is_busy: bool,
    reading: Task<()>,
}

impl Suggestions {
    pub fn new(name: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |this, _, Changed(batch), cx| {
            if batch.artists {
                this.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        Self {
            parts: parts.clone(),
            name: name.to_owned(),
            found: Vec::new(),
            is_stale: true,
            is_busy: false,
            reading: Task::ready(()),
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (shelf, name) = (self.parts.shelf.clone(), self.name.clone());
        let ignored = [Kind::Separate, Kind::Same].map(|kind| shelf.read(cx).ignored(kind.place().0));
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| find(reader, &name, ignored),
            |this, found, cx| {
                match found {
                    Ok(found) => {
                        let is_folded =
                            |kind| this.found.iter().any(|before: &Suggestion| before.kind == kind && before.is_folded);
                        let found = found.into_iter().map(|(kind, names)| {
                            let is_folded = is_folded(kind);
                            Suggestion { kind, names, is_folded }
                        });
                        this.found = found.collect();
                    }
                    Err(error) => log::warn!("the suggestions about an artist: {error}"),
                }
                cx.notify();
            },
        );
    }

    fn ignore(&mut self, kind: Kind, cx: &mut Context<Self>) {
        self.found.retain(|suggestion| suggestion.kind != kind);
        let (slice, key) = kind.place();
        self.parts.shelf.update(cx, |shelf, _| shelf.ignore(slice, &self.name));
        if let Some(live) = self.parts.live(cx) {
            live.remember(slice, key, &self.name);
        }
        let said = cx.global::<Words>().t("notifications.suggestionIgnored");
        self.parts.tell(notice("suggestionIgnored", said).icon("do_not_disturb_on"), cx);
        cx.notify();
    }

    /// Writes the files: `to` is the name all of them take, or none to separate them.
    fn resolve(&mut self, kind: Kind, to: Option<String>, cx: &mut Context<Self>) {
        let Some(found) = self.found.iter().find(|suggestion| suggestion.kind == kind) else { return };
        let (name, names) = (self.name.clone(), found.names.clone());
        // The page is of an artist who is there no more.
        let is_gone = to.as_ref() != Some(&name);
        let write = move |host: &Native| match to {
            Some(to) => tags_cmd::artist_resolve_duplicates(host.clone(), host.app(), to, names),
            None => tags_cmd::artist_resolve_separate(host.clone(), host.app(), name, names),
        };
        self.is_busy = true;
        cx.notify();
        let this = cx.weak_entity();
        self.parts.work("put an artist right", cx, write, move |done, parts, cx| {
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                cx.notify();
            });
            let words = cx.global::<Words>();
            let failed = match &done {
                Ok(answer) if answer["success"] == true => None,
                Ok(answer) => Some(answer["reason"].as_str().unwrap_or_default().to_owned()),
                Err(error) => Some(error.clone()),
            };
            // 3.0.5 said that all was well when a file could not be written.
            if let Some(reason) = failed {
                let said = format!("{} {reason}", words.t("common.somethingWentWrong"));
                return parts.tell(notice("ArtistDuplicateSuggestion", said).icon("error"), cx);
            }
            let said = words.t("common.artistConflictResolved");
            parts.tell(notice("ArtistDuplicateSuggestion", said).icon("done"), cx);
            if is_gone {
                parts.open(Page::Home, cx);
            }
        });
    }

    /// The question, a line for each of its paragraphs.
    fn message(&self, suggestion: &Suggestion, cx: &App) -> Vec<Rich> {
        let (words, count) = (cx.global::<Words>(), suggestion.names.len());
        let key = match suggestion.kind {
            Kind::Separate => "separateArtistsSuggestion.message",
            Kind::Same => "duplicateArtistsSuggestion.message",
        };
        let marks = [
            Component { name: "div", own: Own::Nothing },
            Component { name: "p", own: Own::Nothing },
            Component { name: "span", own: Own::Elements },
        ];
        let pieces = words.catalog().trans(key, &Options::new().count(count as f64), Some(&marks));
        let mut lines = Vec::new();
        paragraphs(&pieces, &mut lines);
        let and = words.t("common.and");
        lines
            .into_iter()
            .enumerate()
            .map(|(at, pieces)| {
                let id = ("suggestion", suggestion.kind as usize * 10 + at);
                pieces.iter().fold(Rich::new(id, 14.0, 20.0), |line, piece| match piece {
                    Piece::Text(said) => line.plain(said),
                    _ => suggestion.names.iter().enumerate().fold(line, |line, (at, name)| {
                        let line = match at {
                            0 => line,
                            _ if at + 1 == count => line.plain(&format!(" {and} ")),
                            _ => line.plain(", "),
                        };
                        if suggestion.kind == Kind::Separate || *name == self.name {
                            return line.echo(name);
                        }
                        let (parts, id) = (self.parts.clone(), name.clone());
                        line.link(name, move |_, cx| parts.open(Page::Artist { id: id.clone() }, cx))
                    }),
                })
            })
            .collect()
    }

    fn card(&self, suggestion: &Suggestion, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let (kind, is_folded) = (suggestion.kind, suggestion.is_folded);
        let name = |what: &str| SharedString::from(format!("suggestion-{what}-{}", kind as usize));
        let (arrow, tip) =
            if is_folded { ("arrow_drop_down", "showSuggestion") } else { ("arrow_drop_up", "hideSuggestion") };
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .text_color(t.echo)
            .child(div().flex().items_center().gap(tw(2.0)).child(icon("help", 24.0, false, t.echo)).child(label(
                words.t("common.suggestion"),
                13.5,
                18.0,
                500.0,
            )))
            .child(Button::new(name("fold")).icon(arrow).tooltip(words.t(&format!("common.{tip}"))).on_click(
                cx.listener(move |this, _, _, cx| {
                    for suggestion in &mut this.found {
                        suggestion.is_folded ^= suggestion.kind == kind;
                    }
                    cx.notify();
                }),
            ));
        let resolve = |id: SharedString, label: SharedString, to: Option<String>, cx: &mut Context<Self>| {
            Button::new(id)
                .label(label)
                .icon("verified")
                .variant(Variant::Outline)
                .disabled(self.is_busy)
                .pending(self.is_busy)
                .on_click(cx.listener(move |this, _, _, cx| this.resolve(kind, to.clone(), cx)))
        };
        let acts: Vec<Button> = match kind {
            Kind::Separate => {
                let label = words.count("separateArtistsSuggestion.separateAsArtists", suggestion.names.len());
                vec![resolve(name("separate"), label, None, cx)]
            }
            Kind::Same => suggestion
                .names
                .iter()
                .enumerate()
                .map(|(at, to)| {
                    let label = words
                        .with("duplicateArtistsSuggestion.linkToArtist", &Options::new().text("name", to.as_str()));
                    resolve(format!("suggestion-link-{at}").into(), label, Some(to.clone()), cx)
                })
                .collect(),
        };
        let ignore = Button::new(name("ignore"))
            .label(words.t("common.ignore"))
            .icon("do_not_disturb_on")
            .variant(Variant::Outline)
            .disabled(self.is_busy)
            .on_click(cx.listener(move |this, _, _, cx| this.ignore(kind, cx)));
        // 3.0.5 has no other words for it in any language.
        let warning = match kind {
            Kind::Separate => "separating",
            Kind::Same => "linking",
        };
        let warning = format!(
            "Keep in mind that {warning} artists will update the library as well as metadata in songs linked to these \
             artists."
        );
        div()
            .flex_none()
            .w(relative(0.9))
            .mx_auto()
            .mb(tw(6.0))
            .p(tw(4.0))
            .rounded(css(12.0))
            .bg(t.surface_2)
            .child(head)
            .when(!is_folded, |card| {
                let lines = self.message(suggestion, cx).into_iter().map(|line| div().mt(tw(2.0)).child(line));
                card.children(lines).child(
                    div()
                        .mt(tw(3.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(tw(3.0))
                        .children(acts)
                        .child(ignore)
                        .child(Button::new(name("info")).icon("info").tooltip(warning)),
                )
            })
    }
}

impl Render for Suggestions {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale && !self.is_busy {
            self.read(cx);
        }
        let found = std::mem::take(&mut self.found);
        let cards: Vec<Div> = found.iter().map(|suggestion| self.card(suggestion, cx)).collect();
        self.found = found;
        div().flex().flex_col().children(cards)
    }
}

/// The paragraphs of a message, from the innermost boxes they are in.
fn paragraphs<'a>(pieces: &'a [Piece], into: &mut Vec<&'a [Piece]>) {
    for piece in pieces {
        if let Piece::Component { name, children: Some(children) } | Piece::Element { name, children: Some(children) } =
            piece
        {
            if name == "p" { into.push(children) } else { paragraphs(children, into) }
        }
    }
}

/// What may be suggested of the artist: the kinds the user has not ignored, with the names. `recent`
/// are those ignored of late, of the first kind and of the second.
fn find(reader: &Reader, name: &str, recent: [Vec<String>; 2]) -> Result<Vec<(Kind, Vec<String>)>, String> {
    let (state, same) = reader.db(|db| Ok((nemora_app::store::read(db)?.state, library::spellings(db, name)?)))?;
    let [mut separate, mut linked] = recent;
    separate.extend(ignored(&state, Kind::Separate));
    linked.extend(ignored(&state, Kind::Same));
    // Ignored under any of its spellings.
    let wanted = fold::normalize(name);
    let found = [
        (Kind::Separate, separated(name), separate.iter().any(|one| one == name)),
        (Kind::Same, same, linked.iter().any(|one| fold::normalize(one) == wanted)),
    ];
    let found = found.into_iter().filter(|(_, names, is_ignored)| names.len() > 1 && !is_ignored);
    Ok(found.map(|(kind, names, _)| (kind, names)).collect())
}

fn ignored(state: &ViewState, kind: Kind) -> Vec<String> {
    let (slice, key) = kind.place();
    let Ok(slice) = state.slice(slice) else { return Vec::new() };
    let list = match key {
        Some(key) => slice.as_object().and_then(|object| object.get(key)),
        None => Some(slice),
    };
    match list {
        Some(Json::Array(items)) => items.iter().filter_map(|item| item.as_str().map(str::to_owned)).collect(),
        _ => Vec::new(),
    }
}

/// The artists a name is made of (`splitFeaturingArtists.ts`), each once.
fn separated(name: &str) -> Vec<String> {
    const SIGNS: [&str; 14] =
        [" and ", " Feat. ", " feat. ", " Ft. ", " ft. ", "&", ",", ";", "\u{b7}", " | ", "| ", " / ", "/ ", " \\ "];
    let mut rest = vec![name.to_owned()];
    for sign in SIGNS.iter().chain(&["\\ "]) {
        rest = rest.iter().flat_map(|part| part.split(sign).map(str::to_owned).collect::<Vec<_>>()).collect();
    }
    let mut seen = BTreeSet::new();
    rest.iter()
        .map(|part| part.trim().to_owned())
        .filter(|part| !part.is_empty() && seen.insert(part.clone()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::separated;

    #[test]
    fn a_name_is_separated_where_3_0_5_did_it() {
        assert_eq!(separated("Ash & Birch, Cedar and Ash"), ["Ash", "Birch", "Cedar"]);
        assert_eq!(separated("Ash feat. Birch / Cedar | Fir"), ["Ash", "Birch", "Cedar", "Fir"]);
        // A part of a word is not a sign.
        assert_eq!(separated("Sandy AC/DC"), ["Sandy AC/DC"]);
        assert_eq!(separated(""), Vec::<String>::new());
    }
}
