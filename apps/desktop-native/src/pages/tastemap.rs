//! The taste map (`TasteMapPage.tsx`): the library laid out by how it is listened to. One can move
//! about it, come nearer, pick songs of it and let Smart Shuffle play them, or go from one song to
//! another across it.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui_kit::base::input::InputState;
use gpui_kit::*;
use nemora_app::events::Batch;
use nemora_app::sound::song_of;
use nemora_core::library::SongRow;
use nemora_core::listening;
use nemora_core::shuffle::Options as Leanings;
use nemora_core::tastemap::Island;
use nemora_core::time::{now_ms, parse_day};
use nemora_i18n::Options;
use nemora_shell::clock::local_day;
use nemora_shell::commands::rows_for;

use self::chart::{Chart, Sum};
use self::hand::Hold;
use self::paint::{Label, Mode, Scene};
use self::plane::{Camera, Spot, View};
use super::PageView;
use crate::css::{ZOOM, css, tw};

use crate::gradient::render_image;
use crate::parts::Parts;
use crate::primitives::EmptyState;
use crate::shelf::{self, Changed, Reader};
use crate::songs::ROW_THUMB;
use crate::theme::{Appearance, Tokens};
use crate::tierlists;
use crate::timing::Ticker;
use crate::words::Words;

mod cards;
mod chart;
mod frame;
mod hand;
mod land;
mod paint;
mod plane;

/// The small map in the corner, in CSS pixels.
const SMALL: f32 = 148.0;
/// How many songs of the queue the way ahead goes through, after the playing one.
const AHEAD: usize = 12;
/// How long the camera is on its way, and the songs come up.
const FLIGHT: Duration = Duration::from_millis(420);
const COMING_UP: Duration = Duration::from_millis(650);
/// The seconds in which the ring round the playing song spreads, and how often it is drawn.
const PULSE: f64 = 1.6;
const PULSE_STEP: Duration = Duration::from_millis(33);

/// What a press on the map picks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tool {
    Island,
    Area,
    Lasso,
}

/// The map as it was read.
enum Map {
    Coming,
    Missing,
    Here(Arc<Chart>),
}

/// The songs picked, by their places, and the island they are when they are one.
struct Picked {
    songs: Rc<HashSet<usize>>,
    island: Option<usize>,
}

/// The land, and the small map.
struct Pictures {
    land: Arc<RenderImage>,
    small: Arc<RenderImage>,
}

/// The camera on its way.
struct Flight {
    from: Camera,
    to: Camera,
    begun: Instant,
}

pub struct TasteMapPage {
    parts: Parts,
    map: Map,
    /// How strongly Smart Shuffle leans, and by what, as the map shows it.
    weighs: (f64, Leanings),
    is_stale: bool,
    is_redrawing: bool,
    reading: Task<()>,
    covers: Rc<HashMap<usize, PathBuf>>,
    covering: Task<()>,
    pictures: Option<Pictures>,
    /// What the pictures are of: the layout, the theme and the pixels of the small one.
    painted: Option<(String, Appearance, u32)>,
    painting: Task<()>,

    mode: Mode,
    tool: Tool,
    bounds: Bounds<Pixels>,
    view: View,
    fitted: Camera,
    camera: Camera,
    flight: Option<Flight>,
    /// When the songs began to come up, and how far they have, 0 to 1.
    comes_up: Option<Instant>,
    shown: f64,
    labels: Vec<Label>,

    hovered: Option<usize>,
    hovered_island: Option<usize>,
    picked: Option<Picked>,
    /// What the songs picked, or the island under the mouse, add up to.
    sum: Option<Sum>,
    hold: Option<Hold>,
    lasso: Vec<Spot>,
    /// Where the mouse is, with the tool that picks an area.
    area: Option<Spot>,

    song: Option<String>,
    queue: Vec<String>,
    /// The songs heard in this session.
    heard: Vec<String>,
    hearing: Task<()>,
    trail: Rc<Vec<usize>>,
    route: Rc<Vec<usize>>,
    pulse: Ticker,
    spread: f64,

    journey_from: Option<usize>,
    journey: Rc<Vec<usize>>,
    going: Task<()>,

