//! Where the songs to guess are from (`SongGuessr/SongGuessrPoolSelector.tsx`).

use gpui_kit::*;
use nemora_i18n::{Options, Value};
use nemora_shell::guessr::{Pool, PoolKind, chance};

use super::{Guessr, Phase};
use crate::css::tw;
use crate::guessr::Source;
use crate::layers::{Menu, MenuItem};
use crate::primitives::{Button, Dropdown, Size, Variant, text, tracked};
use crate::theme::Tokens;
use crate::words::Words;

/// The kinds in the order they are offered, with the keys of their names.
const KINDS: [(PoolKind, &str); 6] = [
    (PoolKind::Library, "songGuessr.modeLibrary"),
    (PoolKind::Artist, "songGuessr.modeArtist"),
    (PoolKind::Album, "songGuessr.modeAlbum"),
    (PoolKind::Playlist, "songGuessr.modePlaylist"),
    (PoolKind::Genre, "songGuessr.modeGenre"),
    (PoolKind::Unsure, "songGuessr.modeUnsure"),
];

/// The keys of the words about a kind whose songs are those of one artist, album or list.
struct Named {
    label: &'static str,
    choose: &'static str,
    random: Option<&'static str>,
}

fn named(kind: PoolKind) -> Option<Named> {
    let (label, choose, random) = match kind {
        PoolKind::Library | PoolKind::Unsure => return None,
        PoolKind::Artist => ("songGuessr.artistLabel", "songGuessr.chooseArtist", Some("songGuessr.randomArtist")),
        PoolKind::Album => ("songGuessr.albumLabel", "songGuessr.chooseAlbum", Some("songGuessr.randomAlbum")),
        PoolKind::Playlist | PoolKind::Genre => ("songGuessr.poolLabel", "songGuessr.choosePool", None),
    };
    Some(Named { label, choose, random })
}

impl Guessr {
    fn pools_of(&self, kind: PoolKind) -> impl Iterator<Item = &Pool> {
        self.pools.iter().filter(move |pool| pool.kind == kind)
    }

    fn take_kind(&mut self, kind: PoolKind, window: &mut Window, cx: &mut Context<Self>) {
        let id = match kind {
            PoolKind::Library | PoolKind::Unsure => None,
            PoolKind::Artist | PoolKind::Album => return self.take_any(kind, window, cx),
            PoolKind::Playlist | PoolKind::Genre => self.pools_of(kind).next().and_then(|pool| pool.id.clone()),
        };
        self.take_source(Source { kind, id }, window, cx);
    }

    /// One of the artists or the albums by chance.
    fn take_any(&mut self, kind: PoolKind, window: &mut Window, cx: &mut Context<Self>) {
        let pools: Vec<&Pool> = self.pools_of(kind).collect();
        let id = pools.get(chance(pools.len())).and_then(|pool| pool.id.clone());
        self.take_source(Source { kind, id }, window, cx);
    }

    pub(super) fn sources(&self, t: &Tokens, words: &Words, cx: &mut Context<Self>) -> Div {
        let row = div().flex_none().mb(tw(2.0)).flex().flex_wrap().items_end().gap(tw(2.0));
        let kinds = labelled("songGuessr.modeLabel", self.kinds(words, cx), t, words);
        let row = row.child(kinds.min_w(tw(32.0)).flex_1());
        let Some(named) = named(self.source.kind) else { return row };
        let kind = self.source.kind;
        let is_disabled = self.phase == Phase::Drawing || self.pools_of(kind).next().is_none();
        let mut pools = labelled(named.label, self.pools(&named, words, cx).disabled(is_disabled), t, words);
        pools.style().flex_grow = Some(1.6);
        row.child(pools.min_w(tw(40.0)).flex_basis(px(0.0))).children(named.random.map(|random| {
            Button::new("guessr-random")
                .icon("shuffle")
                .variant(Variant::Secondary)
                .size(Size::Large)
                .square(36.0)
                .tooltip(words.t(random))
                .disabled(is_disabled)
                .on_click(cx.listener(move |game, _, window, cx| game.take_any(kind, window, cx)))
        }))
    }

    fn kinds(&self, words: &Words, cx: &mut Context<Self>) -> Dropdown {
        let now = self.source.kind;
        let is_offered = |kind: PoolKind| {
            let is_always = matches!(kind, PoolKind::Library | PoolKind::Artist | PoolKind::Album);
            is_always || self.pools_of(kind).next().is_some()
        };
        let kinds: Vec<(PoolKind, SharedString)> =
            KINDS.into_iter().filter(|(kind, _)| is_offered(*kind)).map(|(kind, name)| (kind, words.t(name))).collect();
        let name = KINDS.into_iter().find(|(kind, _)| *kind == now).map(|(_, name)| words.t(name)).unwrap_or_default();
        let game = cx.weak_entity();
        let menu = move || {
            Menu::new().items(kinds.iter().map(|(kind, name)| {
                let (kind, game) = (*kind, game.clone());
                let pick = move |window: &mut Window, cx: &mut App| {
                    let _ = game.update(cx, |game, cx| game.take_kind(kind, window, cx));
                };
                MenuItem::new(name.clone(), pick).checked(kind == now)
            }))
        };
        Dropdown::new("guessr-kind", "tune", name).wide().disabled(self.phase == Phase::Drawing).menu(menu)
    }

    /// The artists, the albums or the lists.
    fn pools(&self, named: &Named, words: &Words, cx: &mut Context<Self>) -> Dropdown {
        let Source { kind, id: chosen } = self.source.clone();
        let pools: Vec<(Option<String>, SharedString)> = self
            .pools_of(kind)
            .map(|pool| {
                let count = Value::Number(pool.count as f64);
                let name = Options::new().text("name", &pool.name).with("count", count);
                (pool.id.clone(), words.with("songGuessr.poolWithCount", &name))
            })
            .collect();
        let name = pools.iter().find(|(id, _)| *id == chosen).map(|(_, name)| name.clone());
        let missing = if chosen.is_some() { "songGuessr.unavailablePool" } else { named.choose };
        let game = cx.weak_entity();
        let menu = move || {
            Menu::new().items(pools.iter().map(|(id, name)| {
                let (source, game) = (Source { kind, id: id.clone() }, game.clone());
                let pick = move |window: &mut Window, cx: &mut App| {
                    let _ = game.update(cx, |game, cx| game.take_source(source.clone(), window, cx));
                };
                MenuItem::new(name.clone(), pick).checked(*id == chosen)
            }))
        };
        Dropdown::new("guessr-pool", "tune", name.unwrap_or_else(|| words.t(missing))).wide().menu(menu)
    }
}

/// A choice under its name.
fn labelled(name: &str, choice: Dropdown, t: &Tokens, words: &Words) -> Div {
    let name = tracked(text(words.t(name).to_uppercase(), 11.5, 14.0, 600.0, t.ink_faint), 0.025);
    div().flex().flex_col().gap(tw(1.5)).child(name).child(choice)
}
