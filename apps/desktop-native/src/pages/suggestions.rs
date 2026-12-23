//! `SeparateArtistsSuggestion.tsx` and `DuplicateArtistsSuggestion.tsx`: the name of an artist looks
//! like several artists, or several artists have one name. Both are put right in the files' tags.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Component, Options, Own, Piece};

use crate::conflicts::{self, Conflict, Ignored, Kind};
use crate::css::{css, tw};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{Button, Rich, Variant, fold_head};
use crate::shelf::{self, Changed};
use crate::theme::Tokens;
use crate::words::Words;

/// A suggestion about the artist.
struct Suggestion {
    conflict: Conflict,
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
        let ignored = Ignored::of_late(&self.parts, cx);
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| conflicts::of(reader, &name, ignored),
            |this, found, cx| {
                match found {
                    Ok(found) => {
                        let is_folded = |conflict: &Conflict| {
                            this.found.iter().any(|before| before.conflict.kind == conflict.kind && before.is_folded)
                        };
                        let found = found.into_iter().map(|conflict| {
                            let is_folded = is_folded(&conflict);
                            Suggestion { conflict, is_folded }
                        });
                        this.found = found.collect();
                    }
                    Err(error) => log::warn!("the suggestions about an artist: {error}"),
                }
                cx.notify();
            },
        );
    }

    /// The conflict of this kind.
    fn conflict(&self, kind: Kind) -> Option<Conflict> {
        self.found.iter().map(|suggestion| &suggestion.conflict).find(|conflict| conflict.kind == kind).cloned()
    }

    fn ignore(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(conflict) = self.conflict(kind) else { return };
        self.found.retain(|suggestion| suggestion.conflict.kind != kind);
        conflicts::ignore(&conflict, &self.parts, cx);
        let said = cx.global::<Words>().t("notifications.suggestionIgnored");
        self.parts.tell(notice("suggestionIgnored", said).icon("do_not_disturb_on"), cx);
        cx.notify();
    }

    /// Writes the files: `to` is the name all of them take, or none to separate them.
    fn resolve(&mut self, kind: Kind, to: Option<String>, cx: &mut Context<Self>) {
        let Some(conflict) = self.conflict(kind) else { return };
        self.is_busy = true;
        cx.notify();
        let this = cx.weak_entity();
        conflicts::resolve(&conflict, to, &self.parts, cx, move |is_done, parts, cx| {
            let _ = this.update(cx, |this, cx| {
                this.is_busy = false;
                cx.notify();
            });
            if is_done {
                let said = cx.global::<Words>().t("common.artistConflictResolved");
                parts.tell(notice("ArtistDuplicateSuggestion", said).icon("done"), cx);
            }
        });
    }

    /// The question, a line for each of its paragraphs.
    fn message(&self, conflict: &Conflict, cx: &App) -> Vec<Rich> {
        let (id, key) = match conflict.kind {
            Kind::Separate => ("suggestion-separate-line", "separateArtistsSuggestion.message"),
            Kind::Same => ("suggestion-same-line", "duplicateArtistsSuggestion.message"),
        };
        message(id, key, &conflict.names, cx, |line, name| {
            if conflict.kind == Kind::Separate || *name == self.name {
                return line.echo(name);
            }
            let (parts, id) = (self.parts.clone(), name.to_owned());
            line.link(name, move |_, cx| parts.open(Page::Artist { id: id.clone() }, cx))
        })
    }

    fn card(&self, suggestion: &Suggestion, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let Suggestion { conflict, is_folded } = suggestion;
        let (kind, is_folded) = (conflict.kind, *is_folded);
        let name = |what: &str| SharedString::from(format!("suggestion-{what}-{}", kind as usize));
        let fold = cx.listener(move |this, _, _, cx| {
            for suggestion in &mut this.found {
                suggestion.is_folded ^= suggestion.conflict.kind == kind;
            }
            cx.notify();
        });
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
                let label = words.count("separateArtistsSuggestion.separateAsArtists", conflict.names.len());
                vec![resolve(name("separate"), label, None, cx)]
            }
            Kind::Same => conflict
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
        card(name("fold"), is_folded, fold, cx).mb(tw(6.0)).when(!is_folded, |card| {
            let lines = self.message(conflict, cx).into_iter().map(|line| div().mt(tw(2.0)).child(line));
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

/// The card of a suggestion with its head, which `fold` folds it by.
pub(super) fn card(
    id: SharedString,
    is_folded: bool,
    fold: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    cx: &App,
) -> Div {
    let t = cx.global::<Tokens>();
    let words = cx.global::<Words>().t("common.suggestion");
    div().flex_none().w(relative(0.9)).mx_auto().p(tw(4.0)).rounded(css(12.0)).bg(t.surface_2).child(fold_head(
        id,
        ("help", words),
        (13.5, 18.0, 500.0),
        !is_folded,
        fold,
        cx,
    ))
}

/// A question about these artists, a line for each of its paragraphs; `add` puts a name into a line.
pub(super) fn message(
    id: &'static str,
    key: &str,
    names: &[String],
    cx: &App,
    add: impl Fn(Rich, &str) -> Rich,
) -> Vec<Rich> {
    let words = cx.global::<Words>();
    let marks = [
        Component { name: "div", own: Own::Nothing },
        Component { name: "p", own: Own::Nothing },
        Component { name: "span", own: Own::Elements },
    ];
    let pieces = words.catalog().trans(key, &Options::new().count(names.len() as f64), Some(&marks));
    let mut lines = Vec::new();
    paragraphs(&pieces, &mut lines);
    let and = words.t("common.and");
    let lines = lines.into_iter().enumerate();
    let line = |(at, pieces): (usize, &[Piece])| {
        pieces.iter().fold(Rich::new((id, at), 14.0, 20.0), |line, piece| match piece {
            Piece::Text(said) => line.plain(said),
            _ => names.iter().enumerate().fold(line, |line, (at, name)| {
                let line = match at {
                    0 => line,
                    _ if at + 1 == names.len() => line.plain(&format!(" {and} ")),
                    _ => line.plain(", "),
                };
                add(line, name)
            }),
        })
    };
    lines.map(line).collect()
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
