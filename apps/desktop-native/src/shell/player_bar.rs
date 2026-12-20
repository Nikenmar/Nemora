//! `SongsControlsContainer/`: the song on the left, the controls over the seek bar in the middle,
//! the window's modes, the sound and the volume on the right.

use std::time::Duration;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::smart_shuffle::{Mode, Steer};
use nemora_app::sound::{Unit, speed_label};
use nemora_app::view_state::Repeat;

use super::controls::{PlayButton, volume_icon, volume_slider};
use super::faces::faces;
use super::light::bar_light;
use super::seek_row::SeekRow;
use super::up_next;
use super::{Size, placed};
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Menus, Prompts, Tip};
use crate::motion::{
    CLEAR, Curve, LONG, NOTHING, Passage, Timing, following, landing, ms, passing, queue_button, rising, scaled,
    shifted,
};
use crate::navigation::Page;
use crate::parts::Parts;
use crate::player::{Bar, Live, Press};
use crate::primitives::link::{cut, link, piece};
use crate::primitives::{Button, Size as ButtonSize, Variant, icon, sound_tag, tabular, text};
use crate::prompts;
use crate::shapes::Shape;
use crate::song_menu;
use crate::theme::Tokens;
use crate::words::Words;

/// From a song's start to the question what the session teaches: the play before it is recorded by
/// then.
const SESSION_AFTER: Duration = Duration::from_millis(1500);

pub struct PlayerBar {
    parts: Parts,
    seek_row: Entity<SeekRow>,
    /// The song Smart Shuffle has put in the player.
    smart_song: Option<String>,
    /// Whether the plays of this session teach Smart Shuffle.
    is_listening: Option<bool>,
    asking: Option<Task<()>>,
    hand: Hand,
}

/// How long the old cover takes to go before the new one comes.
const COVER_OUT: Duration = ms(140);

/// How the bar passes from one song to the next (`useTrackChangeMotion`): the old cover dims away
/// where it is and the new one settles in, the old lines rise away while the new title and then the
/// artists rise in under them, and the heart glides to the new title's end. Not with the first song.
#[derive(Default)]
struct Hand {
    song: Option<String>,
    /// Whether the song before it was one too.
    is_from_song: bool,
    /// Whether Up next stands where the artists are.
    is_next: Option<bool>,
    /// Whether Up next and the artists took each other's place since the song came.
    is_swap: bool,
}

impl Hand {
    fn follow(&mut self, song: Option<&str>, is_next: bool) {
        if self.song.as_deref() != song {
            self.is_from_song = self.song.is_some() && song.is_some();
            self.song = song.map(str::to_owned);
            self.is_swap = false;
        } else if self.is_next.is_some_and(|was| was != is_next) {
            self.is_swap = true;
        }
        self.is_next = Some(is_next);
    }

    fn cover(&self) -> Passage {
        if !self.is_from_song {
            return NOTHING;
        }
        let comes = Timing::new(ms(300), Curve::Arrive).after(COVER_OUT);
        Passage { from: scaled(CLEAR, 0.97), comes, to: CLEAR, goes: Timing::new(COVER_OUT, Curve::Leave) }
    }

    /// The lines of text, the title (0) first.
    fn line(&self, at: u64) -> Passage {
        if !self.is_from_song {
            return NOTHING;
        }
        let (below, above) = (shifted(CLEAR, Pixels::ZERO, css(8.0)), shifted(CLEAR, Pixels::ZERO, css(-7.0)));
        let comes = Timing::new(ms(380), Curve::Arrive).after(ms(110 + 55 * at));
        Passage { from: below, comes, to: above, goes: Timing::new(ms(220), Curve::Leave) }
    }

    /// The artists or Up next, which rises in place of the other one.
    fn second(&self) -> Passage {
        if self.is_swap { rising() } else { self.line(1) }
    }
}

