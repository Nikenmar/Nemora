//! `MomentCard.tsx`: the cover, a line of the lyrics, the song and the time as a card to share, in
//! the application's own colours. It goes to the clipboard or to a file as a picture twice as large.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context as _, Result};
use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_app::sound::without_refused;
use nemora_i18n::Options;

use crate::covers::{CoverCache, Stock};
use crate::css::{ZOOM, tw};
use crate::fonts::SANS;
use crate::layers::{Prompt, Prompts};
use crate::parts::Parts;
use crate::picture;
use crate::primitives::balanced::{Balanced, balanced};
use crate::primitives::{Button, Variant, text, tracked};
use crate::sound_file::with_extension;
use crate::theme::Tokens;
use crate::words::Words;

/// The card's width, the room inside its padding and its border, and the line's type, in CSS pixels.
const WIDTH: f32 = 480.0;
const ROOM: f32 = WIDTH - 2.0 * (PADDING + BORDER);
const PADDING: f32 = 32.0;
const BORDER: f32 = 1.0;
const COVER: f32 = 80.0;
const GAP: f32 = 24.0;
const LINE: (f32, f32) = (28.0, 33.6);
const FOOT: f32 = 16.0;

/// Pixels of the picture for a CSS pixel of the card.
const RATIO: f32 = 2.0;

/// The line and the song it was sung in, as they were when the user asked for the card.
struct Moment {
    line: SharedString,
    /// Where it is sung, in seconds; none without times.
    start: Option<f64>,
    title: String,
    artists: SharedString,
    cover: Option<PathBuf>,
    covers: Rc<CoverCache>,
}

impl Moment {
    fn lines(&self, scale: f32, window: &Window) -> Balanced {
        let font = Font { family: SANS.into(), weight: FontWeight::SEMIBOLD, ..window.text_style().font() };
        balanced(&self.line, px(LINE.0 * scale), &font, px(ROOM * scale), window)
    }

    /// The card with `scale` logical pixels for each of its CSS pixels.
    fn card(&self, scale: f32, window: &Window, cx: &App) -> Div {
        let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
        // Chromium's layout unit, as in `css`.
        let at = |length: f32| px((length * scale * 64.0).trunc() / 64.0);
        let said = |words: SharedString, size: f32, line: f32, weight: f32, ink: Rgba| {
            div()
                .text_size(at(size))
                .line_height(at(line))
                .font_weight(FontWeight(weight))
                .whitespace_nowrap()
                .text_color(ink)
                .child(words)
        };
        let glow = t.cover_glow.map(|[glow, _]| {
            let lit = Rgba { a: t.glow_strength(), ..glow };
            let stops = css_color_stops(&[(lit.into(), None), (Rgba { a: 0.0, ..glow }.into(), Some(0.75))]);
            let radii = RadialExtent::Size(GradientLength::Pixels(at(416.0)), GradientLength::Pixels(at(256.0)));
            let middle = (GradientLength::Fraction(0.15), GradientLength::Fraction(0.0));
            div().absolute().inset_0().bg(css_radial_gradient(RadialShape::Ellipse, radii, middle, &stops))
        });
        let shadow = BoxShadow::new(px(0.0), at(10.0), Rgba { a: 0.3, ..t.shade }.into());
        let cover = div()
            .flex_none()
            .size(at(COVER))
            .rounded(at(12.0))
            // GPUI's blur radius is the Gaussian's sigma; CSS's is twice that.
            .shadow(vec![shadow.blur_radius(at(26.0) / 2.0)])
            .children(
                self.covers
                    .cover(self.cover.as_deref(), Stock::Song, at(COVER), window)
                    .map(|cover| img(cover).size_full().rounded(at(12.0))),
            );
        let names = div()
            .min_w_0()
            .child(said(self.title.clone().into(), 13.5, 18.0, 600.0, t.ink).truncate())
            .child(said(self.artists.clone(), 12.0, 16.0, 400.0, t.ink_dim).truncate());
        let lines = self.lines(scale, window).lines;
        let time = self.start.map(|start| words.with("moment.at", &Options::new().text("time", clock(start))));
        div()
            .relative()
            .flex_none()
            .w(at(WIDTH))
            .flex()
            .flex_col()
            .gap(at(GAP))
            .overflow_hidden()
            .rounded(at(12.0))
            .border(at(BORDER))
            .border_color(t.line)
            .bg(t.surface_1)
            .p(at(PADDING))
            .font_family(SANS)
            .children(glow)
            .child(div().flex().items_center().gap(at(16.0)).child(cover).child(names))
            .child(div().children(lines.into_iter().map(|line| said(line, LINE.0, LINE.1, 600.0, t.ink))))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(said(time.unwrap_or_default(), 12.0, FOOT, 400.0, t.ink_dim))
                    .child(tracked(said("Nemora".into(), 12.0, FOOT, 600.0, t.ink_dim), 0.025)),
            )
    }

    /// The card as a PNG.
    async fn png(self: Rc<Self>, cx: &mut AsyncWindowContext) -> Result<Vec<u8>> {
        let (height, screen) = cx.update(|window, cx| {
            let lines = self.lines(1.0, window).lines.len() as f32;
            let height = 2.0 * (PADDING + BORDER + GAP) + COVER + lines * LINE.1 + FOOT;
            (height, (window.display(cx).map(|display| display.id()), window.scale_factor()))
        })?;
        let card = move |scale: f32, window: &mut Window, cx: &mut App| self.card(scale, window, cx).into_any_element();
        let picture = picture::draw(size(WIDTH, height), RATIO, screen, card, cx).await?;
        let png = cx.background_spawn(async move {
            let mut png = Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png)?;
            Ok(png.into_inner())
        });
        png.await
    }
}

