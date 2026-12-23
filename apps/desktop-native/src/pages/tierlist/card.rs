//! A song of the board as a card (`TierItemCard.tsx`) and the band a tier begins with, as the page
//! and the exported picture both draw them.

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::tierlist::LabelMode;

use crate::covers::{CoverCache, Stock};
use crate::css::{ZOOM, css, scaled};
use crate::fonts;
use crate::primitives::tracked;
use crate::songs::SongItem;
use crate::theme::Tokens;

/// A card, in CSS pixels: its cover is as wide as it is, less the border.
pub const CARD: (f32, f32) = (96.0, 138.0);
/// Between two cards, and around them in their tier.
pub const GAP: f32 = 7.0;
/// Between two tiers, and around them.
pub const SEAM: f32 = 3.0;
/// A tier without songs is as high as this.
pub const TIER: f32 = 96.0;
pub const BAND: f32 = 90.0;
const CAPTION: f32 = 42.0;

/// The bands of the first tiers; the ones after them are grey.
const COLORS: [u32; 7] = [0xff4b5c, 0xffb347, 0xffe66d, 0xc3ff68, 0x7dffb3, 0x5cd8ff, 0x9f8bff];

pub fn band(tier: usize) -> Rgba {
    rgb(COLORS.get(tier).copied().unwrap_or(0xe5e7eb))
}

/// What is written on a band, on every colour of it.
pub fn band_ink() -> Rgba {
    rgb(0x111827)
}

/// The name of a tier as its band shows it.
pub fn band_name(name: &str, zoom: f32) -> Div {
    let name = div()
        .w_full()
        .overflow_hidden()
        .whitespace_nowrap()
        .text_center()
        .text_size(scaled(18.0, zoom))
        .line_height(scaled(28.0, zoom))
        .font_weight(FontWeight::BLACK)
        .child(name.to_uppercase());
    tracked(name, 0.2)
}

/// What is written on a card, and how large.
#[derive(Clone)]
pub struct Caption {
    pub words: SharedString,
    letters: Letters,
}

impl Caption {
    pub fn of(song: &SongItem, mode: LabelMode, unknown: &str) -> Self {
        let words = match mode {
            LabelMode::Track => song.title.clone(),
            LabelMode::ArtistAndTrack if song.artists.is_empty() => format!("{unknown} - {}", song.title).into(),
            LabelMode::ArtistAndTrack => format!("{} - {}", song.artists.join(", "), song.title).into(),
        };
        Self::new(words)
    }

    fn new(words: SharedString) -> Self {
        Self { letters: letters(&words), words }
    }
}

/// Words the longer the smaller, so they fit the card.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Letters {
    size: f32,
    /// As a share of the size.
    line: f32,
    side: f32,
    top: f32,
    bottom: f32,
}

fn letters(caption: &str) -> Letters {
    let is_loud = caption == caption.to_uppercase() && caption != caption.to_lowercase();
    // As JavaScript counts them.
    let length = caption.encode_utf16().count() as f32 * if is_loud { 1.3 } else { 1.0 };
    let (size, line, side, top, bottom) = if length > 54.0 {
        (8.5, 1.0, 1.5, 1.0, 1.0)
    } else if length > 32.0 {
        (10.0, 1.05, 2.0, 2.0, 2.0)
    } else if length > 16.0 {
        (11.0, 1.1, 3.5, 2.0, 2.0)
    } else {
        (12.0, 1.2, 5.0, 4.0, 6.0)
    };
    Letters { size, line, side, top, bottom }
}

/// The card without what the mouse does with it: `cover` over the words, `zoom` logical pixels for
/// each CSS pixel.
pub fn face(caption: &Caption, cover: impl IntoElement + Styled, zoom: f32, t: &Tokens) -> Div {
    let at = |length: f32| scaled(length, zoom);
    let edge = Rgba { a: 0.1, ..t.shade };
    let line = at(1.0).max(px(1.0));
    let Letters { size, line: height, side, top, bottom } = caption.letters;
    let caption = div()
        .flex_none()
        .w_full()
        .h(at(CAPTION))
        .flex()
        .items_center()
        .overflow_hidden()
        .border_t(line)
        .border_color(edge)
        .bg(t.surface_2)
        .px(at(side))
        .pt(at(top))
        .pb(at(bottom))
        .text_size(at(size))
        .line_height(at(size * height))
        .text_color(t.ink)
        .child(div().w_full().text_center().child(caption.words.clone()));
    div()
        .flex_none()
        .w(at(CARD.0))
        .h(at(CARD.1))
        .flex()
        .flex_col()
        .overflow_hidden()
        .rounded(at(8.0))
        .border(line)
        .border_color(edge)
        .bg(t.canvas)
        .child(cover.flex_1().min_h_0().w_full())
        .child(caption)
}