impl PlayerBar {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |bar, _, cx| bar.follow(cx)).detach();
        cx.observe(&parts.navigation, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.sound_panel, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.up_next, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.faces, |_, _, cx| cx.notify()).detach();
        let seek_row = cx.new(|cx| SeekRow::new(parts.deck.clone(), cx));
        let hand = Hand::default();
        let mut bar = Self { parts, seek_row, smart_song: None, is_listening: None, asking: None, hand };
        bar.follow(cx);
        bar
    }

    /// Asks with every song of Smart Shuffle whether the user is listening or looking for something.
    fn follow(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let bar = self.parts.deck.read(cx).bar();
        let song = bar.song.as_ref().filter(|_| bar.is_smart).map(|song| song.id.clone());
        if song == self.smart_song {
            return;
        }
        if song.is_none() {
            self.is_listening = None;
        }
        self.asking = song.is_some().then(|| {
            cx.spawn(async move |bar, cx| {
                cx.background_executor().timer(SESSION_AFTER).await;
                let asked = bar.read_with(cx, |bar, cx| bar.parts.live(cx).map(Live::is_listening));
                let Ok(Some(asked)) = asked else { return };
                let Ok(is_listening) = asked.recv().await else { return };
                let _ = bar.update(cx, |bar, cx| {
                    bar.is_listening = is_listening;
                    cx.notify();
                });
            })
        });
        self.smart_song = song;
    }

    fn press(&self, press: Press) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let deck = self.parts.deck.clone();
        move |_, _, cx| deck.read(cx).press(press.clone())
    }

    fn toggle_page(&self, page: Page) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let navigation = self.parts.navigation.clone();
        move |_, _, cx| navigation.update(cx, |navigation, cx| navigation.toggle(page.clone(), cx))
    }

    fn open_page(&self, page: Page) -> impl Fn(&mut Window, &mut App) + 'static {
        let navigation = self.parts.navigation.clone();
        move |_, cx| navigation.update(cx, |navigation, cx| navigation.open(page.clone(), cx))
    }

    /// Opens another shape of the window.
    fn change_shape(&self, shape: Shape) -> impl Fn(&mut Window, &mut App) + 'static {
        let shapes = self.parts.shapes.clone();
        move |window, cx| shapes.update(cx, |shapes, cx| shapes.change(shape, window, cx))
    }

    /// What this session leans Smart Shuffle to, and the tierlist it looks through.
    fn modes(&self, cx: &App) -> Menu {
        let (words, deck) = (cx.global::<Words>(), self.parts.deck.read(cx));
        let steer = |label: SharedString, is_taken: bool, act: Steer| {
            let deck = self.parts.deck.clone();
            MenuItem::new(label, move |_, cx| deck.read(cx).press(Press::Steer(act.clone()))).checked(is_taken)
        };
        let bar = deck.bar();
        let modes = [None, Some(Mode::Comfort), Some(Mode::Discovery), Some(Mode::Rediscover), Some(Mode::Flow)]
            .map(|mode| steer(words.shuffle_mode(mode), bar.steering.mode == mode, Steer::Mode(mode)));
        let menu = Menu::new().items(modes);
        let tierlists = deck.live().map(|live| live.tierlists()).unwrap_or_default();
        if tierlists.is_empty() {
            return menu;
        }
        let lens = |tierlist: Option<String>, name: Option<String>| Steer::Lens { tierlist, songs: Vec::new(), name };
        let lenses = tierlists.into_iter().map(|(id, name)| {
            steer(name.clone().into(), bar.steering.lens.as_ref() == Some(&id), lens(Some(id), Some(name)))
        });
        let none = steer(words.t("smartShuffle.lensNone"), bar.steering.lens.is_none(), lens(None, None));
        let lenses = MenuItem::submenu(words.t("smartShuffle.lens"), Menu::new().item(none).items(lenses));
        menu.line().item(lenses.icon("filter_center_focus"))
    }

    /// What the bar has no button for.
    fn more(&self, cx: &App) -> Menu {
        let words = cx.global::<Words>();
        let panel = self.parts.sound_panel.clone();
        let sound = MenuItem::new(words.t("sound.title"), move |_, cx| {
            panel.update(cx, |panel, cx| panel.set_open(true, cx));
        });
        let equalizer = Page::Settings { section: Some("equalizer".to_owned()) };
        let shortcuts = MenuItem::new(words.t("settingsPage.appShortcuts"), |window, cx| {
            Prompts::show(prompts::shortcuts::prompt(), window, cx);
        });
        let bar = self.parts.deck.read(cx).bar();
        let why = bar.song.as_ref().filter(|song| bar.shows_reasons() && !song.id.is_empty()).map(|song| {
            let (id, title, parts) = (song.id.clone(), song.title.clone(), self.parts.clone());
            let why = MenuItem::new(words.t("smartShuffle.whyThisSong"), move |window, cx| {
                prompts::why_song::open(id.clone(), title.clone(), &parts, window, cx);
            });
            why.icon("auto_fix")
        });
        Menu::new()
            .item(shortcuts.icon("trail_length_short"))
            .line()
            .item(MenuItem::new(words.t("settingsPage.equalizer"), self.open_page(equalizer)).icon("graphic_eq"))
            .item(sound.icon("speed"))
            .line()
            .items(why)
            .item(MenuItem::new(words.t("player.showCurrentQueue"), self.open_page(Page::Queue)).icon("table_rows"))
            .line()
            .item(MenuItem::new(words.t("player.showMiniPlayer"), self.change_shape(Shape::Mini)).icon("pip"))
            .item(MenuItem::new(words.t("player.openInFullScreen"), self.change_shape(Shape::Full)).icon("fullscreen"))
    }

    /// `CurrentlyPlayingSongInfoContainer`.
    fn song(&mut self, t: &Tokens, bar: &Bar, size: Size, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let side = div().flex_1().min_w_0().h_full().flex().items_center().gap(tw(3.0)).pl(tw(4.0));
        let file = bar.song.as_ref().and_then(|song| song.cover.as_deref());
        let cover = self.parts.covers.cover(file, Stock::Song, css(48.0), window);
        let next = up_next::line(&self.parts, t.ink_dim, t.ink_faint, window, cx);
        self.hand.follow(bar.song.as_ref().map(|song| song.id.as_str()), next.is_some());
        let hand = &self.hand;
        let name = SharedString::from(bar.song.as_ref().map_or(String::new(), |song| song.id.clone()));
        let show_menu = {
            let parts = self.parts.clone();
            move |event: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                // Or else the title takes the focus the menu has just been given.
                cx.stop_propagation();
                if let Some(menu) = song_menu::of_playing(&parts, window, cx) {
                    Menus::show(menu, event.position, window, cx);
                }
            }
        };
        let cover = div()
            .debug_selector(|| "playing-cover".into())
            .on_mouse_down(MouseButton::Right, show_menu.clone())
            .flex_none()
            .size(tw(12.0))
            .rounded(css(6.0))
            .shadow(vec![BoxShadow {
                color: Rgba { a: 0.35, ..t.shade }.into(),
                offset: point(px(0.0), css(4.0)),
                // GPUI's blur radius is the Gaussian's sigma; CSS's is twice that.
                blur_radius: css(14.0) / 2.0,
                spread_radius: px(0.0),
                inset: false,
            }])
            .child(passing(
                "playing-cover",
                cover.map(|cover| (name.clone(), img(cover).size_full().rounded(css(6.0)))),
                hand.cover(),
            ));
        let travels = Timing::new(LONG, Curve::Spring);
        let cover = landing("bar-cover", "player-cover", cover).timing(travels, travels);
        let side = side.when(!size.is_narrow(), |d| d.child(cover));
        let Some(song) = &bar.song else { return side };
        // As wide as its text, so the heart sits right after the title.
        let title = cut(text(song.title.clone(), 14.0, 20.0, 600.0, t.ink))
            .child(Tip::of_cut_text("playing-title", song.title.clone()));
        let title = if bar.is_known {
            link("playing-title", title, self.open_page(Page::Song { id: song.id.clone() }), window, cx)
        } else {
            div().id("playing-title").min_w_0().child(title)
        };
        let title = div()
            .flex()
            .items_center()
            .child(title.on_mouse_down(MouseButton::Right, show_menu))
            // How it sounds now, beside the title and not a part of it.
            .child(sound_tag("playing-tag", bar.sound.tag(), |tag| {
                text(tag, 13.0, 20.0, 400.0, t.ink_dim).flex_none().ml(css(13.0 * 0.3))
            }))
            // A file opened from outside the library.
            .when(!bar.is_known, |d| {
                d.child(
                    div()
                        .flex_none()
                        .ml(tw(1.5))
                        .child(icon("error", 16.0, false, t.warning))
                        .child(Tip::new("playing-unknown", words.t("player.likeDislikeDisabled"))),
                )
            });
        let is_next = next.is_some();
        let second = next.unwrap_or_else(|| {
            let names = self.artists(&song.artists, bar.is_known, t, window, cx);
            match faces(&self.parts, true, window, cx) {
                Some(faces) => div().flex().items_center().min_w_0().child(faces).child(names),
                None => names,
            }
        });
        let second_name = SharedString::from(format!("{}-{}", if is_next { "next" } else { "artists" }, song.id));
        let lines = div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(tw(0.5))
            .child(passing("playing-title", Some((name, title)), hand.line(0)))
            .child(passing("playing-second", Some((second_name, second)), hand.second()));
        let heart = Button::new("like")
            .tooltip(words.t(if bar.is_known { "player.likeDislike" } else { "player.likeDislikeDisabled" }))
            .icon("favorite")
            .active(bar.is_liked)
            .disabled(!bar.is_known)
            .on_click(self.press(Press::Like));
        side.child(lines).child(following("like-follows", Timing::new(ms(460), Curve::Glide), heart))
    }

    /// Every artist is a link of its own (`SongArtist.tsx`). In a narrow bar the last ones are cut
    /// first, as the end of one line of text would be.
    fn artists(
        &self,
        names: &[String],
        are_links: bool,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let line = |words: SharedString, at: usize| piece(cut(text(words, 12.0, 16.0, 400.0, t.ink_dim)), at);
        let row = div().relative().flex().min_w_0();
        if names.is_empty() {
            return row.child(line(cx.global::<Words>().t("common.unknownArtist"), 0));
        }
        let whole = names.join(", ");
        let links = names.iter().enumerate().flat_map(|(at, name)| {
            let comma = (at > 0).then(|| line(", ".into(), at * 2 - 1).into_any_element());
            let comma = comma.into_iter();
            if !are_links {
                return comma.chain([line(name.into(), at * 2).into_any_element()]).collect::<Vec<_>>();
            }
            let words = line(name.into(), 0);
            let id = ElementId::NamedInteger("playing-artist".into(), at as u64);
            let artist = link(id, words, self.open_page(Page::Artist { id: name.clone() }), window, cx);
            comma.chain([piece(artist, at * 2).into_any_element()]).collect()
        });
        row.children(links)
            // The tooltip measures the whole line in this font.
            .text_size(css(12.0))
            .child(Tip::of_cut_text("playing-artists", whole))
    }

    /// `SongControlsAndSeekbarContainer`.
    fn controls(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let toggle = |id: &'static str, icon: &'static str, is_on: bool, key: &str| {
            Button::new(id).icon(icon).active(is_on).tooltip(words.t(key))
        };
        let skip = |id: &'static str, icon: &'static str, key: &str| {
            Button::new(id)
                .tooltip(words.t(key))
                .icon(icon)
                .variant(Variant::Plain)
                .active(true)
                .size(ButtonSize::Large)
                .square(36.0)
        };
        let half = || div().flex_none().flex().items_center().gap(tw(1.5));
        let is_lyrics = *self.parts.navigation.read(cx).page() == Page::Lyrics;
        let repeat_icon = if bar.repeat == Repeat::One { "repeat_one" } else { "repeat" };

        let smart = words.t("player.tierShuffle");
        let smart = match self.is_listening {
            None => smart,
            Some(true) => format!("{smart} · {}", words.t("smartShuffle.sessionListening")).into(),
            Some(false) => format!("{smart} · {}", words.t("smartShuffle.sessionBrowsing")).into(),
        };
        let before = half()
            .child(
                toggle("smart-shuffle", "auto_fix", bar.is_smart, "player.tierShuffle")
                    .tooltip(smart)
                    .on_click(self.press(Press::SmartShuffle))
                    .on_menu(open_menu(cx, Self::modes)),
            )
            .child(
                toggle("shuffle", "shuffle", bar.is_shuffling, "player.shuffle").on_click(self.press(Press::Shuffle)),
            )
            .child(skip("previous", "skip_previous", "player.prevSong").on_click(self.press(Press::Back)));
        let after = half()
            .child(skip("next", "skip_next", "player.nextSong").on_click(self.press(Press::Next)))
            .child(
                toggle("repeat", repeat_icon, bar.repeat != Repeat::Off, "player.repeat")
                    .on_click(self.press(Press::Repeat)),
            )
            .child(toggle("lyrics", "lyrics", is_lyrics, "player.lyrics").on_click(self.toggle_page(Page::Lyrics)));

        let play = PlayButton { side: 36.0, icon: 24.0, fill: t.ink, ink: t.canvas };
        // Three equal gaps in the 76 px bar: 12 above play, 12 between play and the seek track, 12
        // below it. The seek row is 24 px with its 4 px track in the middle, so it sits 2 px under
        // play.
        div()
            .flex_none()
            .w(width_of_middle(window))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .gap(tw(0.5))
            .pt(tw(3.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(tw(3.0))
                    .child(before)
                    .child(play.draw(&self.parts.deck, window, cx))
                    .child(after),
            )
            .child(div().w_full().child(self.seek_row.clone()))
    }

    /// Slowed & reverb: lit, with the speed beside it, while an effect is on.
    fn sound(&self, bar: &Bar, cx: &App) -> Div {
        let heard = *bar.sound.heard();
        let (is_on, panel) = (!heard.is_original(), self.parts.sound_panel.clone());
        let t = cx.global::<Tokens>();
        let place = panel.read(cx).button();
        let speed = speed_label(heard.semitones, Unit::Semitones);
        div()
            .relative()
            .flex()
            .items_center()
            .child(canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| ()).absolute().size_full())
            .child(
                Button::new("sound")
                    .icon("speed")
                    .active(is_on)
                    .lit(panel.read(cx).is_open())
                    .tooltip(cx.global::<Words>().t("sound.title"))
                    .on_click({
                        let panel = panel.clone();
                        move |_, _, cx| panel.update(cx, |panel, cx| panel.toggle(cx))
                    }),
            )
            .when(heard.semitones.abs() > 1e-9, |d| {
                d.child(
                    tabular(text(speed.trim_end_matches(" st").to_owned(), 10.0, 15.0, 600.0, t.echo))
                        .ml(tw(-1.0))
                        .mr(tw(1.0)),
                )
            })
            .child(panel)
    }

    /// `OtherSongControlsContainer`.
    fn other(&self, bar: &Bar, size: Size, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let is_queue = *self.parts.navigation.read(cx).page() == Page::Queue;
        let slider = volume_slider("volume-bar", &self.parts.deck, cx).coverage(&[0.918, 1.0, 1.0, 1.0, 0.104]);
        let words = cx.global::<Words>().clone();
        let button = |id: &'static str, icon: &'static str, key: &str| Button::new(id).icon(icon).tooltip(words.t(key));
        let queue = button("queue", "queue_music", "player.currentQueue")
            .active(is_queue)
            .on_click(self.toggle_page(Page::Queue));
        // A cover sent to the queue lands here.
        let queue = queue_button(queue, window, cx);
        div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .justify_end()
            .gap(tw(1.0))
            .pr(tw(4.0))
            .when(!size.is_narrow(), |d| {
                let shape = |button: Button, shape: Shape| {
                    let change = self.change_shape(shape);
                    button.on_click(move |_, window, cx| change(window, cx))
                };
                let mini = button("mini-player", "pip", "player.openInMiniPlayer");
                let full = button("full-screen", "open_in_full", "player.openInFullScreen");
                d.child(queue).child(shape(mini, Shape::Mini)).child(shape(full, Shape::Full))
            })
            .child(self.sound(bar, cx))
            .child(
                button("mute", volume_icon(bar), "player.muteUnmute")
                    .active(bar.is_muted)
                    .on_click(self.press(Press::Mute)),
            )
            .child(div().w(css(120.0)).min_w(css(80.0)).child(slider))
            .child(
                button("player-more", "more_horiz", "player.otherSettings")
                    .on_open({
                        let open = open_menu(cx, Self::more);
                        move |button, window, cx| open(button.origin, window, cx)
                    })
                    .on_menu(open_menu(cx, Self::more)),
            )
    }
}

