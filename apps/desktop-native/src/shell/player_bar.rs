//! `SongsControlsContainer/`: the song on the left, the controls over the seek bar in the middle,
//! the window's modes, the sound and the volume on the right.

use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::smart_shuffle::{Mode, Steer};
use nemora_app::sound::{Unit, speed_label};
use nemora_app::view_state::Repeat;

use super::Size;
use super::light::bar_light;
use super::sound_panel::SoundPanel;
use crate::covers::{CoverCache, Stock};
use crate::css::{css, tw};
use crate::data::clock;
use crate::deck::Deck;
use crate::layers::{Menu, MenuItem, Menus, NoticeBoard, Prompts, Tip};
use crate::navigation::{Navigation, Page};
use crate::player::{Bar, Press};
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Button, Size as ButtonSize, Slider, Variant, icon, tabular, text};
use crate::prompts;
use crate::theme::Tokens;
use crate::words::Words;

/// What a turn of the wheel moves the song by (`seekbarScrollInterval`), in seconds.
const WHEEL_SECONDS: f64 = 5.0;
/// What a turn of the wheel moves the volume by, of 100.
const WHEEL_VOLUME: f64 = 5.0;

pub struct PlayerBar {
    deck: Entity<Deck>,
    navigation: Entity<Navigation>,
    covers: Rc<CoverCache>,
    /// The place in the song under the pressed mouse, 0 to 1: the song jumps when it is let go.
    seeking: Option<f32>,
    sound_panel: Entity<SoundPanel>,
}

impl PlayerBar {
    pub fn new(
        deck: Entity<Deck>,
        navigation: Entity<Navigation>,
        notices: Entity<NoticeBoard>,
        covers: Rc<CoverCache>,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.observe(&deck, |_, _, cx| cx.notify()).detach();
        cx.observe(&navigation, |_, _, cx| cx.notify()).detach();
        let sound_panel = cx.new(|cx| SoundPanel::new(deck.clone(), notices, cx));
        cx.observe(&sound_panel, |_, _, cx| cx.notify()).detach();
        Self { deck, navigation, covers, seeking: None, sound_panel }
    }