/// The width and height of a card's cover in device pixels, `scale` of them for each logical one:
/// what [`face`] leaves of a card that begins at a whole device pixel. Its border takes whole ones.
pub fn cover_size(zoom: f32, scale: f32) -> (u32, u32) {
    // As GPUI rounds: half a pixel is none.
    let whole = |length: f32| (length - 0.5).ceil();
    let at = |length: f32| f32::from(scaled(length, zoom));
    let line = whole(at(1.0).max(1.0) * scale).max(1.0);
    let left = |length: f32| (whole(length * scale - line) - line) as u32;
    (left(at(CARD.0)), left(at(CARD.1) - at(CAPTION)))
}

/// The shadow a card lies on, deeper under the mouse.
pub fn shadow(is_raised: bool, zoom: f32) -> BoxShadow {
    let (down, blur, strength) = if is_raised { (4.0, 14.0, 0.4) } else { (2.0, 8.0, 0.28) };
    let ink = Rgba { r: 0.0, g: 0.0, b: 0.0, a: strength };
    BoxShadow::new(px(0.0), scaled(down, zoom), ink.into()).blur_radius(scaled(blur, zoom) / 2.0)
}

/// How far from its card the shadow of one at rest is seen: three times its blur, and what it is moved by.
pub fn reach(zoom: f32) -> Pixels {
    let shadow = shadow(false, zoom);
    shadow.blur_radius * 3.0 + shadow.offset.y
}

/// The card that follows the mouse.
pub struct Carried {
    pub cover: Option<PathBuf>,
    pub caption: Caption,
    pub covers: Rc<CoverCache>,
}

impl Render for Carried {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let cover = self.covers.picture(self.cover.as_deref(), Stock::Song, px(0.0));
        face(&self.caption, cover, ZOOM, cx.global::<Tokens>())
            // It is drawn outside of the shell that gives the others their font.
            .map(|this| fonts::sans(this, cx))
            .shadow(vec![shadow(true, ZOOM)])
            .opacity(0.8)
            .w(css(CARD.0))
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    // Not all of `gpui_kit`: its own `test` would stand for the one inside `gpui_kit::test`.
    use gpui_kit::{
        Bounds, Context, IntoElement, ParentElement, Pixels, Render, Styled, TestAppContext, Window, canvas, div, px,
    };

    use super::{Caption, cover_size, face, letters};
    use crate::css::ZOOM;
    use crate::theme::{Appearance, Tokens};

    /// A card at a whole device pixel, and where its cover came to be.
    struct Page(Rc<Cell<Bounds<Pixels>>>);

    impl Render for Page {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let at = self.0.clone();
            let caption = Caption::new("Dawn".into());
            let cover = canvas(move |bounds, _, _| at.set(bounds), |_, _, _, _| ());
            let card = face(&caption, cover, ZOOM, &Tokens::for_appearance(Appearance::Dark));
            div().size_full().pt(px(3.0)).pl(px(7.5)).child(card)
        }
    }

    #[gpui_kit::test]
    fn covers_are_made_at_the_size_a_card_draws_them_at(cx: &mut TestAppContext) {
        let at = Rc::new(Cell::default());
        let place = at.clone();
        let (_, cx) = cx.add_window_view(|_, _| Page(place));
        cx.run_until_parked();
        let scale = cx.update(|window, _| window.scale_factor());
        let size = at.get().size.map(|side| (f32::from(side) * scale).round() as u32);
        assert_eq!((size.width, size.height), cover_size(ZOOM, scale));
        // Measured in the window at each scale of Windows (`GPUI_SCALE_FACTOR`).
        let sizes = [1.0, 1.25, 1.5, 1.75, 2.0].map(|scale| cover_size(ZOOM, scale).0);
        assert_eq!(sizes, [89, 112, 135, 156, 178]);
    }

    #[test]
    fn longer_words_are_smaller() {
        let size = |words: &str| letters(words).size;
        assert_eq!(size("Dawn"), 12.0);
        assert_eq!(size(&"a".repeat(16)), 12.0);
        assert_eq!(size(&"a".repeat(17)), 11.0);
        assert_eq!(size(&"a".repeat(33)), 10.0);
        assert_eq!(size(&"a".repeat(55)), 8.5);
        // Capitals are wider.
        assert_eq!(size("METAMORPHOSIS"), 11.0);
        assert_eq!(size("1234567890123"), 12.0);
    }
}
