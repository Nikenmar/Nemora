//! The tiers of a board as a picture (`html-to-image` over the editor's board): as wide as the board
//! is on the page and twice as sharp. The pool is not in it, nor what the mouse and the player do.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use anyhow::{Context as _, Result};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use image::ImageFormat;
use nemora_app::sound::without_refused;

use super::card::{BAND, CARD, GAP, SEAM, TIER, band, band_ink, band_name, face, shadow};
use crate::covers::{CoverCache, Stock};
use crate::css::scaled;
use crate::fonts;
use crate::picture::{self, Screen};
use crate::primitives::windowed;
use crate::sound_file::with_extension;
use crate::theme::Tokens;

/// Pixels of the picture for each CSS pixel.
const RATIO: f32 = 2.0;

pub struct Tier {
    pub name: String,
    /// The words and the cover of each card.
    pub cards: Rc<Vec<(SharedString, Option<PathBuf>)>>,
}

pub struct Sheet {
    /// Of the board, in CSS pixels.
    pub width: f32,
    pub tiers: Vec<Tier>,
}

/// The covers of a board by their files, as large as the cards of its picture show them.
type Covers = HashMap<Option<PathBuf>, Option<Arc<RenderImage>>>;

impl Sheet {
    /// The room for the cards of a tier, between its band and the edge of the board.
    fn room(&self) -> f32 {
        self.width - 2.0 * SEAM - BAND - 2.0 * GAP
    }

    fn height_of(&self, tier: &Tier) -> f32 {
        let columns = ((self.room() + GAP) / (CARD.0 + GAP)).floor().max(1.0) as usize;
        let lines = tier.cards.len().div_ceil(columns) as f32;
        (lines * (CARD.1 + GAP) + GAP).max(TIER)
    }

    fn size(&self) -> Size<f32> {
        let tiers: f32 = self.tiers.iter().map(|tier| self.height_of(tier) + SEAM).sum();
        size(self.width, tiers + SEAM)
    }

    fn board(&self, covers: &Rc<Covers>, zoom: f32, cx: &App) -> Div {
        let t = cx.global::<Tokens>();
        let at = move |length: f32| scaled(length, zoom);
        let tiers = self.tiers.iter().enumerate().map(|(number, tier)| {
            let (cards, covers) = (tier.cards.clone(), covers.clone());
            let card = gpui_kit::size(at(CARD.0), at(CARD.1));
            let wrapped = windowed::wrap(number, cards.len(), card, at(GAP), false, move |range, _, cx| {
                let t = cx.global::<Tokens>();
                let drawn = cards[range].iter().map(|(words, cover)| {
                    let cover = covers.get(cover).cloned().flatten();
                    let cover = div().size_full().children(cover.map(|cover| img(cover).size_full()));
                    face(words.clone(), cover, zoom, t).shadow(vec![shadow(false, zoom)]).into_any_element()
                });
                drawn.collect()
            });
            let name = div()
                .flex_none()
                .w(at(BAND))
                .flex()
                .items_center()
                .px(at(6.0))
                .bg(band(number))
                .text_color(band_ink())
                .child(band_name(&tier.name, zoom));
            div()
                .w_full()
                .h(at(self.height_of(tier)))
                .flex()
                .overflow_hidden()
                .rounded(at(6.0))
                .bg(t.canvas)
                .child(name)
                .child(div().flex_1().min_w_0().p(at(GAP)).child(wrapped))
        });
        div()
            .flex_none()
            .w(at(self.width))
            .flex()
            .flex_col()
            .gap(at(SEAM))
            .p(at(SEAM))
            .rounded(at(8.0))
            .bg(t.surface_2)
            .map(|this| fonts::sans(this, cx))
            .children(tiers)
    }

    /// Writes the picture into the file.
    async fn write(self, path: PathBuf, screen: Screen, cx: &mut AsyncApp) -> Result<()> {
        let size = self.size();
        let cards = self.tiers.iter().flat_map(|tier| tier.cards.iter());
        let mut covers: Covers = cards.map(|(_, cover)| (cover.clone(), None)).collect();
        let covers = cx.background_spawn(async move {
            let side = (CARD.0 * RATIO).round() as u32;
            for (file, cover) in &mut covers {
                *cover = CoverCache::shrunk(file.as_deref(), Stock::Song, side);
            }
            covers
        });
        let covers = Rc::new(covers.await);
        let board = move |zoom: f32, _: &mut Window, cx: &mut App| self.board(&covers, zoom, cx).into_any_element();
        let picture = picture::draw(size, RATIO, screen, board, cx).await?;
        let write = move || {
            let mut png = Cursor::new(Vec::new());
            picture.write_to(&mut png, ImageFormat::Png)?;
            std::fs::write(&path, png.into_inner()).context("write the tierlist")
        };
        cx.background_spawn(async move { write() }).await
    }
}

/// Asks for a file and writes the picture there. `false` when the user thought better of it.
pub fn save(sheet: Sheet, name: &str, window: &Window, cx: &mut App) -> Task<Result<bool>> {
    let name = if name.is_empty() { "tierlist".to_owned() } else { without_refused(name) };
    let asked = cx.prompt_for_new_path(Path::new(""), Some(&(name + ".png")));
    let screen = Screen::of(window, cx);
    cx.spawn(async move |cx| {
        let Some(path) = asked.await?? else { return Ok(false) };
        sheet.write(with_extension(path, "png"), screen, cx).await?;
        Ok(true)
    })
}
