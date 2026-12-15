//! The pictures of the artists beside the song that plays (Settings, "Show artist artworks near song
//! controls"), for the bar and the full screen.

use gpui_kit::*;

use crate::covers::Stock;
use crate::css::tw;
use crate::deck::Deck;
use crate::navigation::Page;
use crate::online::Online;
use crate::parts::Parts;
use crate::shelf::{self, Changed, Shelf};
use crate::theme::Tokens;

/// No more of them than this, and only of the artists named first.
const MOST: usize = 2;
/// Below this width of the window there is no room for them (`lg`).
const LEAST_WIDTH: f32 = 1024.0;

pub struct Faces {
    deck: Entity<Deck>,
    shelf: Entity<Shelf>,
    /// The artists asked about.
    artists: Vec<String>,
    /// Those who have a picture.
    shown: Vec<(String, Online)>,
    asking: Option<Task<()>>,
}

impl Faces {
    pub fn new(deck: Entity<Deck>, shelf: Entity<Shelf>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deck, |faces, _, cx| faces.follow(false, cx)).detach();
        cx.subscribe(&shelf, |faces, _, Changed(batch), cx| {
            if batch.has("artists/artworks") {
                faces.follow(true, cx);
            }
        })
        .detach();
        let mut faces = Self { deck, shelf, artists: Vec::new(), shown: Vec::new(), asking: None };
        faces.follow(false, cx);
        faces
    }

    fn follow(&mut self, is_changed: bool, cx: &mut Context<Self>) {
        let bar = self.deck.read(cx).bar();
        let artists: Vec<String> = match &bar.song {
            Some(song) if bar.preferences.shows_faces => song.artists.iter().take(MOST).cloned().collect(),
            _ => Vec::new(),
        };
        if artists == self.artists && !is_changed {
            return;
        }
        self.artists.clone_from(&artists);
        if artists.is_empty() {
            self.asking = None;
            self.put(Vec::new(), cx);
            return;
        }
        let shelf = self.shelf.clone();
        self.asking = Some(shelf::ask(
            self,
            &shelf,
            cx,
            move |reader| {
                let found = reader.db(nemora_shell::commands::online_artists)?;
                let small = |name: String| {
                    let pictures = found.get(&name)?;
                    let online = reader.online(&pictures.picture_small);
                    Some((name, online))
                };
                Ok(artists.into_iter().filter_map(small).collect())
            },
            |faces, shown, cx| {
                let shown = shown.unwrap_or_else(|error| {
                    log::warn!("the artists' pictures: {error}");
                    Vec::new()
                });
                faces.put(shown, cx);
            },
        ));
    }

    fn put(&mut self, shown: Vec<(String, Online)>, cx: &mut Context<Self>) {
        if shown != self.shown {
            self.shown = shown;
            cx.notify();
        }
    }
}

/// The pictures before the names of the artists. In the bar each opens the artist's page.
pub fn faces(parts: &Parts, are_links: bool, window: &Window, cx: &App) -> Option<Div> {
    let shown = &parts.faces.read(cx).shown;
    if shown.is_empty() || f32::from(window.viewport_size().width) < LEAST_WIDTH {
        return None;
    }
    let t = cx.global::<Tokens>();
    let width = if shown.len() == 1 { 6.0 } else { 10.0 };
    // The first one lies over the second.
    let pictures = shown.iter().enumerate().rev().map(|(at, (name, online))| {
        let picture = div()
            .id(("playing-face", at))
            .debug_selector(move || format!("playing-face-{at}"))
            .absolute()
            .left(tw(4.0 * at as f32))
            .size(tw(6.0))
            .rounded_full()
            .border(tw(0.5))
            .border_color(t.canvas)
            .bg(t.surface_2)
            .child(parts.covers.online_picture(Some(online), None, Stock::Artist, tw(3.0)));
        if !are_links {
            return picture;
        }
        let (parts, page) = (parts.clone(), Page::Artist { id: name.clone() });
        picture.cursor_pointer().on_click(move |_, _, cx| parts.open(page.clone(), cx))
    });
    Some(div().relative().flex_none().w(tw(width)).h(tw(6.0)).mr(tw(2.0)).children(pictures))
}
