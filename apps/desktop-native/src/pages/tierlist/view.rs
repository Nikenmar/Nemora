//! How the page of a tierlist is drawn: its head, the tiers with their bands, and the cards.

use std::ops::Range;

use gpui_kit::base::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::tierlist::{LabelMode, Place, Tierlist};
use nemora_core::ids;

use super::card::{BAND, CARD, Caption, Carried, GAP, SEAM, TIER, band, band_ink, band_name, face, reach, shadow};
use super::{Card, Held, TierlistPage, Zone};
use crate::covers::Stock;
use crate::css::{ZOOM, css, css_line, tw};
use crate::layers::{Menu, MenuItem, Menus, Prompts, Tip};
use crate::motion::{Curve, Timing, glide_colour, ms};
use crate::navigation::Page;
use crate::primitives::link::cut;
use crate::primitives::touch::{Over, Touched, touch};
use crate::primitives::{Button, Segmented, Variant, glyph, text, text_field, tracked, windowed};
use crate::prompts::delete_tierlist;
use crate::songs::SongItem;
use crate::theme::Tokens;
use crate::words::Words;

/// The group the buttons of a band appear with.
const BAND_GROUP: &str = "tier-band";

impl TierlistPage {
    fn header(&self, list: &Tierlist, cx: &mut Context<Self>) -> Div {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let parts = self.parts.clone();
        let back = Button::new("tierlist-back")
            .icon("arrow_back")
            .tooltip(words.t("tierlistsPage.title"))
            .on_click(move |_, _, cx| parts.open(Page::Tierlists, cx));
        let name = cut(tracked(text(list.name.clone(), 30.0, 34.0, 600.0, t.ink), -0.01));
        let add = Button::new("tier-add")
            .label(words.t("tierlistsPage.addTier"))
            .icon("add")
            .variant(Variant::Primary)
            .on_click(cx.listener(|page, _, _, cx| page.change(cx, |list| list.add_tier(ids::random()))));
        let modes = [("tierlistsPage.labelModeTrack", LabelMode::Track)]
            .into_iter()
            .chain([("tierlistsPage.labelModeArtistAndTrack", LabelMode::ArtistAndTrack)]);
        let page = cx.weak_entity();
        let chosen = usize::from(list.label_mode == LabelMode::ArtistAndTrack);
        let modes =
            Segmented::new("tier-captions", modes.map(|(key, _)| words.t(key)), chosen).on_pick(move |at, _, cx| {
                let mode = if at == 0 { LabelMode::Track } else { LabelMode::ArtistAndTrack };
                let _ = page.update(cx, |page, cx| page.change(cx, |list| list.label_mode = mode));
            });
        let has_play = list.shows_play_button();
        let play = Button::new("tier-play-buttons")
            .icon(if has_play { "play_circle" } else { "play_disabled" })
            .active(has_play)
            .tooltip(words.t(if has_play { "tierlistsPage.hidePlayButton" } else { "tierlistsPage.showPlayButton" }))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.change(cx, |list| list.show_play_button = Some(!has_play));
            }));
        let leads = list.influences_shuffle;
        let lead = if leads { "tierlistsPage.influencesShuffleOn" } else { "tierlistsPage.influencesShuffleOff" };
        let shuffle = Button::new("tier-shuffle")
            .icon("auto_fix")
            .active(leads)
            .tooltip(words.t(lead))
            .on_click(cx.listener(move |page, _, _, cx| page.change(cx, |list| list.influences_shuffle = !leads)));
        let excluded = if self.is_excluding {
            words.t("tierlistsPage.shuffleExclusionModeOn")
        } else {
            words.count("tierlistsPage.shuffleExclusions", list.shuffle_excluded.len())
        };
        let exclude =
            Button::new("tier-exclusions").icon("block").active(self.is_excluding).tooltip(excluded).on_click(
                cx.listener(|page, _, _, cx| {
                    page.is_excluding = !page.is_excluding;
                    cx.notify();
                }),
            );
        let sources = Button::new("tier-sources")
            .icon("tune")
            .tooltip(words.t("tierlistsPage.editSources"))
            .on_click(cx.listener(|page, _, window, cx| page.change_sources(window, cx)));
        let export = Button::new("tier-export")
            .icon("ios_share")
            .tooltip(words.t("tierlistsPage.exportImage"))
            .on_click(cx.listener(|page, _, window, cx| page.export(window, cx)));
        let (parts, id, title) = (self.parts.clone(), self.id.clone(), SharedString::from(list.name.clone()));
        let more = Button::new("tier-more").icon("more_horiz").tooltip(words.t("common.moreOptions")).on_open(
            move |button, window, cx| {
                let (parts, id, title) = (parts.clone(), id.clone(), title.clone());
                let delete =
                    MenuItem::new(cx.global::<Words>().t("tierlistsPage.deleteTierlist"), move |window, cx| {
                        Prompts::show(delete_tierlist::prompt(id.clone(), title.clone(), &parts), window, cx);
                    });
                Menus::show_under(Menu::new().item(delete.icon("delete").danger()), button, window, cx);
            },
        );
        let small = div().ml(tw(1.0)).flex().items_center().gap(tw(0.5));
        let small = small.children([play, shuffle, exclude, sources, export, more]);
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(tw(3.0))
            .mb(tw(5.0))
            .pr(tw(4.0))
            .child(div().min_w_0().flex().items_center().gap(tw(2.0)).child(back).child(name))
            .child(div().flex().flex_wrap().items_center().gap(tw(2.0)).child(add).child(modes).child(small))
    }

    /// The field of a tier's name. At rest the band shows it as it is written on the picture.
    fn name(&mut self, tier: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        if let Some(input) = self.names.get(tier) {
            return input.clone();
        }
        let input = cx.new(|cx| InputState::new(window, cx).default_value(name.to_owned()));
        let of = tier.to_owned();
        cx.subscribe_in(&input, window, move |page, input, event: &InputEvent, window, cx| match event {
            InputEvent::Change => {
                let name = input.read(cx).value().to_string();
                let is_new = |tier: &nemora_app::tierlist::Tier| tier.id == of && tier.name != name;
                if page.list.as_ref().is_some_and(|list| list.tiers.iter().any(is_new)) {
                    page.change(cx, |list| {
                        if let Some(tier) = list.tiers.iter_mut().find(|tier| tier.id == of) {
                            tier.name = name;
                        }
                    });
                }
            }
            InputEvent::PressEnter { .. } => window.blur(cx),
            InputEvent::Focus | InputEvent::Blur => cx.notify(),
        })
        .detach();
        self.names.insert(tier.to_owned(), input.clone());
        input
    }

    fn band(&mut self, at: usize, tier: &str, name: &str, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let input = self.name(tier, name, window, cx);
        let handle = input.read(cx).focus_handle(cx);
        let written = if handle.is_focused(window) {
            let t = cx.global::<Tokens>();
            let ink = band_ink();
            let colors = gpui_kit::base::input::InputEditorStyle {
                foreground: ink.into(),
                caret: ink.into(),
                selection: Rgba { a: 0.25, ..ink }.into(),
                ..text_field::colors(t)
            };
            input.update(cx, |input, cx| {
                input.set_editor_style(colors);
                input.set_text_align(TextAlign::Center, cx);
            });
            div()
                .id("field")
                .w_full()
                .text_size(css(18.0))
                .line_height(css_line(28.0))
                .font_weight(FontWeight::BLACK)
                .cursor(CursorStyle::IBeam)
                .child(Input::new(&input))
        } else {
            div()
                .id("written")
                .w_full()
                .min_h(css_line(28.0))
                .cursor(CursorStyle::IBeam)
                .track_focus(&handle)
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    input.update(cx, |input, cx| input.focus(window, cx));
                })
                .child(band_name(name, ZOOM))
        };
        let gone = tier.to_owned();
        let remove = div()
            .id("remove")
            .debug_selector(|| format!("tier-remove-{at}"))
            .absolute()
            .top(tw(0.5))
            .right(tw(0.5))
            .opacity(0.0)
            .group_hover(BAND_GROUP, |button| button.opacity(0.7))
            .hover(|button| button.opacity(1.0))
            .on_click(cx.listener(move |page, _, _, cx| {
                page.names.remove(&gone);
                page.change(cx, |list| list.tiers.retain(|tier| tier.id != gone));
            }))
            .child(glyph("close", 16.0, false))
            .child(Tip::new("remove-tip", cx.global::<Words>().t("tierlistsPage.removeTier")));
        div()
            .debug_selector(|| format!("tier-band-{at}"))
            .group(BAND_GROUP)
            .relative()
            .flex_none()
            .w(css(BAND))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .px(tw(1.5))
            .bg(band(at))
            .text_color(band_ink())
            .child(written)
            .child(remove)
    }

    /// The cards of a tier or of the pool, filling its width. The one with the keyboard's focus is made
    /// wherever it is.
    fn lay(&self, list: usize, is_centred: bool, focused: Option<Place>, cx: &Context<Self>) -> Div {
        let (page, zone) = (cx.entity(), self.zones[list].clone());
        let size = size(css(CARD.0), css(CARD.1));
        let count = self.shown().items(list).len();
        let focused = focused.filter(|place| place.list == list).map(|place| place.at);
        // Their covers are asked for by `ask_ahead`, so no row is made before its shadow is seen.
        let cards = windowed::wrap("cards", count, size, css(GAP), is_centred, move |range, window, cx| {
            page.update(cx, |page, cx| page.cards(list, range, window, cx))
        })
        .spare(reach(ZOOM))
        .always(focused);
        let bounds = zone.bounds;
        div()
            .relative()
            .p(css(GAP))
            .child(canvas(move |at, _, _| bounds.set(at), |_, _, _, _| ()).absolute().inset_0())
            .child(cards.keep(&zone.spot))
    }

    fn cards(
        &mut self,
        list: usize,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        // The board may have changed since the layout.
        let songs = self.shown().items(list);
        let range = range.start.min(songs.len())..range.end.min(songs.len());
        let songs = songs[range.clone()].to_vec();
        self.ask_around(list, &range, window);
        let (heard, stuff) = (self.heard.clone(), self.stuff.clone());
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let heard = heard.as_ref().map(|(song, is_playing)| (song.as_str(), *is_playing));
        let card = |song: &String| {
            let item = stuff.songs.get(song)?;
            self.card(song, item, heard, (&t, &words), window, cx)
        };
        songs.iter().map(card).map(|card| card.unwrap_or_else(|| div().into_any_element())).collect()
    }

    /// `heard` is the song in the player, and whether it is heard. Everything here is done anew for
    /// each card in view on every frame of a scroll: what stays the same is in [`Card`].
    fn card(
        &mut self,
        song: &str,
        item: &SongItem,
        heard: Option<(&str, bool)>,
        (t, words): (&Tokens, &Words),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let list = self.list.as_ref()?;
        if self.carried.as_ref().is_some_and(|(carried, _)| carried == song) {
            // Where it would come to stand.
            let place = div()
                .size_full()
                .rounded(css(8.0))
                .border(css(2.0))
                .border_dashed()
                .border_color(t.echo)
                .bg(t.canvas)
                .opacity(0.35);
            return Some(place.into_any_element());
        }
        let (mode, has_button) = (list.label_mode, list.shows_play_button());
        let is_out = self.is_excluding && list.shuffle_excluded.iter().any(|id| id == song);
        let current = heard.filter(|(current, _)| *current == song);
        let (is_current, is_playing) = (current.is_some(), current.is_some_and(|(_, is_playing)| is_playing));
        let Card { handle, song: id, id: own, play: key, tip, caption } = self.kept(song, cx);
        let caption =
            caption.get_or_insert_with(|| Caption::of(item, mode, &words.t("tierlistsPage.unknownArtist"))).clone();
        let (handle, id, own, key, tip) = (handle.clone(), id.clone(), own.clone(), key.clone(), tip.clone());
        let covers = &self.parts.covers;
        let face = if is_out {
            let cover = covers.grey_picture(item.cover.as_deref(), Stock::Song, px(0.0));
            face(&caption, div().opacity(0.45).child(cover), ZOOM, t)
        } else {
            face(&caption, covers.picture(item.cover.as_deref(), Stock::Song, px(0.0)), ZOOM, t)
        };
        let is_lit = handle.is_focused(window) && window.last_input_was_keyboard();
        let ring = if is_lit { 2.0 } else { f32::from(u8::from(is_current)) };
        let mut at_rest = vec![shadow(false, ZOOM)];
        let mut raised = vec![shadow(true, ZOOM)];
        if ring > 0.0 {
            let ring = BoxShadow::new(px(0.0), px(0.0), t.echo.into()).spread_radius(css(ring));
            at_rest.push(ring.clone());
            raised.push(ring);
        }
        let on_card = touch(&own, window, cx);
        let is_shown = is_current || (has_button && on_card.read(cx).is_over);
        let timing = Timing::new(ms(150), Curve::Colour);
        // It goes at once, as its `visibility` does.
        let over = Over { is_shown, from: 0.0, scale: 1.1, timing: if is_shown { timing } else { Timing::AT_ONCE } };
        let button = over.is_seen(&key, window, cx).then(|| {
            let (song, name) = (id.clone(), id.clone());
            let is_lit = is_current || touch(&key, window, cx).read(cx).is_over;
            let ink = if is_lit { t.echo } else { t.on_media };
            let ink = glide_colour((key.clone(), "ink"), ink, timing, window, cx);
            let button = div()
                .id("play")
                .debug_selector(|| format!("tier-play-{name}"))
                .absolute()
                .top(tw(1.0))
                .right(tw(1.0))
                .rounded_full()
                .text_color(ink)
                .shadow(vec![
                    BoxShadow::new(px(0.0), css(1.0), Rgba { r: 0.0, g: 0.0, b: 0.0, a: 0.55 }.into())
                        .blur_radius(css(2.0)),
                ])
                // It is pressed, not dragged by.
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(cx.listener(move |page, _, _, cx| {
                    cx.stop_propagation();
                    page.play(&song, cx);
                }))
                .child(glyph(if is_playing { "pause_circle" } else { "play_circle" }, 24.0, false))
                .child(Tip::new((key.clone(), "tip"), words.t("tierlistsPage.playTrack")));
            over.draw(key, button, window, cx)
        });
        let mark = is_out.then(|| {
            div()
                .absolute()
                .top(tw(1.0))
                .left(tw(1.0))
                .size(tw(6.0))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(Rgba { a: 0.65, ..t.shade })
                .text_color(t.on_media)
                .child(glyph("block", 16.0, false))
                .child(Tip::new((own.clone(), "out"), words.t("tierlistsPage.excludedFromShuffle")))
        });
        let page = cx.entity();
        let (for_key, for_menu, for_drag) = (id.clone(), id.clone(), id.clone());
        let card = face
            .id(own)
            .debug_selector(|| format!("tier-card-{id}"))
            .hovered(&on_card)
            .relative()
            .shadow(at_rest)
            .when(is_current, |card| card.border_color(t.echo))
            .hover(move |card| card.shadow(raised))
            .cursor(if self.is_excluding { CursorStyle::PointingHand } else { CursorStyle::OpenHand })
            .track_focus(&handle)
            .on_key_down(cx.listener(move |page, event, window, cx| page.on_key(&for_key, event, window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |page, event: &MouseDownEvent, window, cx| {
                    cx.stop_propagation();
                    page.show_menu(&for_menu, event.position, window, cx);
                }),
            )
            .on_drag(Held, {
                let caption = caption.clone();
                move |_, _, _, cx| {
                    let (caption, song) = (caption.clone(), for_drag.to_string());
                    let carried = page.update(cx, |page, cx| {
                        let cover = page.stuff.songs.get(&song).and_then(|song| song.cover.clone());
                        page.carried = Some((song, page.board.clone()));
                        cx.notify();
                        Carried { cover, caption, covers: page.parts.covers.clone() }
                    });
                    cx.new(|_| carried)
                }
            })
            .children(mark)
            .children(button)
            .child(Tip::new(tip, caption.words));
        if !self.is_excluding {
            return Some(card.into_any_element());
        }
        let turn = move |page: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
            page.change(cx, |list| list.turn_exclusion(&id));
        };
        Some(card.on_click(cx.listener(turn)).into_any_element())
    }

    /// Brings the card the keyboard went to into view, once the board is laid out with it.
    fn reveal(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (page, to_reveal) = (cx.entity(), self.to_reveal.clone());
        canvas(
            move |_, window, cx| {
                if !to_reveal.take() {
                    return;
                }
                let page = page.read(cx);
                let place = page.focused.as_ref().and_then(|song| page.shown().find(song));
                let Some(Place { list, at }) = place else { return };
                page.scroll.reveal(page.zones[list].spot.get().of(at), css(GAP));
                window.request_animation_frame();
            },
            |_, _, _, _| (),
        )
        .absolute()
        .size_0()
    }
}

