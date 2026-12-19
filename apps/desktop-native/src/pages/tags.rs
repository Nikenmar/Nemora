//! `SongTagsEditingPage.tsx`: what the file of a song says of it, written by hand or found on the
//! internet, and written into the file.
//!
//! Three mistakes of 3.0.5 are not here: a picture found on the internet and the removal of one went
//! no further than the page, lyrics wiped out stayed, and the page promised to wait for the end of the
//! song, though the tags are written at once.

use std::path::PathBuf;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::lyrics as stored;
use nemora_core::tags::EDITABLE;
use nemora_i18n::{Component, Options, Own, Piece};

mod lyrics;
mod picker;

use super::PageView;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::Prompts;
use crate::parts::Parts;
use crate::playlists::{ask_picture, notice};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::Scroller;
use crate::primitives::{Button, Rich, TextField, Variant, icon, text, tracked};
use crate::prompts::{reset_tags, song_metadata};
use crate::selection::Kind;
use crate::shelf::{self, Changed};
use crate::tags::{self, Picture, SongTags, Tags, Taken, called, names};
use crate::theme::Tokens;
use crate::things::Thing;
use crate::words::Words;
use lyrics::{About, LyricsFields, Written};
use picker::{Chosen, Picker, Says, mismatch};

/// A field with one line of text.
#[derive(Clone, Copy)]
enum Line {
    Title,
    Year,
    Track,
    Composer,
}

const LINES: [Line; 4] = [Line::Title, Line::Year, Line::Track, Line::Composer];

impl Line {
    /// Its name, and the key of its words.
    fn names(self) -> (&'static str, &'static str) {
        match self {
            Line::Title => ("tags-title", "songTagsEditingPage.songName"),
            Line::Year => ("tags-year", "common.releasedYear"),
            Line::Track => ("tags-track", "common.albumTrackNo"),
            Line::Composer => ("tags-composer", "songTagsEditingPage.composer"),
        }
    }

    fn is_number(self) -> bool {
        matches!(self, Line::Year | Line::Track)
    }

    fn of(self, tags: &Tags) -> String {
        let number = |number: Option<i64>| number.map(|number| number.to_string()).unwrap_or_default();
        match self {
            Line::Title => tags.title.clone(),
            Line::Year => number(tags.year),
            Line::Track => number(tags.track.map(i64::from)),
            Line::Composer => tags.composer.clone(),
        }
    }

    fn write(self, text: String, tags: &mut Tags) {
        match self {
            Line::Title => tags.title = text,
            Line::Year => tags.year = text.parse().ok(),
            Line::Track => tags.track = text.parse().ok(),
            Line::Composer => tags.composer = text,
        }
    }
}

/// The names that are chosen, by their place among the pickers.
#[derive(Clone, Copy)]
enum Names {
    Artists,
    AlbumArtists,
    Album,
    Genres,
}

const NAMES: [Names; 4] = [Names::Artists, Names::AlbumArtists, Names::Album, Names::Genres];

impl Names {
    fn of(self, tags: &Tags) -> Vec<Thing> {
        match self {
            Names::Artists => tags.artists.clone(),
            Names::AlbumArtists => tags.album_artists.clone(),
            Names::Album => tags.album.iter().cloned().collect(),
            Names::Genres => tags.genres.clone(),
        }
    }

    fn write(self, chosen: Vec<Thing>, tags: &mut Tags) {
        match self {
            Names::Artists => tags.artists = chosen,
            Names::AlbumArtists => tags.album_artists = chosen,
            Names::Album => tags.album = chosen.into_iter().next(),
            Names::Genres => tags.genres = chosen,
        }
    }
}

/// Everything that is written in.
struct Form {
    lines: [Entity<InputState>; 4],
    names: [Entity<Picker>; 4],
    lyrics: Entity<LyricsFields>,
    /// Nothing was shown in it yet.
    is_new: bool,
}

pub struct TagsPage {
    parts: Parts,
    id: String,
    /// None until it is read, and when the library has it no more.
    song: Option<SongTags>,
    /// The tags as they are on the page.
    tags: Tags,
    form: Option<Form>,
    /// The tags were changed otherwise than in the form.
    is_unshown: bool,
    /// The library has changed since the song was read.
    is_stale: bool,
    is_saving: bool,
    reading: Task<()>,
    taking: Task<()>,
    scroll: Scroller,
}

impl PageView for TagsPage {}

