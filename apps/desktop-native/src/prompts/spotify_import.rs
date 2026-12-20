//! `PlaylistsPage/SpotifyImportPrompt.tsx`: a public Spotify playlist brought in by its link. Its
//! tracks are found in the library, the doubtful ones are shown for a check, the missing ones are
//! listed to copy, and a playlist is made of what was found.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::*;
use nemora_app::net::PrivacyEntry;
use nemora_core::playlist_match::library;
use nemora_core::spotify::Playlist;
use nemora_i18n::Options;
use nemora_shell::native::Native;
use nemora_shell::spotify_import::{SpotifyPreview, SpotifyTrack, fetched, matched};
use nemora_shell::{Host, commands};

use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts};
use crate::navigation::Page;
use crate::online::Online;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::focus::{focus, outline};
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Size, TextField, Variant, icon, scrollbar, text};
use crate::shelf::{self, Reader};
use crate::theme::Tokens;
use crate::words::Words;

/// `!w-[44rem]`.
const WIDTH: f32 = 704.0;
/// The most of the window the list of the tracks takes (`max-h-[45vh]`).
const TALL: f32 = 0.45;
/// How a link begins.
const LINK: &str = "https://open.spotify.com/playlist/…";

/// Brings the playlist behind a link.
pub type Fetch = Arc<dyn Fn(&str) -> Result<Playlist, String> + Send + Sync>;

/// What was found behind the link, and its cover.
struct Found {
    preview: SpotifyPreview,
    cover: Option<Online>,
}

/// The tracks by how they were found, as their places in the playlist.
#[derive(Default)]
struct Groups {
    exact: Vec<usize>,
    likely: Vec<usize>,
    missing: Vec<usize>,
}

impl Groups {
    fn of(tracks: &[SpotifyTrack]) -> Self {
        let mut groups = Self::default();
        for (at, track) in tracks.iter().enumerate() {
            let group = match (&track.song_id, track.confidence.as_deref()) {
                (None, _) => &mut groups.missing,
                (_, Some("likely")) => &mut groups.likely,
                _ => &mut groups.exact,
            };
            group.push(at);
        }
        groups
    }
}

struct SpotifyImport {
    link: Entity<InputState>,
    name: Entity<InputState>,
    found: Option<Found>,
    groups: Groups,
    /// The doubtful ones the user turned down.
    declined: HashSet<usize>,
    /// Whether those found for sure are shown.
    shows_exact: bool,
    error: Option<SharedString>,
    is_looking: bool,
    is_making: bool,
    looking: Task<()>,
    scroll: ScrollHandle,
    fetch: Fetch,
    parts: Parts,
}

/// The dialog, with the keyboard in the field for the link.
pub fn new(parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let is_offline = parts.live(cx).is_some_and(|live| live.is_offline());
    let fetch = move |link: &str| if is_offline { Err("offline".into()) } else { fetched(link) };
    from(Arc::new(fetch), parts, window, cx)
}