    fn press(&self, press: Press) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let deck = self.deck.clone();
        move |_, _, cx| deck.read(cx).press(press.clone())
    }

    fn toggle_page(&self, page: Page) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let navigation = self.navigation.clone();
        move |_, _, cx| navigation.update(cx, |navigation, cx| navigation.toggle(page.clone(), cx))
    }

    fn open_page(&self, page: Page) -> impl Fn(&mut Window, &mut App) + 'static {
        let navigation = self.navigation.clone();
        move |_, cx| navigation.update(cx, |navigation, cx| navigation.open(page.clone(), cx))
    }

    /// What this session leans Smart Shuffle to, and the tierlist it looks through.
    fn modes(&self, cx: &App) -> Menu {
        let (words, deck) = (cx.global::<Words>(), self.deck.read(cx));
        let steer = |label: SharedString, is_taken: bool, act: Steer| {
            let deck = self.deck.clone();
            MenuItem::new(label, move |_, cx| deck.read(cx).press(Press::Steer(act.clone()))).checked(is_taken)
        };
        let bar = deck.bar();
        let modes = [
            (None, "modeClassic"),
            (Some(Mode::Comfort), "modeComfort"),
            (Some(Mode::Discovery), "modeDiscovery"),
            (Some(Mode::Rediscover), "modeRediscover"),
            (Some(Mode::Flow), "modeFlow"),
        ]
        .map(|(mode, key)| steer(words.t(&format!("smartShuffle.{key}")), bar.mode == mode, Steer::Mode(mode)));
        let menu = Menu::new().items(modes);
        let tierlists = deck.live().map(|live| live.tierlists()).unwrap_or_default();
        if tierlists.is_empty() {
            return menu;
        }
        let lens = |tierlist: Option<String>, name: Option<String>| Steer::Lens { tierlist, songs: Vec::new(), name };
        let lenses = tierlists
            .into_iter()
            .map(|(id, name)| steer(name.clone().into(), bar.lens.as_ref() == Some(&id), lens(Some(id), Some(name))));
        let none = steer(words.t("smartShuffle.lensNone"), bar.lens.is_none(), lens(None, None));
        let lenses = MenuItem::submenu(words.t("smartShuffle.lens"), Menu::new().item(none).items(lenses));
        menu.line().item(lenses.icon("filter_center_focus"))
    }

    /// What the bar has no button for.
    fn more(&self, cx: &App) -> Menu {
        let words = cx.global::<Words>();
        let panel = self.sound_panel.clone();
        let sound = MenuItem::new(words.t("sound.title"), move |_, cx| {
            panel.update(cx, |panel, cx| panel.set_open(true, cx));
        });
        let equalizer = Page::Settings { section: Some("equalizer".to_owned()) };
        let shortcuts = MenuItem::new(words.t("settingsPage.appShortcuts"), |window, cx| {
            Prompts::show(prompts::shortcuts::prompt(), window, cx);
        });
        Menu::new()
            .item(shortcuts.icon("trail_length_short"))
            .line()
            .item(MenuItem::new(words.t("settingsPage.equalizer"), self.open_page(equalizer)).icon("graphic_eq"))
            .item(sound.icon("speed"))
            .line()
            .item(MenuItem::new(words.t("player.showCurrentQueue"), self.open_page(Page::Queue)).icon("table_rows"))
    }

    /// `CurrentlyPlayingSongInfoContainer`.
    fn song(&self, t: &Tokens, words: &Words, bar: &Bar, size: Size, window: &Window) -> Div {
        let side = div().flex_1().min_w_0().h_full().flex().items_center().gap(tw(3.0)).pl(tw(4.0));
        let Some(song) = &bar.song else { return side };
        let artists = song.artists.join(", ");
        let cover = self.covers.cover(song.cover.as_deref(), Stock::Song, css(48.0), window);
        let cover = div()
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
            .when_some(cover, |d, cover| d.child(img(cover).size_full().rounded(css(6.0))));
        // As wide as its text, so the heart sits right after the title.
        let cut = |id: &'static str, line: Div, words: &str| {
            line.overflow_hidden().text_ellipsis().child(Tip::of_cut_text(id, words.to_owned()))
        };
        let lines = div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(tw(0.5))
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        cut("playing-title", text(song.title.clone(), 14.0, 20.0, 600.0, t.ink), &song.title).min_w_0(),
                    )
                    // How it sounds now, beside the title and not a part of it.
                    .children(bar.sound.tag.as_ref().map(|tag| {
                        text(format!("- {tag}"), 13.0, 20.0, 400.0, t.ink_dim).flex_none().ml(css(13.0 * 0.3))
                    })),
            )
            .child(cut("playing-artists", text(artists.clone(), 12.0, 16.0, 400.0, t.ink_dim), &artists));
        side.when(!size.is_narrow(), |d| d.child(cover)).child(lines).child(
            Button::new("like")
                .tooltip(words.t(if bar.is_known { "player.likeDislike" } else { "player.likeDislikeDisabled" }))
                .icon("favorite")
                .active(bar.is_liked)
                .disabled(!bar.is_known)
                .on_click(self.press(Press::Like)),
        )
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
        let is_lyrics = *self.navigation.read(cx).page() == Page::Lyrics;
        let repeat_icon = if bar.repeat == Repeat::One { "repeat_one" } else { "repeat" };

        let before = half()
            .child(
                toggle("smart-shuffle", "auto_fix", bar.is_smart, "player.tierShuffle")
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
                    .child(self.play_button(t, bar, window, cx))
                    .child(after),
            )
            .child(self.seek_row(t, bar, cx))
    }

    fn play_button(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let focus = focus(&"play-pause".into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
        div()
            .id("play-pause")
            .debug_selector(|| "play-pause".into())
            .relative()
            .flex_none()
            .size(tw(9.0))
            .rounded_full()
            .bg(t.ink)
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .track_focus(&focus.handle)
            .child(icon(if bar.is_playing { "pause" } else { "play_arrow" }, 24.0, true, t.canvas))
            .children(ring)
            .child(Tip::new("play-pause", cx.global::<Words>().t("player.playPause")).focused(focus.visible))
            .on_click(cx.listener(|this, _, window, cx| {
                window.blur(cx);
                let deck = this.deck.read(cx);
                if !deck.bar().is_stalled {
                    deck.press(Press::PlayPause);
                }
            }))
    }

    /// `SeekBarContainer`: the time, the bar and the length.
    fn seek_row(&self, t: &Tokens, bar: &Bar, cx: &mut Context<Self>) -> Div {
        let (position, duration) = bar.song.as_ref().map_or((0, 0), |song| (song.position_ms, song.duration_ms));
        let position = self.seeking.map_or(position, |place| (f64::from(place) * duration as f64) as i64);
        let progress = if duration > 0 { position as f32 / duration as f32 } else { 0.0 };
        let time = |ms: i64| tabular(text(clock(ms), 11.5, 14.0, 400.0, t.ink_dim)).flex_none().w(tw(10.0)).flex();
        let slider = Slider::new("seek-bar", progress)
            .step(if duration > 0 { 1000.0 / duration as f32 } else { 0.0 })
            .coverage(&[0.91, 1.0, 1.0, 0.236])
            .echo_on_hover()
            .on_input(listen(cx, |this, place, cx| {
                this.seeking = Some(place);
                cx.notify();
            }))
            .on_commit(listen(cx, |this, place, cx| {
                this.seeking = None;
                this.seek_to(place, cx);
            }))
            .on_wheel(listen(cx, |this, turn, cx| {
                this.deck.update(cx, |deck, cx| deck.seek_by(f64::from(turn) * WHEEL_SECONDS, cx));
            }));
        div()
            .w_full()
            .flex()
            .items_center()
            .gap(tw(2.5))
            .child(time(position).justify_end())
            .child(div().flex_1().min_w_0().child(slider))
            .child(time(duration))
    }

    fn seek_to(&mut self, place: f32, cx: &mut Context<Self>) {
        self.deck.update(cx, |deck, cx| {
            let Some(song) = &deck.bar().song else { return };
            // The view's range input moves by whole seconds.
            let length = song.duration_ms as f64 / 1000.0;
            deck.seek((f64::from(place) * length).round().min(length), cx);
        });
        cx.notify();
    }

    /// Slowed & reverb: lit, with the speed beside it, while an effect is on.
    fn sound(&self, bar: &Bar, cx: &App) -> Div {
        let heard = bar.sound.heard;
        let (is_on, panel) = (!heard.is_original(), self.sound_panel.clone());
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
    fn other(&self, bar: &Bar, size: Size, cx: &mut Context<Self>) -> Div {
        let is_queue = *self.navigation.read(cx).page() == Page::Queue;
        let volume_icon = if bar.is_muted {
            "volume_off"
        } else if bar.volume > 50.0 {
            "volume_up"
        } else {
            "volume_down"
        };
        let volume = if bar.volume.is_finite() { (bar.volume / 100.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
        // The volume is heard while the slider is dragged.
        let set_volume = |this: &mut Self, place: f32, cx: &mut Context<Self>| {
            this.deck.read(cx).press(Press::Volume(f64::from(place * 100.0).round()));
        };
        let slider = Slider::new("volume-bar", volume)
            .coverage(&[0.918, 1.0, 1.0, 1.0, 0.104])
            .on_input(listen(cx, set_volume))
            .on_commit(listen(cx, set_volume))
            .on_wheel(listen(cx, |this, turn, cx| {
                this.deck.update(cx, |deck, cx| deck.turn_volume(f64::from(turn) * WHEEL_VOLUME, cx));
            }));
        let words = cx.global::<Words>();
        let button = |id: &'static str, icon: &'static str, key: &str| Button::new(id).icon(icon).tooltip(words.t(key));
        let queue = button("queue", "queue_music", "player.currentQueue")
            .active(is_queue)
            .on_click(self.toggle_page(Page::Queue));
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
                d.child(queue).child(button("mini-player", "pip", "player.openInMiniPlayer")).child(button(
                    "full-screen",
                    "open_in_full",
                    "player.openInFullScreen",
                ))
            })
            .child(self.sound(bar, cx))
            .child(
                button("mute", volume_icon, "player.muteUnmute").active(bar.is_muted).on_click(self.press(Press::Mute)),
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

/// A slider's callback on the bar.
fn listen(
    cx: &Context<PlayerBar>,
    act: impl Fn(&mut PlayerBar, f32, &mut Context<PlayerBar>) + 'static,
) -> impl Fn(f32, &mut Window, &mut App) + 'static {
    let bar = cx.weak_entity();
    move |place, _, cx| {
        let _ = bar.update(cx, |bar, cx| act(bar, place, cx));
    }
}

/// The middle column: `minmax(20rem, min(36rem, 44%))`. No wider than the seek row, so the song's
/// title and the volume reach right up to the time.
fn width_of_middle(window: &Window) -> Pixels {
    css(576.0).min(window.viewport_size().width * 0.44).max(css(320.0))
}

impl Render for PlayerBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let size = Size::of(window);
        let bar = self.deck.read(cx).bar().clone();
        div()
            .flex_none()
            .relative()
            .h(css(76.0))
            .w_full()
            .bg(t.chrome)
            .children(bar_light(&t).map(|light| div().absolute().size_full().bg(light)))
            .child(
                div()
                    .relative()
                    .size_full()
                    .flex()
                    .gap(if size.is_small() { tw(2.0) } else { tw(4.0) })
                    .child(self.song(&t, cx.global::<Words>(), &bar, size, window))
                    .child(self.controls(&t, &bar, window, cx))
                    .child(self.other(&bar, size, cx)),
            )
    }
}