impl Render for TierlistPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.read(window, cx);
        let page = div().id("tierlist").flex().flex_col().size_full().pl(css(26.0)).pr(tw(4.0)).pt(tw(4.0));
        let Some(list) = self.list.clone() else { return page };
        self.zones.resize_with(list.tiers.len() + 1, Zone::default);
        self.heard = self.current(cx);
        self.ask_ahead(window);
        if self.carried.is_some() && cx.has_active_drag() {
            self.scroll.pull(window);
            self.follow_mouse(window);
        }
        let focused = self.cards.iter().find(|(_, card)| card.handle.is_focused(window));
        let focused = focused.and_then(|(song, _)| self.shown().find(song));
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let tiers: Vec<_> = list
            .tiers
            .iter()
            .enumerate()
            .map(|(at, tier)| {
                div()
                    .id(ElementId::Name(format!("tier-{}", tier.id).into()))
                    .debug_selector(|| format!("tier-{at}"))
                    .min_h(css(TIER))
                    .flex()
                    .overflow_hidden()
                    .rounded(css(6.0))
                    .bg(t.canvas)
                    .child(self.band(at, &tier.id, &tier.name, window, cx))
                    .child(self.lay(at, false, focused, cx).flex_1().min_w_0())
            })
            .collect();
        let width = self.tiers.clone();
        let tiers = div()
            .relative()
            .flex_none()
            .flex()
            .flex_col()
            .gap(css(SEAM))
            .p(css(SEAM))
            .rounded(css(8.0))
            .bg(t.surface_2)
            .child(canvas(move |at, _, _| width.set(at), |_, _, _, _| ()).absolute().inset_0())
            .children(tiers);
        let pool = self.board.pool();
        let count = words.count("tierlistsPage.poolCount", self.board.items(pool).len());
        let head = div()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .mb(tw(2.0))
            .child(text(words.t("tierlistsPage.pool"), 18.0, 28.0, 500.0, t.ink))
            .child(text(count, 12.0, 16.0, 500.0, t.ink).opacity(0.6));
        let waiting = self
            .lay(pool, true, focused, cx)
            .debug_selector(|| "tier-pool".into())
            .min_h(css(110.0))
            .rounded(css(8.0))
            .border(px(1.0))
            .border_dashed()
            .border_color(Rgba { a: 0.15, ..t.shade })
            .bg(Rgba { a: 0.6 * t.surface_2.a, ..t.surface_2 });
        let content = div()
            .flex()
            .flex_col()
            .gap(tw(4.0))
            .pb(tw(6.0))
            .pr(tw(2.0))
            .child(text(words.t("tierlistsPage.keysHint"), 11.5, 14.0, 400.0, t.ink_faint).whitespace_normal())
            .child(tiers)
            .child(div().flex_none().child(head).child(waiting))
            .child(self.reveal(cx));
        page.on_drop(cx.listener(|page, _: &Held, window, cx| page.put_down(window, cx)))
            // Let go past the page, it stays where it was last.
            .on_mouse_up_out(MouseButton::Left, cx.listener(|page, _, window, cx| page.put_down(window, cx)))
            .child(self.header(&list, cx))
            .child(div().flex_1().min_h_0().child(self.scroll.show("tierlist-scroll", content, cx)))
    }
}