/// Opens one of the bar's menus where it is told to.
fn open_menu(
    cx: &Context<PlayerBar>,
    menu: impl Fn(&PlayerBar, &App) -> Menu + 'static,
) -> impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static {
    let bar = cx.entity();
    move |at, window, cx| {
        let menu = menu(bar.read(cx), cx);
        Menus::show(menu, at, window, cx);
    }
}

/// The middle column: `minmax(20rem, min(36rem, 44%))`. No wider than the seek row, so the song's
/// title and the volume reach right up to the time.
fn width_of_middle(window: &Window) -> Pixels {
    css(576.0).min(window.viewport_size().width * 0.44).max(css(320.0))
}

/// Where the bar stands in the window: its own outermost box, and where GPUI keeps it while
/// nothing it shows changes (`Shell`).
pub fn outer_box() -> StyleRefinement {
    StyleRefinement::default().flex_none().h(css(76.0)).w_full()
}

impl Render for PlayerBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let size = Size::of(window);
        let bar = self.parts.deck.read(cx).bar().clone();
        placed(div(), &outer_box())
            .relative()
            .bg(t.chrome)
            .children(bar_light(window, cx).map(|light| div().absolute().size_full().bg(light)))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .gap(if size.is_small() { tw(2.0) } else { tw(4.0) })
                    .child(self.song(&t, &bar, size, window, cx))
                    .child(self.controls(&t, &bar, window, cx))
                    .child(self.other(&bar, size, window, cx)),
            )
    }
}