/// The same, with the playlists brought by `fetch`.
pub fn from(fetch: Fetch, parts: &Parts, window: &mut Window, cx: &mut App) -> Prompt {
    let view = cx.new(|cx| {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder(LINK));
        let name = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe_in(&link, window, |prompt: &mut SpotifyImport, _, event: &InputEvent, window, cx| match event {
            InputEvent::PressEnter { .. } => prompt.look_up(window, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.observe(&name, |_, _, cx| cx.notify()).detach();
        SpotifyImport {
            link,
            name,
            found: None,
            groups: Groups::default(),
            declined: HashSet::new(),
            shows_exact: false,
            error: None,
            is_looking: false,
            is_making: false,
            looking: Task::ready(()),
            scroll: ScrollHandle::new(),
            fetch,
            parts: parts.clone(),
        }
    });
    let link = view.read(cx).link.clone();
    Prompt::new(move |_, _| view.clone())
        .width(WIDTH)
        .focusing(move |window, cx| link.update(cx, |link, cx| link.focus(window, cx)))
}

/// A title and who it is by, in one line.
fn credit(title: &str, artists: &[String]) -> String {
    let parts = [title, &artists.join(", ")].map(str::to_owned);
    parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" — ")
}

/// Makes the playlist and gives its id.
fn make(host: &Native, name: String, songs: Vec<String>, cover: Option<Online>) -> Result<String, Option<String>> {
    // A cover that does not come leaves the playlist with its usual one.
    let cover = cover.and_then(|cover| {
        cover.fetched().inspect_err(|error| log::warn!("the cover of a Spotify playlist: {error}")).ok()
    });
    let cover = cover.map(|file: PathBuf| file.to_string_lossy().into_owned());
    let made = commands::playlist_create(host.clone(), host.app(), name, Some(songs), cover).map_err(Some)?;
    let id = made["playlist"]["playlistId"].as_str().filter(|_| made["success"].as_bool() == Some(true));
    id.map(str::to_owned).ok_or_else(|| made["message"].as_str().map(str::to_owned))
}

impl SpotifyImport {
    fn written(field: &Entity<InputState>, cx: &App) -> String {
        field.read(cx).value().trim().to_owned()
    }

    fn look_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = Self::written(&self.link, cx);
        if link.is_empty() || self.is_looking {
            return;
        }
        (self.is_looking, self.error) = (true, None);
        cx.notify();
        let (fetch, shelf) = (self.fetch.clone(), self.parts.shelf.clone());
        let window = window.window_handle();
        let read = move |reader: &Reader| {
            let playlist = fetch(&link)?;
            let preview = matched(reader.db(library)?, playlist);
            let cover = preview.cover_url.as_deref().map(|url| reader.online(url).under(PrivacyEntry::Spotify));
            Ok(Found { preview, cover })
        };
        self.looking = shelf::ask(self, &shelf, cx, read, move |prompt, found, cx| {
            prompt.is_looking = false;
            cx.notify();
            match found {
                Ok(found) => {
                    let (name, title) = (prompt.name.clone(), found.preview.name.clone());
                    // The window is being drawn or handles the key that asked.
                    cx.defer(move |cx| {
                        let _ = window.update(cx, |_, window, cx| {
                            name.update(cx, |name, cx| name.set_value(title, window, cx));
                        });
                    });
                    prompt.groups = Groups::of(&found.preview.tracks);
                    prompt.declined.clear();
                    prompt.scroll.set_offset(Point::default());
                    prompt.found = Some(found);
                }
                Err(error) => (prompt.found, prompt.error) = (None, Some(error.into())),
            }
        });
    }

    /// The songs of the new playlist, each once.
    fn chosen(&self) -> Vec<String> {
        let tracks = self.found.iter().flat_map(|found| found.preview.tracks.iter().enumerate());
        let mut seen = HashSet::new();
        tracks
            .filter(|(at, _)| !self.declined.contains(at))
            .filter_map(|(_, track)| track.song_id.clone())
            .filter(|song| seen.insert(song.clone()))
            .collect()
    }

    fn create(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (name, songs) = (Self::written(&self.name, cx), self.chosen());
        let Some(found) = self.found.as_ref().filter(|_| !self.is_making && !songs.is_empty() && !name.is_empty())
        else {
            return;
        };
        let (cover, count, called) = (found.cover.clone(), songs.len(), name.clone());
        (self.is_making, self.error) = (true, None);
        cx.notify();
        let (prompt, window) = (cx.weak_entity(), window.window_handle());
        let make = move |host: &Native| Ok(make(host, called, songs, cover));
        self.parts.work("a playlist from Spotify", cx, make, move |made, parts, cx| {
            let words = cx.global::<Words>();
            let id = match made.unwrap_or_else(|error| Err(Some(error))) {
                Ok(id) => id,
                Err(why) => {
                    let why = why.map_or_else(|| words.t("spotifyImport.createFailed"), SharedString::from);
                    let _ = prompt.update(cx, |prompt, cx| {
                        (prompt.is_making, prompt.error) = (false, Some(why));
                        cx.notify();
                    });
                    return;
                }
            };
            let about = Options::new().text("name", &name).count(count as f64);
            let said = notice("spotifyImported", words.with("spotifyImport.created", &about));
            parts.tell(said.icon("playlist_add"), cx);
            // A dialog that was closed meanwhile leaves the user where they are.
            if prompt.upgrade().is_some() {
                let _ = window.update(cx, |_, window, cx| Prompts::dismiss(window, cx));
                parts.open(Page::Playlist { id }, cx);
            }
        });
    }

    fn copy_missing(&self, cx: &mut App) {
        let Some(found) = &self.found else { return };
        let line = |at: &usize| credit(&found.preview.tracks[*at].title, &found.preview.tracks[*at].artists);
        let missing: Vec<String> = self.groups.missing.iter().map(line).collect();
        cx.write_to_clipboard(ClipboardItem::new_string(missing.join("\n")));
        let mut said = notice("spotifyMissingCopied", cx.global::<Words>().t("spotifyImport.copied"));
        said.duration = Some(std::time::Duration::from_secs(3));
        self.parts.tell(said, cx);
    }

    /// One track and, when found, the library's song beside it.
    fn row(&self, at: usize, t: &Tokens, cx: &mut Context<Self>) -> Div {
        let Some(track) = self.found.as_ref().map(|found| &found.preview.tracks[at]) else { return div() };
        let check = (track.confidence.as_deref() == Some("likely")).then(|| {
            let prompt = cx.weak_entity();
            let check = Checkbox::new(("spotify-likely", at), !self.declined.contains(&at));
            check.on_change(move |is_same, _, cx| {
                let _ = prompt.update(cx, |prompt, cx| {
                    if *is_same {
                        prompt.declined.remove(&at)
                    } else {
                        prompt.declined.insert(at)
                    };
                    cx.notify();
                });
            })
        });
        let song = track.song_id.as_ref().map(|_| {
            let title = track.library_title.as_deref().unwrap_or_default();
            let song = text(credit(title, &track.library_artists), 12.0, 16.0, 400.0, t.ink_dim);
            let arrow = icon("arrow_forward", 16.0, false, t.ink_dim);
            div().flex_1().min_w_0().flex().items_center().justify_end().gap(tw(1.0)).child(arrow).child(cut(song))
        });
        let lit = t.surface_2;
        div()
            .flex()
            .min_w_0()
            .items_center()
            .gap(tw(3.0))
            .rounded(css(8.0))
            .px(tw(2.0))
            .py(tw(1.5))
            .hover(move |row| row.bg(lit))
            .children(check)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(cut(text(track.title.clone(), 13.5, 18.0, 400.0, t.ink)))
                    .child(cut(text(track.artists.join(", "), 12.0, 16.0, 400.0, t.ink_dim))),
            )
            .children(song)
    }

    fn rows(&self, group: &[usize], t: &Tokens, cx: &mut Context<Self>) -> Div {
        div().children(group.iter().map(|at| self.row(*at, t, cx)).collect::<Vec<_>>())
    }

    /// The playlist as Spotify shows it: its cover, its name to be changed, and what was found.
    fn about(&self, found: &Found, t: &Tokens, words: &Words) -> Div {
        let cover = self.parts.covers.online_picture(found.cover.as_ref(), None, Stock::Playlist, css(6.0));
        let shadow = BoxShadow {
            color: Hsla { a: 0.35, ..black() },
            offset: point(px(0.0), css(4.0)),
            blur_radius: css(14.0),
            spread_radius: px(0.0),
            inset: false,
        };
        let groups = &self.groups;
        let counts = [
            Some(words.count("spotifyImport.foundCount", groups.exact.len())),
            (!groups.likely.is_empty()).then(|| words.count("spotifyImport.likelyCount", groups.likely.len())),
            Some(words.count("spotifyImport.missingCount", groups.missing.len())),
        ];
        let quiet = |words: SharedString| text(words, 12.0, 16.0, 400.0, t.ink_dim);
        div()
            .flex()
            .items_center()
            .gap(tw(4.0))
            .child(div().flex_none().size(tw(20.0)).rounded(css(6.0)).shadow(vec![shadow]).child(cover))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(TextField::new("spotify-name", &self.name).of_title())
                    .children(found.preview.owner.clone().map(|owner| cut(quiet(owner.into())).px(tw(1.0))))
                    .child(
                        div()
                            .mt(tw(1.0))
                            .flex()
                            .flex_wrap()
                            .gap_x(tw(4.0))
                            .px(tw(1.0))
                            .children(counts.into_iter().flatten().map(quiet)),
                    ),
            )
    }

    fn lists(&self, t: &Tokens, words: &Words, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let heading = |words: SharedString| text(words, 13.5, 18.0, 500.0, t.ink);
        let groups = &self.groups;
        let likely = (!groups.likely.is_empty()).then(|| {
            let hint = text(words.t("spotifyImport.likelyHint"), 12.0, 16.0, 400.0, t.ink_dim);
            div()
                .child(heading(words.t("spotifyImport.likelyTitle")).mb(tw(1.0)))
                .child(hint.whitespace_normal().mb(tw(1.0)))
                .child(self.rows(&groups.likely, t, cx))
        });
        let missing = (!groups.missing.is_empty()).then(|| {
            let copy = Button::new("spotify-copy-missing")
                .label(words.t("spotifyImport.copyMissing"))
                .icon("content_copy")
                .size(Size::Small)
                .on_click(cx.listener(|prompt, _, _, cx| prompt.copy_missing(cx)));
            let head = div().mb(tw(1.0)).flex().items_center().justify_between().gap(tw(2.0));
            div().child(head.child(heading(words.t("spotifyImport.missingTitle"))).child(copy)).child(self.rows(
                &groups.missing,
                t,
                cx,
            ))
        });
        let exact = (!groups.exact.is_empty()).then(|| {
            let id = ElementId::from("spotify-found");
            let focus = focus(&id, window, cx);
            let ring = focus.visible.then(|| outline(2.0, Some(4.0), 0.0, window, cx));
            let mark = if self.shows_exact { "expand_less" } else { "expand_more" };
            let head = div()
                .id(id)
                .debug_selector(|| "spotify-found".into())
                .track_focus(&focus.handle)
                .relative()
                .flex()
                .items_center()
                .gap(tw(1.0))
                .cursor_pointer()
                .on_click(cx.listener(|prompt, _, _, cx| {
                    prompt.shows_exact = !prompt.shows_exact;
                    cx.notify();
                }))
                .child(icon(mark, 20.0, false, t.ink))
                .child(heading(words.count("spotifyImport.foundTitle", groups.exact.len())))
                .children(ring);
            let rows = self.shows_exact.then(|| self.rows(&groups.exact, t, cx).mt(tw(1.0)));
            div().child(div().flex().child(head)).children(rows)
        });
        div().flex().flex_col().gap(tw(4.0)).children(likely).children(missing).children(exact)
    }
}

