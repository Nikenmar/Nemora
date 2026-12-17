//! What the mouse and the keys do on the map: move it, come nearer, pick songs, and ask for what can
//! be done with them.

use std::rc::Rc;

use gpui_kit::*;
use nemora_app::smart_shuffle::Steer;
use nemora_i18n::Options;
use nemora_shell::{Host, commands};

use super::plane::{self, Spot, spot};
use super::{Picked, SMALL, TasteMapPage, Tool};
use crate::css::ZOOM;
use crate::layers::{Menu, MenuItem, Menus};
use crate::navigation::Page;
use crate::player::{Press, Source};
use crate::playlists::notice;
use crate::words::Words;

/// The radius of what the tool for an area picks.
pub const AREA: f64 = 56.0;
/// How far the mouse goes before a press is a drag.
const STILL: f64 = 4.0;
/// How near to a song the mouse has to be to show it, to pick its island and to open its menu.
const SHOWS: f64 = 8.0;
const PICKS: f64 = 24.0;
const ASKS: f64 = 16.0;
/// One press of a key comes this much nearer, and a pixel of the wheel this share; a pinch comes as
/// a wheel with Ctrl.
const STEP: f64 = 1.6;
const WHEEL: f64 = 0.0016;
const PINCH: f64 = 0.012;
/// A line of the wheel, as Chromium counts it.
const LINE: f64 = 100.0 / 3.0;

/// What the button of the mouse is held on.
pub struct Hold {
    of: Held,
    at: Spot,
    is_moved: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Held {
    Map,
    Lasso,
    Small,
}

/// Follows a held button wherever the mouse goes. Called while the map is painted.
pub fn follow(page: WeakEntity<TasteMapPage>, window: &mut Window) {
    let moved = page.clone();
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture {
            let _ = moved.update(cx, |page, cx| page.drag(event, cx));
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && event.button == MouseButton::Left {
            let _ = page.update(cx, |page, cx| page.let_go(event, cx));
        }
    });
}