/// `m:ss`.
fn clock(seconds: f64) -> String {
    let seconds = seconds.max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Offers the line, sung at `start` seconds of the song in the player, as a card.
pub fn open(line: SharedString, start: Option<f64>, parts: &Parts, window: &mut Window, cx: &mut App) {
    let prompt = prompt(line, start, parts, cx);
    Prompts::show(prompt, window, cx);
}

pub fn prompt(line: SharedString, start: Option<f64>, parts: &Parts, cx: &mut App) -> Prompt {
    let song = parts.deck.read(cx).bar().song.clone();
    let artists = song.as_ref().map(|song| song.artists.join(", ")).filter(|artists| !artists.is_empty());
    let moment = Rc::new(Moment {
        line,
        start,
        artists: artists.map_or_else(|| cx.global::<Words>().t("common.unknownArtist"), SharedString::from),
        cover: song.as_ref().and_then(|song| song.cover.clone()),
        title: song.map(|song| song.title).unwrap_or_default(),
        covers: parts.covers.clone(),
    });
    let view = cx.new(|_| MomentCard { moment, parts: parts.clone(), is_busy: false });
    Prompt::new(move |_, _| view.clone())
}

#[derive(Clone, Copy)]
enum To {
    Clipboard,
    File,
}

struct MomentCard {
    moment: Rc<Moment>,
    parts: Parts,
    is_busy: bool,
}

impl MomentCard {
    /// Makes the picture and hands it over; the dialog closes when that has worked.
    fn make(&mut self, to: To, window: &mut Window, cx: &mut Context<Self>) {
        self.is_busy = true;
        cx.notify();
        let moment = self.moment.clone();
        let asked = matches!(to, To::File).then(|| {
            let name = if moment.title.is_empty() { "moment".to_owned() } else { without_refused(&moment.title) };
            cx.prompt_for_new_path(Path::new(""), Some(&(name + ".png")))
        });
        cx.spawn_in(window, async move |card, cx| {
            let told = async {
                let Some(asked) = asked else {
                    let image = Image::from_bytes(ImageFormat::Png, moment.png(cx).await?);
                    cx.update(|_, cx| cx.write_to_clipboard(ClipboardItem::new_image(&image)))?;
                    return Ok(Some("moment.copied"));
                };
                let Some(path) = asked.await?? else { return Ok(None) };
                let path = with_extension(path, "png");
                let png = moment.png(cx).await?;
                cx.background_spawn(async move { std::fs::write(&path, png).context("write the card") }).await?;
                anyhow::Ok(Some("moment.saved"))
            };
            let told = told.await;
            let _ = card.update_in(cx, |card, window, cx| {
                card.is_busy = false;
                cx.notify();
                let key = match told {
                    Ok(None) => return,
                    Ok(Some(key)) => {
                        Prompts::dismiss(window, cx);
                        key
                    }
                    Err(error) => {
                        log::warn!("the card of a moment: {error:#}");
                        "moment.failed"
                    }
                };
                let mut notice = Notice::new("momentCard", cx.global::<Words>().t(key));
                notice.duration = Some(Duration::from_secs(5));
                card.parts.tell(notice, cx);
            });
        })
        .detach();
    }
}

impl Render for MomentCard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let button = |id: &'static str, key: &str, icon: &'static str, to: To| {
            Button::new(id)
                .label(words.t(key))
                .icon(icon)
                .disabled(self.is_busy)
                .on_click(cx.listener(move |card, _, window, cx| card.make(to, window, cx)))
        };
        div()
            .debug_selector(|| "moment-card".into())
            .flex()
            .flex_col()
            .items_center()
            .gap(tw(5.0))
            .child(text(words.t("moment.title"), 20.0, 26.0, 600.0, t.ink).self_start())
            .child(self.moment.card(ZOOM, window, cx))
            .child(
                div()
                    .flex()
                    .gap(tw(6.0))
                    .mr(tw(4.0))
                    .self_end()
                    .child(button("moment-copy", "moment.copy", "content_copy", To::Clipboard))
                    .child(button("moment-save", "moment.save", "save", To::File).variant(Variant::Primary)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::clock;

    #[test]
    fn the_time_is_in_minutes() {
        for (seconds, told) in [(0.0, "0:00"), (36.9, "0:36"), (754.0, "12:34"), (-1.0, "0:00")] {
            assert_eq!(clock(seconds), told);
        }
    }
}