impl TagsPage {
    pub fn new(id: &str, parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if batch.songs_structural || batch.song_lyrics {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.network, |_, _, cx| cx.notify()).detach();
        Self {
            parts: parts.clone(),
            id: id.to_owned(),
            song: None,
            tags: Tags::default(),
            form: None,
            is_unshown: false,
            is_stale: true,
            is_saving: false,
            reading: Task::ready(()),
            taking: Task::ready(()),
            scroll: Scroller::steady(),
        }
    }

    /// What was written and is not in the file, by the view's words.
    fn changed(&self) -> Vec<&'static str> {
        self.song.as_ref().map(|song| self.tags.changed(&song.tags)).unwrap_or_default()
    }

    /// Reads the file again; nothing written by then is lost.
    fn read(&mut self, cx: &mut Context<Self>) {
        self.is_stale = false;
        let (id, path) = (self.id.clone(), self.song.as_ref().map(|song| song.path.clone()));
        let shelf = self.parts.shelf.clone();
        self.reading = shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| tags::read(reader, &id, path),
            |page, song, cx| {
                if page.is_saving || !page.changed().is_empty() {
                    return;
                }
                match song {
                    Ok(Some(song)) => page.put(song.tags.clone(), Some(song), cx),
                    Ok(None) => log::info!("the song of the tag editor is gone"),
                    Err(error) => log::warn!("the tags of a song: {error}"),
                }
            },
        );
    }

    /// Puts these tags on the page.
    fn put(&mut self, tags: Tags, song: Option<SongTags>, cx: &mut Context<Self>) {
        self.tags = tags;
        if song.is_some() {
            self.song = song;
        }
        self.is_unshown = true;
        cx.notify();
    }

    fn make_form(&self, window: &mut Window, cx: &mut Context<Self>) -> Form {
        let words = cx.global::<Words>().clone();
        let lines = LINES.map(|line| {
            let placeholder = words.t(line.names().1);
            let is_number = |text: &str, _: &mut App| text.chars().all(|sign| sign.is_ascii_digit());
            let field = cx.new(|cx| {
                let field = InputState::new(window, cx).placeholder(placeholder);
                if line.is_number() { field.validate(is_number) } else { field }
            });
            cx.subscribe(&field, move |page: &mut Self, field, event: &InputEvent, cx| {
                if let InputEvent::Change = event {
                    line.write(field.read(cx).value().to_string(), &mut page.tags);
                    cx.notify();
                }
            })
            .detach();
            field
        });
        let names = NAMES.map(|names| {
            let (name, kind, label) = match names {
                Names::Artists => ("artists", Kind::Artists, "songTagsEditingPage.songArtists"),
                Names::AlbumArtists => ("album-artists", Kind::Artists, "common.albumArtists"),
                Names::Album => ("album", Kind::Albums, "songTagsEditingPage.albumName"),
                Names::Genres => ("genres", Kind::Genres, "common.genre_other"),
            };
            let picker = cx.new(|cx| Picker::new(name, kind, Says::of(kind, label), &self.parts, window, cx));
            cx.subscribe(&picker, move |page: &mut Self, _, Chosen(chosen), cx| {
                names.write(chosen.clone(), &mut page.tags);
                cx.notify();
            })
            .detach();
            picker
        });
        let lyrics = cx.new(|cx| LyricsFields::new(&self.parts, window, cx));
        cx.subscribe(&lyrics, |page: &mut Self, _, Written { is_synced, text }, cx| {
            let field = if *is_synced { &mut page.tags.synced } else { &mut page.tags.unsynced };
            field.clone_from(text);
            cx.notify();
        })
        .detach();
        Form { lines, names, lyrics, is_new: true }
    }

    /// Shows in the form what it does not have yet.
    fn fill(&mut self, form: &mut Form, seconds: f64, window: &mut Window, cx: &mut Context<Self>) {
        let tags = &self.tags;
        if std::mem::take(&mut self.is_unshown) {
            for (line, field) in LINES.iter().zip(&form.lines) {
                let text = line.of(tags);
                if *field.read(cx).value() != *text {
                    field.update(cx, |field, cx| field.set_value(text, window, cx));
                }
            }
            for (names, picker) in NAMES.iter().zip(&form.names) {
                picker.update(cx, |picker, cx| picker.show(names.of(tags), window, cx));
            }
            let is_first = std::mem::take(&mut form.is_new);
            form.lyrics.update(cx, |lyrics, cx| lyrics.show(tags, is_first, window, cx));
        }
        let warning = mismatch(tags.album.as_ref(), &tags.album_artists, cx.global::<Words>());
        let [_, album_artists, ..] = &form.names;
        album_artists.update(cx, |picker, cx| picker.warn(warning, cx));
        let about = About::of(&self.id, seconds, tags);
        form.lyrics.update(cx, |lyrics, cx| lyrics.set_about(about, cx));
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let Some(song) = self.song.clone().filter(|_| !self.is_saving && self.parts.live(cx).is_some()) else { return };
        self.is_saving = true;
        cx.notify();
        let (page, saved) = (cx.weak_entity(), self.tags.clone());
        let tags = saved.clone();
        let save = move |host: &nemora_shell::native::Native| tags::save(host, &song, &tags);
        self.parts.work("the tags of a song", cx, save, move |done, parts, cx| {
            if done.is_err() {
                let words = cx.global::<Words>().t("notifications.songDataUpdateFailed");
                parts.tell(notice("songDataUpdateFailed", words).icon("warning"), cx);
            }
            let _ = page.update(cx, |page, cx| {
                page.is_saving = false;
                if let (Ok(()), Some(song)) = (done, &mut page.song) {
                    // What was written meanwhile is still to be saved.
                    song.tags = saved;
                    page.is_stale = true;
                }
                cx.notify();
            });
        });
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let changed = self.changed();
        if changed.is_empty() {
            let words = cx.global::<Words>().t("notifications.noSongDataEdits");
            return self.parts.tell(notice("songDataUnedited", words), cx);
        }
        let page = cx.weak_entity();
        let question = reset_tags::prompt(changed, move |cx| {
            let _ = page.update(cx, |page, cx| {
                let given = page.song.as_ref().map(|song| song.tags.clone()).unwrap_or_default();
                page.put(given, None, cx);
            });
        });
        Prompts::show(question, window, cx);
    }

    fn search_online(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = cx.weak_entity();
        let take = move |taken: Taken, cx: &mut App| {
            let _ = page.update(cx, |page, cx| page.take(taken, cx));
        };
        let (title, artists) = (self.tags.title.clone(), names(&self.tags.artists));
        let dialog = song_metadata::prompt(title, artists, &self.parts, take, window, cx);
        Prompts::show(dialog, window, cx);
    }

    /// Puts what the internet says on the page, with what the library knows of those names.
    fn take(&mut self, taken: Taken, cx: &mut Context<Self>) {
        let shelf = self.parts.shelf.clone();
        let (artists, album, genres) = (taken.artists.clone(), taken.album.clone(), taken.genres.clone());
        let work = move |reader: &shelf::Reader| {
            let album = called(reader, Kind::Albums, &album.into_iter().collect::<Vec<_>>())?;
            Ok((called(reader, Kind::Artists, &artists)?, album, called(reader, Kind::Genres, &genres)?))
        };
        self.taking = shelf::ask(self, &shelf, cx, work, move |page, things, cx| {
            let (artists, album, genres) = match things {
                Ok(things) => things,
                Err(error) => return log::warn!("names from the internet: {error}"),
            };
            let mut tags = page.tags.clone();
            let Taken { title, year, lyrics, picture, .. } = taken;
            tags.title = title.unwrap_or(tags.title);
            tags.year = year.or(tags.year);
            tags.picture = picture.map(Picture::Online).unwrap_or(tags.picture);
            tags.album = album.into_iter().next().or(tags.album);
            if !artists.is_empty() {
                tags.artists = artists;
            }
            if !genres.is_empty() {
                tags.genres = genres;
            }
            match lyrics {
                Some(text) if stored::is_synced(&text) => tags.synced = text,
                Some(text) => tags.unsynced = text,
                None => {}
            }
            page.put(tags, None, cx);
        });
    }

    fn choose_picture(&mut self, cx: &mut Context<Self>) {
        let asked = ask_picture(cx);
        cx.spawn(async move |page, cx| {
            let Some(file) = asked.await else { return };
            let _ = page.update(cx, |page, cx| page.set_picture(Picture::File(file), cx));
        })
        .detach();
    }

    fn set_picture(&mut self, picture: Picture, cx: &mut Context<Self>) {
        self.tags.picture = picture;
        cx.notify();
    }

    /// `SongArtwork.tsx`.
    fn artwork(&self, song: &SongTags, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let shade = Rgba { a: 0.5, ..cx.global::<Tokens>().shade };
        let (online, file): (_, Option<PathBuf>) = match &self.tags.picture {
            Picture::Own => (None, song.cover.clone()),
            Picture::Removed => (None, None),
            Picture::File(file) => (None, Some(file.clone())),
            Picture::Online(online) => (Some(online), None),
        };
        let has_picture = online.is_some() || file.is_some();
        // Without a picture in the file there is nothing to take out of it.
        let removed = if song.cover.is_some() { Picture::Removed } else { Picture::Own };
        let picture = self.parts.covers.online_picture(online, file.as_deref(), Stock::Song, css(12.0));
        let on_picture = |button: Button| div().rounded_full().bg(shade).child(button.variant(Variant::OnMedia));
        let edit = Button::new("tags-picture-edit")
            .icon("edit")
            .tooltip(words.t("songTagsEditingPage.editArtwork"))
            .on_click(cx.listener(|page, _, _, cx| page.choose_picture(cx)));
        let remove = Button::new("tags-picture-remove")
            .icon("delete")
            .tooltip(words.t("songTagsEditingPage.removeArtwork"))
            .on_click(cx.listener(move |page, _, _, cx| page.set_picture(removed.clone(), cx)));
        let mut square = div().w_full().child(picture);
        square.style().aspect_ratio = Some(1.0);
        // It gives way a little where the two halves of the head are wider than the page.
        div().relative().min_w_0().size(css(160.0)).mr(tw(8.0)).child(square).child(
            div()
                .absolute()
                .inset_0()
                .px(tw(4.0))
                .flex()
                .items_center()
                .justify_around()
                .child(on_picture(edit))
                .when(has_picture, |d| d.child(on_picture(remove))),
        )
    }

    fn head(&self, song: &SongTags, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let is_online = self.parts.network.read(cx).is_online();
        let file = song.path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let title = if self.tags.title.trim().is_empty() { file } else { self.tags.title.clone() };
        let artists = match self.tags.artists.as_slice() {
            [] => words.t("common.unknownArtist"),
            artists => names(artists).join(", ").into(),
        };
        let album = self.tags.album.as_ref().map(|album| album.title.clone());
        let search = Button::new("tags-search")
            .icon("download")
            .label(words.t("songTagsEditingPage.searchMetadataOnInternet"))
            .gap(16.0)
            .disabled(!is_online || self.tags.title.trim().is_empty())
            .when(!is_online, |button| button.tooltip(words.t("common.noInternet")))
            .on_click(cx.listener(|page, _, window, cx| page.search_online(window, cx)));
        div().mb(tw(12.0)).flex().child(self.artwork(song, cx)).child(
            div()
                .w(relative(0.7))
                .min_w_0()
                .flex()
                .flex_col()
                .justify_center()
                .child(text(title, 36.0, 40.0, 400.0, t.ink).mb(tw(2.0)).whitespace_normal())
                .child(text(artists, 16.0, 24.0, 400.0, t.ink).whitespace_normal())
                .children(album.map(|album| cut(text(album, 16.0, 24.0, 400.0, t.ink))))
                .child(div().mt(tw(4.0)).flex().child(search)),
        )
    }

    /// Two things of the form side by side.
    fn pair(left: impl IntoElement, right: impl IntoElement) -> Div {
        let half = |thing: AnyElement| div().flex_1().min_w_0().child(thing);
        div().flex().gap(tw(8.0)).child(half(left.into_any_element())).child(half(right.into_any_element()))
    }

    fn fields(&self, form: &Form, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>());
        let line = |at: usize| {
            let (id, key) = LINES[at].names();
            let field = TextField::new(id, &form.lines[at]).form();
            div()
                .max_w(css(672.0))
                .child(text(words.t(key), 16.0, 24.0, 400.0, t.ink))
                .child(div().mt(tw(2.0)).w(relative(0.9)).child(field))
        };
        let [artists, album_artists, album, genres] = form.names.clone();
        let rule = || div().w(relative(0.95)).h(px(1.0)).bg(t.surface_2);
        div()
            .flex()
            .flex_col()
            .gap(tw(8.0))
            .child(Self::pair(line(0), line(1)))
            .child(Self::pair(artists, album_artists))
            .child(Self::pair(album, genres))
            .child(Self::pair(line(3), line(2)))
            .child(rule())
            .child(form.lyrics.clone())
            .child(rule())
    }

    fn buttons(&self, is_same: bool, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let save = Button::new("tags-save")
            .icon("save")
            .label(words.t("songTagsEditingPage.saveTags"))
            .disabled(is_same || self.is_saving)
            .pending(self.is_saving)
            .on_click(cx.listener(|page, _, _, cx| page.save(cx)));
        let reset = Button::new("tags-reset")
            .icon("restart_alt")
            .label(words.t("resetTagsToDefaultPrompt.resetToDefault"))
            .disabled(is_same || self.is_saving)
            .on_click(cx.listener(|page, _, window, cx| page.reset(window, cx)));
        div().mt(tw(4.0)).p(tw(4.0)).flex().gap(tw(4.0)).child(save).child(reset)
    }

    /// The file is of a format whose tags are not written.
    fn unsupported(&self, song: &SongTags, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let file = song.path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let marks = ["P1", "P2", "Format", "SupportedFormat"].map(|name| Component { name, own: Own::Nothing });
        let key = "songTagsEditingPage.saveTagsNotSupportedDescription";
        let pieces = words.catalog().trans(key, &Options::new(), Some(&marks));
        let says = said(&pieces, Rich::new("tags-unsupported", 16.0, 24.0), &song.format());
        let navigation = self.parts.navigation.clone();
        let back = Button::new("tags-back")
            .icon("arrow_back")
            .label(words.t("common.goBack"))
            .on_click(move |_, _, cx| navigation.update(cx, |navigation, cx| navigation.back(cx)));
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .text_center()
            .child(icon("campaign", 60.0, false, t.ink))
            .child(text(words.t("songTagsEditingPage.saveTagsNotSupportedTitle"), 24.0, 32.0, 400.0, t.ink).mt(tw(2.0)))
            .child(text(file, 12.0, 16.0, 300.0, t.ink).mt(tw(4.0)).opacity(0.5))
            .child(div().mt(tw(2.0)).px(tw(8.0)).font_weight(FontWeight(300.0)).child(says))
            .child(div().mt(tw(4.0)).child(back))
    }
}