    search: Option<Entity<InputState>>,
    found: Vec<usize>,
    naming: Option<Entity<InputState>>,
    focus: FocusHandle,
}

/// Whether the map is another one, or tells something else of its songs, after this.
fn is_changed(batch: &Batch) -> bool {
    batch.songs_structural || batch.blacklist || tierlists::is_changed(batch)
}

fn ease_out(share: f64) -> f64 {
    1.0 - (1.0 - share).powi(3)
}

impl TasteMapPage {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.subscribe(&parts.shelf, |page, _, Changed(batch), cx| {
            if is_changed(batch) {
                page.is_stale = true;
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.deck, |page, _, cx| page.follow_player(cx)).detach();
        cx.observe(&parts.navigation, |_, _, cx| cx.notify()).detach();
        cx.on_release(|page, cx| page.drop_pictures(cx)).detach();
        let fitted = Camera::fitted(View::default());
        let mut page = Self {
            map: Map::Coming,
            weighs: parts.deck.read(cx).bar().weighs,
            is_stale: true,
            is_redrawing: false,
            reading: Task::ready(()),
            covers: Rc::default(),
            covering: Task::ready(()),
            pictures: None,
            painted: None,
            painting: Task::ready(()),
            mode: Mode::Cover,
            tool: Tool::Island,
            bounds: Bounds::default(),
            view: View::default(),
            fitted,
            camera: fitted,
            flight: None,
            comes_up: None,
            shown: 1.0,
            labels: Vec::new(),
            hovered: None,
            hovered_island: None,
            picked: None,
            sum: None,
            hold: None,
            lasso: Vec::new(),
            area: None,
            song: None,
            queue: Vec::new(),
            heard: Vec::new(),
            hearing: Task::ready(()),
            trail: Rc::default(),
            route: Rc::default(),
            pulse: Ticker::default(),
            spread: 0.0,
            journey_from: None,
            journey: Rc::default(),
            going: Task::ready(()),
            search: None,
            found: Vec::new(),
            naming: None,
            focus: cx.focus_handle().tab_stop(true),
            parts: parts.clone(),
        };
        page.hear(cx);
        page.follow_player(cx);
        page
    }

    fn chart(&self) -> Option<&Arc<Chart>> {
        match &self.map {
            Map::Here(chart) => Some(chart),
            _ => None,
        }
    }

    /// Reads the map, laid out from nothing when it `is_fresh`.
    fn read(&mut self, is_fresh: bool, cx: &mut Context<Self>) {
        self.is_stale = false;
        self.weighs = self.parts.deck.read(cx).bar().weighs;
        let weighs = self.weighs;
        let Some(live) = self.parts.live(cx) else {
            let shelf = self.parts.shelf.clone();
            let read = move |reader: &Reader| Chart::saved(reader, weighs.0, &weighs.1);
            self.reading = shelf::ask(self, &shelf, cx, read, Self::take);
            return;
        };
        let chart = live.taste_map(weighs, is_fresh, cx, Chart::new);
        self.reading = cx.spawn(async move |page, cx| {
            let chart = chart.await;
            let _ = page.update(cx, |page, cx| page.take(chart, cx));
        });
    }

    fn take(&mut self, chart: Result<Chart, String>, cx: &mut Context<Self>) {
        self.is_redrawing = false;
        cx.notify();
        let chart = match chart {
            Ok(chart) => Arc::new(chart),
            Err(error) => {
                log::warn!("the taste map: {error}");
                if self.chart().is_none() {
                    self.map = Map::Missing;
                }
                return;
            }
        };
        let is_empty = chart.songs.is_empty();
        let now = if is_empty { Map::Missing } else { Map::Here(chart.clone()) };
        let before = match std::mem::replace(&mut self.map, now) {
            Map::Here(before) => Some(before),
            _ => None,
        };
        let is_laid_anew = before.as_ref().is_none_or(|before| before.hash != chart.hash);
        if let Some(before) = before {
            self.carry_over(&before, &chart, is_laid_anew);
        }
        // A window that only shows a profile shows it as it stands.
        if is_laid_anew && !is_empty && !cx.reduce_motion() && self.parts.live(cx).is_some() {
            self.comes_up = Some(cx.background_executor().now());
            self.shown = 0.0;
        }
        self.read_covers(&chart, cx);
        self.place_music(cx);
        self.add_up();
    }

    /// Keeps what is chosen when the songs are in other places of the list.
    fn carry_over(&mut self, before: &Chart, after: &Chart, is_laid_anew: bool) {
        let one = |song: Option<usize>| before.moved(song, after).first().copied();
        self.hovered = one(self.hovered);
        self.hovered_island = None;
        self.journey_from = one(self.journey_from);
        self.journey = Rc::new(before.moved(self.journey.iter().copied(), after));
        self.found = before.moved(self.found.iter().copied(), after);
        if let Some(picked) = self.picked.take() {
            let songs: HashSet<usize> = before.moved(picked.songs.iter().copied(), after).into_iter().collect();
            let island = picked.island.filter(|_| !is_laid_anew);
            self.picked = (!songs.is_empty()).then(|| Picked { songs: Rc::new(songs), island });
        }
    }

    fn read_covers(&mut self, chart: &Arc<Chart>, cx: &mut Context<Self>) {
        let (shelf, chart) = (self.parts.shelf.clone(), chart.clone());
        let read = move |reader: &Reader| {
            let ids: Vec<String> = chart.songs.iter().map(|song| song.song_id.clone()).collect();
            let rows = reader.db(|db| rows_for(db, &ids))?;
            let cover = |row: &SongRow| {
                Some((*chart.by_id.get(&row.song_id)?, reader.cover(row.cover_hash.as_deref(), ROW_THUMB)?))
            };
            Ok(rows.iter().filter_map(cover).collect::<HashMap<_, _>>())
        };
        self.covering = shelf::ask(self, &shelf, cx, read, |page, covers, cx| {
            match covers {
                Ok(covers) => page.covers = Rc::new(covers),
                Err(error) => log::warn!("the covers of the taste map: {error}"),
            }
            cx.notify();
        });
    }

    /// The player went on, or Smart Shuffle leans otherwise.
    fn follow_player(&mut self, cx: &mut Context<Self>) {
        let deck = self.parts.deck.clone();
        let bar = deck.read(cx).bar();
        let song = bar.song.as_ref().map(|song| song_of(&song.id).to_owned());
        let playing = usize::from(bar.queue.current.is_some());
        let ahead = bar.queue.songs.iter().skip(bar.queue.current.unwrap_or(0)).take(playing + AHEAD);
        let queue: Vec<String> = ahead.map(|song| song_of(song).to_owned()).collect();
        let (is_playing, weighs) = (bar.is_playing, bar.weighs);
        if self.weighs != weighs && !self.is_stale {
            self.is_stale = true;
            cx.notify();
        }
        let is_other = self.song != song;
        if is_other || self.queue != queue {
            (self.song, self.queue) = (song, queue);
            self.place_music(cx);
        }
        if is_other {
            self.hear(cx);
        }
        self.beat(is_playing, cx);
    }

    /// Lets the ring round the playing song spread while there is something to be heard.
    fn beat(&mut self, is_playing: bool, cx: &mut Context<Self>) {
        let is_on = is_playing && self.current().is_some() && !cx.reduce_motion();
        self.pulse.run(is_on, PULSE_STEP, Self::spread_on, cx);
        if !is_on && self.spread != 0.0 {
            self.spread = 0.0;
            cx.notify();
        }
    }

    fn spread_on(&mut self, cx: &mut Context<Self>) {
        self.spread = (self.spread + self.pulse.elapsed(cx) / PULSE).fract();
        cx.notify();
    }

    /// Reads what was heard in this session.
    fn hear(&mut self, cx: &mut Context<Self>) {
        let shelf = self.parts.shelf.clone();
        let read = |reader: &Reader| reader.db(|db| listening::session(db, now_ms()));
        self.hearing = shelf::ask(self, &shelf, cx, read, |page, heard, cx| {
            match heard {
                Ok(heard) => page.heard = heard,
                Err(error) => log::warn!("what was heard in this session: {error}"),
            }
            page.place_music(cx);
        });
    }

    /// Finds what was heard and what comes next on the map.
    fn place_music(&mut self, cx: &mut Context<Self>) {
        if let Map::Here(chart) = &self.map {
            let playing = self.song.as_ref().filter(|song| self.heard.last() != Some(song));
            self.trail = Rc::new(chart.places(self.heard.iter().chain(playing).map(String::as_str)));
            self.route = Rc::new(chart.places(self.queue.iter().map(String::as_str)));
        }
        let is_playing = self.parts.deck.read(cx).bar().is_playing;
        self.beat(is_playing, cx);
        cx.notify();
    }

    /// Where the playing song is on the map.
    fn current(&self) -> Option<usize> {
        self.chart()?.by_id.get(self.song.as_ref()?).copied()
    }

    /// Sums up the songs picked, or else the island under the mouse.
    fn add_up(&mut self) {
        let Some(chart) = self.chart() else { return self.sum = None };
        self.sum = match (&self.picked, self.hovered_island) {
            (Some(picked), _) => {
                let mut songs: Vec<usize> = picked.songs.iter().copied().collect();
                songs.sort_unstable();
                chart.sum(songs, picked.island)
            }
            (None, Some(island)) => chart.sum(chart.of_island(island), Some(island)),
            (None, None) => None,
        };
    }

    fn drop_pictures(&mut self, cx: &mut App) {
        if let Some(Pictures { land, small }) = self.pictures.take() {
            cx.drop_image(land, None);
            cx.drop_image(small, None);
        }
    }

    /// Has the land and the small map painted when the layout, the theme or the scale is another.
    fn paint_land(&mut self, t: &Tokens, window: &Window, cx: &mut Context<Self>) {
        let Some(chart) = self.chart().cloned() else { return };
        let side = (SMALL * ZOOM * window.scale_factor()).round() as u32;
        let wanted = (chart.hash.clone(), t.appearance, side);
        if self.painted.as_ref() == Some(&wanted) {
            return;
        }
        self.painted = Some(wanted);
        let colors = land::Colors::of(t.appearance == Appearance::Dark);
        let ink = [t.ink.r, t.ink.g, t.ink.b];
        let paint = move || Pictures {
            land: render_image(chart.land.picture(colors)),
            small: render_image(chart.land.small_picture(&chart.dots, side, colors, ink)),
        };
        if self.parts.live(cx).is_none() {
            self.drop_pictures(cx);
            self.pictures = Some(paint());
            return;
        }
        let pictures = cx.background_spawn(async move { paint() });
        self.painting = cx.spawn(async move |page, cx| {
            let pictures = pictures.await;
            let _ = page.update(cx, |page, cx| {
                page.drop_pictures(cx);
                page.pictures = Some(pictures);
                cx.notify();
            });
        });
    }

    /// The box is there: what is in the middle of it stays there when its size is another. Whether
    /// it is.
    fn fit(&mut self, bounds: Bounds<Pixels>) -> bool {
        self.bounds = bounds;
        let css = |length: Pixels| (f32::from(length) / ZOOM).floor() as f64;
        let view = View { width: css(bounds.size.width), height: css(bounds.size.height) };
        if view == self.view {
            return false;
        }
        let fitted = Camera::fitted(view);
        if let Some(flight) = self.flight.take() {
            self.camera = flight.to;
        }
        self.camera = if self.view == View::default() {
            fitted
        } else {
            let middle = self.camera.on_map(self.view.middle());
            Camera::over(middle, self.zoom() * fitted.k, view)
        };
        (self.view, self.fitted) = (view, fitted);
        true
    }

    fn zoom(&self) -> f64 {
        self.camera.zoom(self.fitted)
    }

    /// Takes the camera there, at once when nothing is to move.
    fn fly(&mut self, to: Camera, cx: &mut Context<Self>) {
        if cx.reduce_motion() {
            (self.camera, self.flight) = (to, None);
        } else {
            self.flight = Some(Flight { from: self.camera, to, begun: cx.background_executor().now() });
        }
        cx.notify();
    }

    /// Puts a song in the middle, near enough to see its cover.
    fn fly_to(&mut self, song: usize, cx: &mut Context<Self>) {
        const NEAR: f64 = 9.0;
        let Some(dot) = self.chart().map(|chart| chart.dots[song]) else { return };
        let k = self.camera.k.max(self.fitted.k * NEAR);
        self.fly(Camera::over(dot.at, k, self.view), cx);
    }

    /// What moves by the clock goes to where it is now; true while there is more of it.
    fn go_on(&mut self, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let share = |begun: Instant, long: Duration| ((now - begun).as_secs_f64() / long.as_secs_f64()).clamp(0.0, 1.0);
        if let Some(Flight { from, to, begun }) = &self.flight {
            let share = share(*begun, FLIGHT);
            self.camera = from.towards(*to, ease_out(share));
            if share >= 1.0 {
                self.flight = None;
            }
        }
        if let Some(begun) = self.comes_up {
            let share = share(begun, COMING_UP);
            self.shown = ease_out(share);
            if share >= 1.0 {
                self.comes_up = None;
            }
        }
        self.flight.is_some() || self.comes_up.is_some()
    }

    /// What the islands are called.
    fn names(&self, words: &Words) -> Vec<SharedString> {
        let name = |island: &Island| match island.user_name.as_ref().or(island.name.as_ref()) {
            _ if island.loose => words.t("tasteMap.loose"),
            Some(name) => name.clone().into(),
            None => words.with("tasteMap.islandN", &Options::new().text("n", (island.id + 1).to_string())),
        };
        self.chart().map(|chart| chart.islands.iter().map(name).collect()).unwrap_or_default()
    }

    /// What is to be drawn in the box. Its size is known only now.
    fn scene(&mut self, bounds: Bounds<Pixels>, window: &Window, cx: &mut Context<Self>) -> Option<Scene> {
        if self.fit(bounds) {
            // The cards beside songs were placed by the size before.
            window.request_animation_frame();
        }
        let chart = self.chart()?.clone();
        let names = self.names(cx.global::<Words>());
        let zoom = self.zoom();
        self.labels = paint::labels(&chart, &names, self.camera, zoom, self.view, window);
        Some(Scene {
            land: self.pictures.as_ref().map(|pictures| pictures.land.clone()),
            camera: self.camera,
            zoom,
            view: self.view,
            mode: self.mode,
            picked: self.picked.as_ref().map(|picked| picked.songs.clone()),
            labels: self.labels.clone(),
            covers: self.covers.clone(),
            pictures: self.parts.covers.clone(),
            shown: self.shown,
            today: parse_day(&local_day()).unwrap_or(0),
            hovered: self.hovered,
            trail: self.trail.clone(),
            route: self.route.clone(),
            journey: self.journey.clone(),
            current: self.current(),
            pulse: self.spread,
            area: self.area.filter(|_| self.tool == Tool::Area).map(|at| (at, hand::AREA)),
            lasso: self.lasso.clone(),
            chart,
        })
    }
}

impl PageView for TasteMapPage {}

impl Render for TasteMapPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.is_stale {
            self.read(false, cx);
        }
        if self.go_on(cx) {
            window.request_animation_frame();
        }
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        self.paint_land(&t, window, cx);
        let header = self.header(&t, &words, window, cx);
        let chips = self.chips(&t, &words, window, cx);
        let legend = self.legend(&t, &words);
        let map = match self.map {
            Map::Coming => div().flex_1().mb(tw(4.0)).rounded(css(12.0)).bg(t.surface_1),
            Map::Missing => {
                let empty = EmptyState::new("bubble_chart", words.t("tasteMap.unavailable"));
                div().flex_1().flex().items_center().justify_center().child(empty)
            }
            Map::Here(_) => self.map_box(&t, &words, window, cx),
        };
        let page = div().flex().flex_col().size_full().child(header).child(chips).child(legend).child(map);
        let page = page.pr(tw(8.0)).pt(tw(5.0));
        if self.parts.navigation.read(cx).is_spread() { page.pl(tw(4.0)).pb(tw(4.0)) } else { page.pl(css(26.0)) }
    }
}
