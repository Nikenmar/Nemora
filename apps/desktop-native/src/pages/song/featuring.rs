//! `SongsWithFeaturingArtistSuggestion.tsx`: the song's title names artists who are not among its own.

use gpui_kit::*;
use nemora_shell::{Host, tags_cmd};

use crate::conflicts::separated;
use crate::css::tw;
use crate::navigation::Page;
use crate::pages::suggestions::{card, message};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::{Button, Checkbox, Variant};
use crate::words::Words;

/// Where the songs it is not suggested of are saved.
pub const IGNORED: &str = "ignoredSongsWithFeatArtists";

pub struct Featuring {
    parts: Parts,
    song: String,
    names: Vec<String>,
    /// Their names leave the title once they are among the artists.
    leave_title: bool,
    is_folded: bool,
    /// The file is being written.
    is_busy: bool,
}

impl Featuring {
    pub fn new(song: &str, parts: &Parts) -> Self {
        let (parts, song) = (parts.clone(), song.to_owned());
        Self { parts, song, names: Vec::new(), leave_title: true, is_folded: false, is_busy: false }
    }

    /// The artists the title names; none when nothing is to be suggested.
    pub fn show(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        self.names = names;
        cx.notify();
    }

    fn ignore(&mut self, cx: &mut Context<Self>) {
        self.names.clear();
        self.parts.shelf.update(cx, |shelf, _| shelf.ignore(IGNORED, &self.song));
        if let Some(live) = self.parts.live(cx) {
            live.remember(IGNORED, None, &self.song);
        }
        let said = cx.global::<Words>().t("notifications.suggestionIgnored");
        self.parts.tell(notice("suggestionIgnored", said).icon("do_not_disturb_on"), cx);
        cx.notify();
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let (song, names, leave_title) = (self.song.clone(), self.names.clone(), self.leave_title);
        self.is_busy = true;
        cx.notify();
        let this = cx.weak_entity();
        self.parts.work(
            "add artists to a song",
            cx,
            move |host| tags_cmd::artist_resolve_featuring(host.clone(), host.app(), song, names, Some(leave_title)),
            move |done, parts, cx| {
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
                // 3.0.5 said nothing when the file could not be written.
                let (said, mark) = match failed {
                    Some(reason) => (format!("{} {reason}", words.t("common.somethingWentWrong")).into(), "error"),
                    None => (words.t("common.featArtistSuggestionResolved"), "done"),
                };
                parts.tell(notice("FeatArtistsSuggestion", said).icon(mark), cx);
            },
        );
    }
}

impl Render for Featuring {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let page = div();
        if self.names.is_empty() {
            return page;
        }
        let words = cx.global::<Words>().clone();
        let fold = cx.listener(|this, _, _, cx| {
            this.is_folded = !this.is_folded;
            cx.notify();
        });
        let suggestion = card("feat-fold".into(), self.is_folded, fold, cx);
        if self.is_folded {
            return page.pt(tw(8.0)).child(suggestion);
        }
        let act = |id: &'static str, label: SharedString, mark: &'static str| {
            Button::new(id).label(label).icon(mark).variant(Variant::Outline).disabled(self.is_busy)
        };
        let add = words.count("featArtistsSuggestion.addArtistsToSong", self.names.len());
        let add = act("feat-add", add, "verified");
        let add = add.pending(self.is_busy).on_click(cx.listener(|this, _, _, cx| this.add(cx)));
        let (parts, page_of_tags) = (self.parts.clone(), Page::SongTags { id: self.song.clone() });
        let edit = act("feat-edit", words.t("featArtistsSuggestion.editInMetadataEditingPage"), "edit")
            .on_click(move |_, _, cx| parts.open(page_of_tags.clone(), cx));
        let ignore = act("feat-ignore", words.t("common.ignore"), "do_not_disturb_on")
            .on_click(cx.listener(|this, _, _, cx| this.ignore(cx)));
        let info = Button::new("feat-info").icon("info").tooltip(words.t("featArtistsSuggestion.modificationNotice"));
        let leave_title = Checkbox::new("feat-title", self.leave_title)
            .label(words.t("featArtistsSuggestion.featArtistsTitleReset"))
            .on_change(cx.listener(|this, is_on: &bool, _, cx| {
                this.leave_title = *is_on;
                cx.notify();
            }));
        let said = message("feat-line", "featArtistsSuggestion.message", &self.names, cx, |line, name| line.echo(name));
        let acts = div().mt(tw(3.0)).flex().flex_wrap().items_center().gap(tw(3.0));
        page.pt(tw(8.0)).child(
            suggestion
                .children(said.into_iter().map(|line| div().mt(tw(2.0)).child(line)))
                .child(div().my(tw(4.0)).child(leave_title))
                .child(acts.children([add, edit, ignore]).child(info)),
        )
    }
}

/// The artists named in a title after "feat" who are not among those of the song.
pub fn named_in(title: &str, artists: &[SharedString]) -> Vec<String> {
    let named = title.match_indices("feat").find_map(|(at, word)| {
        // Any sign after the word, then a space and the names up to a bracket.
        let rest = &title[at + word.len()..];
        let mut signs = rest.chars();
        signs.next();
        [signs.as_str(), rest].into_iter().find_map(|rest| {
            let names = rest.strip_prefix(' ')?.split(['\n', '\t', '(', ')']).next()?;
            (!names.is_empty()).then_some(names)
        })
    });
    let is_there = |name: &String| artists.iter().any(|artist| artist.trim().to_lowercase() == name.to_lowercase());
    separated(named.unwrap_or_default()).into_iter().filter(|name| !is_there(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::named_in;

    #[test]
    fn artists_are_found_in_a_title() {
        assert_eq!(named_in("Dawn (feat. Birch & Cedar)", &["Ash".into()]), ["Birch", "Cedar"]);
        assert_eq!(named_in("Dawn feat Birch (Live)", &["Ash".into()]), ["Birch"]);
        assert_eq!(named_in("Dawn (feat. birch)", &["Ash".into(), "Birch ".into()]), Vec::<String>::new());
        assert_eq!(named_in("Defeat", &[]), Vec::<String>::new());
        assert_eq!(named_in("", &[]), Vec::<String>::new());
    }
}