impl Render for SpotifyImport {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let quiet = |words: SharedString| text(words, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal();
        let head = div()
            .child(text(words.t("spotifyImport.title"), 20.0, 26.0, 600.0, t.ink))
            .child(quiet(words.t("spotifyImport.description")).mt(tw(1.0)));
        let find = Button::new("spotify-find")
            .label(words.t("spotifyImport.find"))
            .icon("search")
            .variant(Variant::Primary)
            .disabled(self.is_looking || Self::written(&self.link, cx).is_empty())
            .pending(self.is_looking)
            .on_click(cx.listener(|prompt, _, window, cx| prompt.look_up(window, cx)));
        let link = div().flex_1().min_w_0().child(TextField::new("spotify-link", &self.link).of_link());
        let content = div()
            .w_full()
            .flex()
            .flex_col()
            .gap(tw(5.0))
            .child(head)
            .child(div().flex().items_start().gap(tw(2.0)).child(link).child(find))
            .children(self.error.clone().map(|why| {
                let why = text(why, 12.0, 16.0, 400.0, t.danger).whitespace_normal();
                why.debug_selector(|| "spotify-error".into())
            }));
        let Some(found) = &self.found else { return content };
        let is_cut = found.preview.may_be_cut.then(|| {
            let said = quiet(words.t("spotifyImport.mayBeCut")).flex_1().min_w_0();
            let mark = icon("info", 18.0, false, t.warning);
            div()
                .flex()
                .gap(tw(1.5))
                .rounded(css(8.0))
                .bg(t.surface_2)
                .px(tw(3.0))
                // The icon makes its line taller in a browser.
                .py(css(9.2))
                .child(mark)
                .child(said)
        });
        let count = self.chosen().len();
        let is_ready = count > 0 && !Self::written(&self.name, cx).is_empty();
        let create = Button::new("spotify-create")
            .label(words.count("spotifyImport.create", count))
            .icon("playlist_add")
            .variant(Variant::Primary)
            .disabled(self.is_making || !is_ready)
            .pending(self.is_making)
            .on_click(cx.listener(|prompt, _, window, cx| prompt.create(window, cx)));
        let about = self.about(found, &t, &words);
        let lists = self.lists(&t, &words, window, cx);
        let is_long = self.scroll.max_offset().y >= scrollbar::LEAST;
        let list = div()
            .id("spotify-tracks")
            .max_h(window.viewport_size().height * TALL)
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .pr(tw(1.0) + if is_long { px(scrollbar::ROOM) } else { px(0.0) })
            .child(lists);
        let bar = scrollbar::scrollbar("spotify-tracks-scrollbar", &self.scroll, cx);
        let lists = div().relative().child(list).child(bar);
        content.child(about).children(is_cut).child(lists).child(div().flex().justify_end().child(create))
    }
}
