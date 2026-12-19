//! `SongArtistsInput.tsx`, `SongAlbumArtistInput.tsx`, `SongAlbumInput.tsx` and
//! `SongGenresInput.tsx`: the artists, the album or the genres of a song, taken from the library or
//! named anew.

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::Options;

use crate::css::{css, css_line, tw};
use crate::fonts::SANS;
use crate::parts::Parts;
use crate::primitives::balanced::longest_word;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::scrollbar::{ROOM, scrollbar};
use crate::primitives::{Button, TextField, icon, text};
use crate::search::all_things;
use crate::selection::Kind;
use crate::shelf;
use crate::tags::names;
use crate::theme::Tokens;
use crate::things::Thing;
use crate::words::Words;

/// The most that is offered of what a search finds.
const MOST: usize = 50;

/// What is chosen now.
pub struct Chosen(pub Vec<Thing>);

/// The words of a picker, by the view's names for them; the view has the last one in English alone.
pub struct Says {
    pub label: &'static str,
    search: &'static str,
    add: &'static str,
    nothing: &'static str,
}

impl Says {
    pub fn of(kind: Kind, label: &'static str) -> Self {
        let (search, add, nothing) = match kind {
            Kind::Albums => ("searchForAlbums", "addNewAlbum", "No album selected for this song."),
            Kind::Genres => ("searchForGenres", "addNewGenre", "No genres selected for this song."),
            _ => ("searchForArtists", "addNewArtist", "No artists selected for this song."),
        };
        Self { label, search, add, nothing }
    }
}

pub struct Picker {
    parts: Parts,
    /// Tells this one from the others of the page.
    name: &'static str,
    kind: Kind,
    says: Says,
    chosen: Vec<Thing>,
    /// What does not agree in what is chosen.
    warning: Option<SharedString>,
    input: Entity<InputState>,
    found: Vec<Thing>,
    searching: Task<()>,
    scroll: ScrollHandle,
}

impl EventEmitter<Chosen> for Picker {}

/// What is searched for, without the spaces around it.
fn keyword(input: &Entity<InputState>, cx: &App) -> String {
    input.read(cx).value().trim().to_owned()
}

/// `chosen` with `thing` at the end; an album takes the place of the one before.
fn with(chosen: &[Thing], thing: Thing, kind: Kind) -> Vec<Thing> {
    let is_kept = |one: &&Thing| kind != Kind::Albums && one.title != thing.title;
    let mut chosen: Vec<Thing> = chosen.iter().filter(is_kept).cloned().collect();
    chosen.push(thing);
    chosen
}

/// The one of `found` with this name in any letters, or a new one.
fn named(found: &[Thing], name: &str, kind: Kind) -> Thing {
    let is_it = |thing: &&Thing| thing.title.to_lowercase() == name.to_lowercase();
    found.iter().find(is_it).cloned().unwrap_or_else(|| Thing::unknown(kind, name.to_owned()))
}

impl Picker {
    pub fn new(
        name: &'static str,
        kind: Kind,
        says: Says,
        parts: &Parts,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let placeholder = cx.global::<Words>().t(&format!("songTagsEditingPage.{}", says.search));
        let input = cx.new(|cx| InputState::new(window, cx).placeholder(placeholder));
        cx.subscribe(&input, |picker: &mut Self, _, event: &InputEvent, cx| {
            if let InputEvent::Change = event {
                picker.search(cx);
            }
        })
        .detach();
        Self {
            parts: parts.clone(),
            name,
            kind,
            says,
            chosen: Vec::new(),
            warning: None,
            input,
            found: Vec::new(),
            searching: Task::ready(()),
            scroll: ScrollHandle::new(),
        }
    }

    /// Shows these, and looks for nothing.
    pub fn show(&mut self, chosen: Vec<Thing>, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen = chosen;
        self.clear(window, cx);
    }

    pub fn warn(&mut self, warning: Option<SharedString>, cx: &mut Context<Self>) {
        if self.warning != warning {
            self.warning = warning;
            cx.notify();
        }
    }

    fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.input.update(cx, |input, cx| input.set_value("", window, cx));
        self.found.clear();
        self.searching = Task::ready(());
        cx.notify();
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let (keyword, kind) = (keyword(&self.input, cx), self.kind);
        cx.notify();
        if keyword.is_empty() {
            self.found.clear();
            self.searching = Task::ready(());
            return;
        }
        let shelf = self.parts.shelf.clone();
        let work = move |reader: &shelf::Reader| all_things(reader, &keyword, kind);
        self.searching = shelf::ask(self, &shelf, cx, work, |picker, found, cx| {
            let mut found = found.unwrap_or_else(|error| {
                log::warn!("a search for tags: {error}");
                Vec::new()
            });
            found.truncate(MOST);
            picker.found = found;
            picker.scroll.set_offset(Point::default());
            cx.notify();
        });
    }

    fn choose(&mut self, mut thing: Thing, window: &mut Window, cx: &mut Context<Self>) {
        if self.kind == Kind::Albums {
            // This song is on it too now.
            thing.song_count += 1;
        }
        self.chosen = with(&self.chosen, thing, self.kind);
        cx.emit(Chosen(self.chosen.clone()));
        self.clear(window, cx);
    }

    fn remove(&mut self, name: &str, cx: &mut Context<Self>) {
        self.chosen.retain(|thing| thing.title != *name);
        cx.emit(Chosen(self.chosen.clone()));
        cx.notify();
    }

    fn id(&self, part: &str, name: &str) -> ElementId {
        format!("{}-{part}-{name}", self.name).into()
    }

    fn chip(&self, thing: &Thing, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = cx.global::<Tokens>().clone();
        let (id, name) = (self.id("remove", &thing.title), thing.title.clone());
        let focus = focus(&id, window, cx);
        let group: SharedString = format!("{}-chip-{name}", self.name).into();
        let is_pictured = self.kind != Kind::Genres;
        let selector = id.to_string();
        let close = div()
            .id(id)
            .debug_selector(|| selector)
            .relative()
            .flex_none()
            .size(css(32.0))
            .mr(css(if is_pictured { 8.0 } else { 6.0 }))
            .flex()
            .items_center()
            .justify_center()
            .rounded_full()
            .cursor_pointer()
            .track_focus(&focus.handle)
            .hover(|s| s.bg(t.glass_hover))
            .on_click(cx.listener(move |picker, _, _, cx| picker.remove(&name, cx)))
            .child(icon("close", 18.0, false, t.ink_dim))
            .when(is_pictured && !focus.visible, |d| d.opacity(0.0).group_hover(group.clone(), |s| s.opacity(1.0)))
            .children(focus.visible.then(|| outline(1.0, None, 0.0, window, cx)));
        // The picture stands where the button appears under the mouse.
        let picture = (is_pictured && !focus.visible).then(|| {
            let (online, cover) = (thing.online.as_ref(), thing.cover.as_deref());
            let picture = self.parts.covers.online_picture(online, cover, thing.stock, css(12.0));
            let place = div().id(SharedString::from(format!("{group}-picture"))).absolute().left(tw(3.0)).size(tw(6.0));
            place.group_hover(group.clone(), |s| s.opacity(0.0)).child(picture)
        });
        // As 3.0.5's pill (`w-fit`), one that has no room shrinks to its line and wraps its words.
        div()
            .group(group)
            .relative()
            .min_w_0()
            .max_w_full()
            .mb(tw(2.0))
            .mr(tw(2.0))
            .flex()
            .items_center()
            .px(tw(3.0))
            .py(tw(1.0))
            .rounded(css(16.0))
            .bg(t.accent)
            .children(picture)
            .child(close)
            .child(
                text(thing.title.clone(), 16.0, 24.0, 400.0, t.on_accent)
                    .whitespace_normal()
                    .text_center()
                    .min_w(narrowest(&thing.title, FontWeight::NORMAL, window)),
            )
    }

    /// An album is told of in more words than the others.
    fn card(&self, album: &Thing, window: &Window, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let artists = match album.artists.as_slice() {
            [] => words.t("common.unknownArtist"),
            artists => artists.join(", ").into(),
        };
        let count = words.count("common.songWithCount", album.song_count.max(1));
        let cover = self.parts.covers.picture(album.cover.as_deref(), album.stock, css(8.0));
        let name = album.title.clone();
        let small = |words: SharedString, weight| text(words, 12.0, 16.0, weight, t.on_accent);
        let close = Button::new(self.id("remove", &album.title))
            .icon("close")
            .on_click(cx.listener(move |picker, _, _, cx| picker.remove(&name, cx)));
        div()
            .flex()
            .items_center()
            .justify_between()
            .pl(tw(2.0))
            .pr(tw(4.0))
            .py(tw(1.0))
            .rounded(css(8.0))
            .bg(t.accent)
            .child(
                div().min_w_0().flex().items_center().child(div().flex_none().size(css(64.0)).child(cover)).child(
                    div()
                        .ml(tw(4.0))
                        .min_w(narrowest(&album.title, FontWeight::MEDIUM, window))
                        // A long name wraps between its words, as in 3.0.5.
                        .child(text(album.title.clone(), 16.0, 16.0, 500.0, t.on_accent).whitespace_normal())
                        .child(
                            div()
                                .flex()
                                .h(css(18.1))
                                .items_end()
                                .child(cut(small(artists, 500.0)))
                                .child(text("•", 16.0, 16.0, 400.0, t.on_accent).mx(tw(1.0)))
                                .child(small(count, 400.0).flex_none()),
                        ),
                ),
            )
            .child(div().ml(tw(2.0)).child(close))
    }

    fn chosen(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let t = cx.global::<Tokens>().clone();
        let chosen = div().p(tw(2.0));
        let warning = self.warning.clone().map(|words| warning(words, &t).mb(tw(2.0)).ml(tw(2.0)));
        match self.chosen.as_slice() {
            [] if warning.is_none() => {
                chosen.text_center().child(text(self.says.nothing, 16.0, 24.0, 400.0, t.ink_dim).whitespace_normal())
            }
            [album, ..] if self.kind == Kind::Albums => chosen.child(self.card(album, window, cx)),
            things => {
                let chips: Vec<Div> = things.iter().map(|thing| self.chip(thing, window, cx)).collect();
                chosen.flex().flex_wrap().children(chips).children(warning)
            }
        }
    }

    /// What a search finds, one under another.
    fn results(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        if self.found.is_empty() {
            return None;
        }
        let t = cx.global::<Tokens>().clone();
        let last = self.found.len() - 1;
        let rows: Vec<Stateful<Div>> = self
            .found
            .iter()
            .enumerate()
            .map(|(at, thing)| {
                let id = self.id("found", &thing.id);
                let (focus, selector) = (focus(&id, window, cx), id.to_string());
                let picture = (self.kind != Kind::Genres).then(|| {
                    let (online, cover) = (thing.online.as_ref(), thing.cover.as_deref());
                    let corner = css(if self.kind == Kind::Albums { 2.0 } else { 12.0 });
                    let picture = self.parts.covers.online_picture(online, cover, thing.stock, corner);
                    div().flex_none().size(tw(6.0)).mr(tw(4.0)).child(picture)
                });
                let chosen = thing.clone();
                div()
                    .id(id)
                    .debug_selector(|| selector)
                    .relative()
                    .flex()
                    .items_center()
                    .px(tw(4.0))
                    .when(self.kind == Kind::Genres, |d| d.pl(tw(6.0)))
                    .py(tw(2.0))
                    .when(at < last, |d| d.border_b(px(1.0)).border_color(t.surface_2))
                    .cursor_pointer()
                    .track_focus(&focus.handle)
                    .hover(|s| s.bg(t.surface_2))
                    .on_click(cx.listener(move |picker, _, window, cx| picker.choose(chosen.clone(), window, cx)))
                    .children(picture)
                    .child(cut(text(thing.title.clone(), 16.0, 24.0, 300.0, t.ink)))
                    .children(focus.visible.then(|| outline(-2.0, Some(8.0), 0.0, window, cx)))
            })
            .collect();
        let is_long = self.found.len() > 5;
        let list = div()
            .id(self.id("results", ""))
            .max_h(css(240.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .when(is_long, |d| d.pr(px(ROOM)))
            .children(rows);
        let bar = scrollbar("picker-scrollbar", &self.scroll, cx);
        Some(
            div()
                .relative()
                .mt(tw(4.0))
                .overflow_hidden()
                .rounded(css(12.0))
                .border(px(1.0))
                .border_color(t.surface_2)
                .child(list)
                .child(bar),
        )
    }

    /// Takes what is written as it is.
    fn add(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>());
        let name = keyword(&self.input, cx);
        if name.is_empty() {
            return None;
        }
        let key = format!("songTagsEditingPage.{}", self.says.add);
        let label = words.with(&key, &Options::new().text("name", name.clone()));
        let id = self.id("add", "");
        let selector = id.to_string();
        Some(
            div()
                .id(id)
                .debug_selector(|| selector)
                .mt(tw(4.0))
                .w_full()
                .h(css(32.0))
                .px(css(14.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(t.surface_2)
                .text_color(t.ink)
                .cursor_pointer()
                .hover(|s| s.bg(t.accent).text_color(t.on_accent))
                .on_click(cx.listener(move |picker, _, window, cx| {
                    let thing = named(&picker.found, &name, picker.kind);
                    picker.choose(thing, window, cx);
                }))
                .child(cut(crate::primitives::label(label, 13.0, 13.0, 500.0).line_height(css_line(19.5)))),
        )
    }
}

/// `text-sm font-medium text-echo` after an `error` sign.
pub fn warning(words: SharedString, t: &Tokens) -> Div {
    div()
        .flex()
        .items_center()
        .child(div().mr(tw(2.0)).child(icon("error", 20.0, false, t.echo)))
        .child(text(words, 14.0, 20.0, 500.0, t.echo).whitespace_normal().min_w_0())
}

impl Render for Picker {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let field = TextField::new(self.id("search", ""), &self.input).search();
        let boxed = div()
            .mt(tw(2.0))
            .w(relative(0.9))
            .p(tw(2.0))
            .rounded(css(12.0))
            .border(px(1.0))
            .border_color(t.surface_2)
            .child(self.chosen(window, cx))
            .child(div().mt(tw(4.0)).child(field))
            .children(self.results(window, cx))
            .children(self.add(cx));
        div().max_w(css(672.0)).child(text(words.t(self.says.label), 16.0, 24.0, 400.0, t.ink)).child(boxed)
    }
}

/// The album artists as the album's own songs have them, told against those of the song.
pub fn mismatch(album: Option<&Thing>, chosen: &[Thing], words: &Words) -> Option<SharedString> {
    let album = album.filter(|album| !album.artists.is_empty())?;
    let artists = album.artists.join(", ");
    if chosen.is_empty() {
        let options = Options::new().text("title", album.title.to_string()).text("artists", artists);
        return Some(words.with("songTagsEditingPage.albumArtistNotMentioned", &options));
    }
    let is_there = |artist: &SharedString| chosen.iter().any(|one| one.title == *artist);
    if album.artists.iter().all(is_there) {
        return None;
    }
    // "Selected album artists … don't match the album's …": the view filled them in the other way round.
    let options = Options::new()
        .text("albumTitle", album.title.to_string())
        .text("albumArtists", names(chosen).join(", "))
        .text("songAlbumArtists", artists);
    Some(words.with("songTagsEditingPage.songAlbumArtistMismatch", &options))
}

/// As CSS's flex item, a name that wraps is never narrower than its longest word: GPUI would break the word.
fn narrowest(name: &str, weight: FontWeight, window: &Window) -> Pixels {
    let font = Font { family: SANS.into(), weight, ..window.text_style().font() };
    longest_word(name, css(16.0), &font, window)
}

#[cfg(test)]
mod tests {
    use super::{named, with};
    use crate::selection::Kind;
    use crate::tags::names;
    use crate::things::Thing;

    fn artists(names: &[&'static str]) -> Vec<Thing> {
        names.iter().map(|name| Thing::unknown(Kind::Artists, *name)).collect()
    }

    #[test]
    fn a_thing_is_chosen_once_and_an_album_alone() {
        let chosen = artists(&["Ash", "Birch"]);
        let ash = Thing::unknown(Kind::Artists, "Ash");
        assert_eq!(names(&with(&chosen, ash, Kind::Artists)), ["Birch", "Ash"]);
        let dusk = Thing::unknown(Kind::Albums, "Dusk");
        assert_eq!(names(&with(&[Thing::unknown(Kind::Albums, "Dawn")], dusk, Kind::Albums)), ["Dusk"]);
    }

    #[test]
    fn a_name_in_other_letters_is_the_one_there_is() {
        let found = artists(&["Ash", "Ashes"]);
        assert_eq!(named(&found, "ash", Kind::Artists).title, "Ash");
        assert_eq!(named(&found, "cedar", Kind::Artists).title, "cedar");
    }
}