impl TasteMapPage {
    /// The map hears the mouse and the keys.
    pub(super) fn touched(&self, map: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        let cursor = match self.tool {
            _ if self.is_dragged() => CursorStyle::ClosedHand,
            Tool::Island => CursorStyle::PointingHand,
            Tool::Area | Tool::Lasso => CursorStyle::Crosshair,
        };
        map.cursor(cursor)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::press))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::ask))
            .on_mouse_move(cx.listener(|page, event: &MouseMoveEvent, _, cx| page.look(event.position, cx)))
            .on_scroll(cx.listener(Self::roll))
            .on_key_down(cx.listener(Self::on_key))
            .on_hover(cx.listener(|page, is_over: &bool, _, cx| {
                if !is_over {
                    page.look_away(cx);
                }
            }))
    }

    /// The map is being moved, or songs are being drawn round.
    pub(super) fn is_dragged(&self) -> bool {
        self.hold.as_ref().is_some_and(|hold| hold.is_moved && hold.of != Held::Small)
    }

    fn spot_at(&self, position: Point<Pixels>) -> Spot {
        let from = position - self.bounds.origin;
        spot((f32::from(from.x) / ZOOM) as f64, (f32::from(from.y) / ZOOM) as f64)
    }

    /// The song at this place of the screen.
    fn near(&self, at: Spot, reach: f64) -> Option<usize> {
        let chart = self.chart()?;
        chart.grid.near(&chart.dots, self.camera, self.zoom(), at, reach)
    }

    fn press(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let at = self.spot_at(event.position);
        let of = if self.tool == Tool::Lasso || event.modifiers.alt { Held::Lasso } else { Held::Map };
        self.lasso = if of == Held::Lasso { vec![self.camera.on_map(at)] } else { Vec::new() };
        self.hold = Some(Hold { of, at, is_moved: false });
        cx.notify();
    }

    pub(super) fn press_small(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.hold = Some(Hold { of: Held::Small, at: Spot::default(), is_moved: false });
        self.look_at(event.position, cx);
    }

    /// The middle of the box goes to the place of the small map under the mouse.
    fn look_at(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        const ASIDE: f64 = 12.0;
        let (at, side) = (self.spot_at(position), SMALL as f64);
        let exact = |length: Pixels| (f32::from(length) / ZOOM) as f64;
        let corner = spot(exact(self.bounds.size.width) - ASIDE - side, exact(self.bounds.size.height) - ASIDE - side);
        let place = spot((at.x - corner.x) / side, (at.y - corner.y) / side);
        self.flight = None;
        self.camera = plane::Camera::over(place, self.camera.k, self.view);
        cx.notify();
    }

    fn drag(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let at = self.spot_at(event.position);
        let Some(hold) = &mut self.hold else { return };
        if !event.dragging() {
            // Let go outside the window.
            self.hold = None;
            self.lasso.clear();
            return cx.notify();
        }
        if hold.of == Held::Small {
            return self.look_at(event.position, cx);
        }
        hold.is_moved |= at.far_from(hold.at) > STILL;
        if !hold.is_moved {
            return;
        }
        if hold.of == Held::Lasso {
            self.lasso.push(self.camera.on_map(at));
        } else {
            let from = std::mem::replace(&mut hold.at, at);
            self.flight = None;
            self.camera = self.camera.moved(at.x - from.x, at.y - from.y);
            self.hovered = None;
        }
        cx.notify();
    }

    fn let_go(&mut self, event: &MouseUpEvent, cx: &mut Context<Self>) {
        let Some(hold) = self.hold.take() else { return };
        let (lasso, is_adding) = (std::mem::take(&mut self.lasso), event.modifiers.shift);
        match hold.of {
            Held::Small => {}
            Held::Map if hold.is_moved => {}
            Held::Lasso if hold.is_moved => {
                let songs = self.chart().map(|chart| plane::inside(&chart.dots, &lasso)).unwrap_or_default();
                self.pick(songs, None, is_adding);
            }
            _ if event.click_count == 2 && self.hovered.is_some() => self.open_song(self.hovered, cx),
            _ => self.click(hold.at, is_adding),
        }
        cx.notify();
    }

    fn click(&mut self, at: Spot, is_adding: bool) {
        let Some(chart) = self.chart().cloned() else { return };
        if self.tool == Tool::Area {
            let (place, reach) = (self.camera.on_map(at), AREA / self.camera.k);
            let is_in = |song: &usize| chart.dots[*song].at.far_from(place) <= reach;
            return self.pick((0..chart.dots.len()).filter(is_in).collect(), None, is_adding);
        }
        let island = self.near(at, PICKS).map(|song| chart.songs[song].island).or(self.hovered_island);
        match island {
            Some(island) => self.pick(chart.of_island(island), Some(island), is_adding),
            None if is_adding => {}
            None => self.unpick(),
        }
    }

    /// Picks these songs, or adds them to those picked.
    fn pick(&mut self, songs: Vec<usize>, island: Option<usize>, is_adding: bool) {
        if songs.is_empty() {
            return;
        }
        self.picked = Some(match self.picked.take().filter(|_| is_adding) {
            Some(picked) => {
                Picked { songs: Rc::new(picked.songs.iter().copied().chain(songs).collect()), island: None }
            }
            None => Picked { songs: Rc::new(songs.into_iter().collect()), island },
        });
        self.add_up();
    }

    pub(super) fn unpick(&mut self) {
        self.picked = None;
        self.add_up();
    }

    /// The mouse goes over the map.
    fn look(&mut self, position: Point<Pixels>, cx: &mut Context<Self>) {
        if self.is_dragged() {
            return;
        }
        let at = self.spot_at(position);
        let hovered = self.near(at, SHOWS);
        let is_on = |label: &&super::Label| {
            (label.at.x - at.x).abs() < 70.0 && at.y < label.at.y + 6.0 && at.y > label.at.y - label.size - 4.0
        };
        let label = self.labels.iter().find(is_on).filter(|_| hovered.is_none());
        let island = label.map(|label| label.island);
        let area = (self.tool == Tool::Area).then_some(at);
        if (hovered, island, area) == (self.hovered, self.hovered_island, self.area) {
            return;
        }
        let is_other_island = island != self.hovered_island;
        (self.hovered, self.hovered_island, self.area) = (hovered, island, area);
        if is_other_island {
            self.add_up();
        }
        cx.notify();
    }

    fn look_away(&mut self, cx: &mut Context<Self>) {
        (self.hovered, self.hovered_island, self.area) = (None, None, None);
        self.add_up();
        cx.notify();
    }

    fn roll(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let up = match event.delta {
            ScrollDelta::Pixels(by) => f32::from(by.y) as f64,
            ScrollDelta::Lines(by) => by.y as f64 * LINE,
        };
        let speed = if event.modifiers.control { PINCH } else { WHEEL };
        self.flight = None;
        self.camera = self.camera.nearer(self.fitted, self.spot_at(event.position), (up * speed).exp());
        cx.stop_propagation();
        cx.notify();
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let modifiers = event.keystroke.modifiers;
        if self.naming.is_some() || modifiers.control || modifiers.alt || modifiers.platform {
            return;
        }
        let nearer = |page: &Self, factor: f64| page.camera.nearer(page.fitted, page.view.middle(), factor);
        match event.keystroke.key.as_str() {
            "+" | "=" => self.fly(nearer(self, STEP), cx),
            "-" => self.fly(nearer(self, 1.0 / STEP), cx),
            "0" => self.fly(self.fitted, cx),
            "escape" if self.picked.is_some() => {
                self.unpick();
                cx.notify();
            }
            "escape" if self.parts.navigation.read(cx).is_spread() => self.set_spread(false, window, cx),
            // The map has the keyboard as a control has, but Space presses nothing on it.
            "space" if !modifiers.shift => self.play(Press::PlayPause, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    fn play(&self, press: Press, cx: &App) {
        self.parts.deck.read(cx).press(press);
    }

    fn play_list(&self, list: Vec<String>, is_shuffled: bool, cx: &App) {
        self.play(Press::List { list, is_shuffled, from: Source::SONGS }, cx);
    }

    fn is_smart(&self, cx: &App) -> bool {
        self.parts.deck.read(cx).bar().is_smart
    }

    fn open_song(&self, song: Option<usize>, cx: &mut Context<Self>) {
        let id = self.chart().zip(song).map(|(chart, song)| chart.songs[song].song_id.clone());
        if let Some(id) = id {
            self.parts.open(Page::Song { id }, cx);
        }
    }

    /// What can be done with the song under the mouse.
    fn ask(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some(song) = self.near(self.spot_at(event.position), ASKS) else { return };
        let words = cx.global::<Words>().clone();
        let page = cx.weak_entity();
        let item = |key: &str, icon: &'static str, act: fn(&mut Self, usize, &mut Context<Self>)| {
            let page = page.clone();
            let item = MenuItem::new(words.t(key), move |_, cx| {
                let _ = page.update(cx, |page, cx| act(page, song, cx));
            });
            item.icon(icon)
        };
        let journey = if self.journey_from.is_some_and(|from| from != song) {
            item("tasteMap.journeyEnd", "flag", Self::end_journey)
        } else {
            item("tasteMap.journeyStart", "route", |page, song, cx| {
                (page.journey_from, page.journey) = (Some(song), Rc::default());
                cx.notify();
            })
        };
        let play = item("tasteMap.playNow", "play_arrow", |page, song, cx| {
            let Some(chart) = page.chart() else { return };
            page.play_list(chart.ids(&[song]), false, cx);
        });
        let more = item("smartShuffle.moreLike", "auto_fix", |page, song, cx| {
            let Some(song) = page.chart().map(|chart| &chart.songs[song]) else { return };
            let like = Steer::MoreLike { song: song.song_id.clone(), title: song.title.clone() };
            page.play(Press::Steer(like), cx);
        });
        let menu = Menu::new()
            .item(play)
            .item(item("tasteMap.radio", "radio", Self::radio))
            .item(more)
            .line()
            .item(journey)
            .item(item("tasteMap.songInfo", "info", |page, song, cx| page.open_song(Some(song), cx)));
        cx.stop_propagation();
        Menus::show(menu, event.position, window, cx);
    }

    /// The whole library, from this song on to what is near it.
    fn radio(&mut self, song: usize, cx: &mut Context<Self>) {
        let Some(chart) = self.chart() else { return };
        let rest = (0..chart.songs.len()).filter(|other| *other != song);
        let songs: Vec<usize> = std::iter::once(song).chain(rest).collect();
        let name = Some(chart.songs[song].title.clone());
        self.play_list(chart.ids(&songs), false, cx);
        self.play(Press::Steer(Steer::Follow { on: true, name }), cx);
    }

    /// Finds the way across the map to this song.
    fn end_journey(&mut self, to: usize, cx: &mut Context<Self>) {
        let (Some(chart), Some(from)) = (self.chart(), self.journey_from) else { return };
        let Some(live) = self.parts.live(cx) else { return };
        let id = |song: usize| chart.songs[song].song_id.clone();
        let way = live.journey(id(from), id(to), cx);
        self.going = cx.spawn(async move |page, cx| {
            let way = way.await;
            let _ = page.update(cx, |page, cx| match way {
                Ok(way) => {
                    if way.is_empty() {
                        let said = cx.global::<Words>().t("tasteMap.journeyNone");
                        page.parts.tell(notice("tasteMapJourney", said), cx);
                    }
                    let places = page.chart().map(|chart| chart.places(way.iter().map(String::as_str)));
                    page.journey = Rc::new(places.unwrap_or_default());
                    cx.notify();
                }
                Err(error) => log::warn!("a way across the taste map: {error}"),
            });
        });
    }

    pub(super) fn forget_journey(&mut self, cx: &mut Context<Self>) {
        (self.journey_from, self.journey) = (None, Rc::default());
        cx.notify();
    }

    pub(super) fn play_journey(&self, cx: &App) {
        let Some(chart) = self.chart().filter(|_| !self.journey.is_empty()) else { return };
        if self.is_smart(cx) {
            self.play(Press::SmartShuffle, cx);
        }
        self.play_list(chart.ids(&self.journey), false, cx);
    }

    /// The songs picked, by their ids.
    fn picked_ids(&self) -> Vec<String> {
        self.chart().zip(self.sum.as_ref()).map(|(chart, sum)| chart.ids(&sum.songs)).unwrap_or_default()
    }

    /// Smart Shuffle plays the songs picked.
    pub(super) fn play_picked(&self, cx: &App) {
        let is_smart = self.is_smart(cx);
        self.play_list(self.picked_ids(), is_smart, cx);
        if !is_smart {
            self.play(Press::SmartShuffle, cx);
        }
    }

    pub(super) fn lean_to_picked(&self, cx: &App) {
        let words = cx.global::<Words>();
        let name = self.picked_name(words).unwrap_or_else(|| self.picked_count(words));
        let lens = Steer::Lens { tierlist: None, songs: self.picked_ids(), name: Some(name.to_string()) };
        self.play(Press::Steer(lens), cx);
    }

    pub(super) fn save_picked(&self, cx: &App) {
        let words = cx.global::<Words>();
        let name = self.picked_name(words).unwrap_or_else(|| words.t("tasteMap.selectionPlaylist")).to_string();
        let (songs, called) = (self.picked_ids(), name.clone());
        let create = move |host: &nemora_shell::native::Native| {
            commands::playlist_create(host.clone(), host.app(), called, Some(songs), None)
        };
        self.parts.work("a playlist of the taste map", cx, create, move |saved, parts, cx| {
            let words = cx.global::<Words>();
            let failed =
                |why: Option<&str>| why.map_or_else(|| words.t("tasteMap.saveFailed"), |why| why.to_owned().into());
            let said = match saved {
                Ok(saved) if saved["success"].as_bool() == Some(true) => {
                    words.with("tasteMap.saved", &Options::new().text("name", &name))
                }
                Ok(saved) => failed(saved["message"].as_str()),
                Err(error) => failed(Some(&error)),
            };
            parts.tell(notice("tasteMapPlaylist", said), cx);
        });
    }

    /// Gives the island its name; an empty one gives back its own.
    pub(super) fn name_island(&mut self, island: usize, name: String, cx: &mut Context<Self>) {
        let Some(live) = self.parts.live(cx) else { return };
        let named = live.name_island(island, name, cx);
        self.going = cx.spawn(async move |page, cx| {
            let named = named.await;
            let _ = page.update(cx, |page, cx| match named {
                Ok(()) => page.read(false, cx),
                Err(error) => log::warn!("the name of an island: {error}"),
            });
        });
    }
}