/// The words about formats, with the names of the formats in them.
fn said(pieces: &[Piece], words: Rich, format: &str) -> Rich {
    pieces.iter().fold(words, |words, piece| match piece {
        Piece::Text(said) => words.plain(said),
        Piece::Component { name, children } | Piece::Element { name, children } => match name.as_ref() {
            "Format" => words.echo(format),
            "SupportedFormat" => words.echo(&EDITABLE.join(", ")),
            name => {
                let words = if name == "P2" { words.plain("\n") } else { words };
                said(children.as_deref().unwrap_or_default(), words, format)
            }
        },
    })
}

impl Render for TagsPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale && !self.is_saving && self.changed().is_empty() {
            self.read(cx);
        }
        let page = div().id("tag-editor").debug_selector(|| "tag-editor".into()).size_full();
        let Some(song) = self.song.take() else { return page };
        let page = if song.is_editable() {
            let mut form = self.form.take().unwrap_or_else(|| self.make_form(window, cx));
            self.fill(&mut form, song.seconds, window, cx);
            let is_same = self.tags.changed(&song.tags).is_empty();
            let title = cx.global::<Words>().t("songTagsEditingPage.songMetadataEditor");
            let title = tracked(text(title, 30.0, 34.0, 600.0, cx.global::<Tokens>().ink), -0.01).mb(tw(8.0));
            let content = div()
                .pl(css(26.0))
                .pr(tw(4.0))
                .pt(tw(5.0))
                .child(title)
                .child(self.head(&song, cx))
                .child(self.fields(&form, cx))
                .child(self.buttons(is_same, cx));
            self.form = Some(form);
            page.child(self.scroll.show("tags-scroll", content, cx))
        } else {
            page.child(self.unsupported(&song, cx))
        };
        self.song = Some(song);
        page
    }
}

#[cfg(test)]
mod tests {
    use super::{LINES, Line, NAMES};
    use crate::selection::Kind;
    use crate::tags::Tags;
    use crate::things::Thing;

    #[test]
    fn what_is_written_in_a_field_is_read_back() {
        let mut tags = Tags::default();
        for (line, text) in LINES.iter().zip(["Title", "1999", "7", "Cedar"]) {
            line.write(text.to_owned(), &mut tags);
            assert_eq!(line.of(&tags), text);
        }
        assert_eq!((tags.year, tags.track), (Some(1999), Some(7)));
        Line::Year.write(String::new(), &mut tags);
        assert_eq!(tags.year, None, "an emptied year is none, not 0");
    }

    #[test]
    fn every_picker_has_its_own_names() {
        let mut tags = Tags::default();
        for (at, names) in NAMES.iter().enumerate() {
            names.write(vec![Thing::unknown(Kind::Artists, format!("{at}"))], &mut tags);
        }
        let titles = NAMES.map(|names| names.of(&tags)[0].title.to_string());
        assert_eq!(titles, ["0", "1", "2", "3"]);
    }
}
