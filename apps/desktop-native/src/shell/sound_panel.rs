//! `SongsControlsContainer/SoundPanel.tsx`: slowed & reverb, a small panel over the player bar's
//! right side. The speed with its presets, the reverb and its size, Keep pitch, the length at this
//! speed, a peak lamp and saving the sound as a file. Changes are heard at once.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::player::ReverbSize;
use nemora_app::sound::{Change, Owner, Preset, RANGE, REVERB_CHIP, Unit, factor_of, speed_label};
use nemora_app::version_menu::FileFormat;
use nemora_i18n::Options;

use crate::css::{css, tw};
use crate::deck::Deck;
use crate::layers::{NoticeBoard, Tip, shadow_float};
use crate::motion::{self, CLEAR, Curve, NOTHING, Passage, Timing, ms, passing, scaled, shifted};
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Slider, icon, tabular, tagged, text, tracked};
use crate::sound_file::{self, SoundFile};
use crate::theme::Tokens;
use crate::words::Words;

/// How often the engine is asked whether it clipped, and how long the lamp stays lit after.
const LAMP_STEP: Duration = Duration::from_millis(400);
const LAMP_LIT: Duration = Duration::from_secs(2);

pub struct SoundPanel {
    deck: Entity<Deck>,
    notices: Entity<NoticeBoard>,
    is_open: bool,
    /// Where the button that opens it is: a press there is the button's own.
    button: Rc<Cell<Bounds<Pixels>>>,
    lit_until: Option<Instant>,
    lamp: Option<Task<()>>,
}

impl SoundPanel {
    pub fn new(deck: Entity<Deck>, notices: Entity<NoticeBoard>, cx: &mut Context<Self>) -> Self {
        cx.observe(&deck, |panel, _, cx| {
            if panel.is_open {
                cx.notify();
            }
        })
        .detach();
        cx.observe_keystrokes(|panel, event, _, cx| {
            if panel.is_open && event.keystroke.key == "escape" {
                panel.set_open(false, cx);
            }
        })
        .detach();
        Self { deck, notices, is_open: false, button: Rc::default(), lit_until: None, lamp: None }
    }

    pub fn is_open(&self) -> bool {
        self.is_open
    }

    /// Where the button that opens the panel is kept, for the bar to fill in.
    pub fn button(&self) -> Rc<Cell<Bounds<Pixels>>> {
        self.button.clone()
    }

    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        self.set_open(!self.is_open, cx);
    }

    pub fn set_open(&mut self, is_open: bool, cx: &mut Context<Self>) {
        if self.is_open == is_open {
            return;
        }
        self.is_open = is_open;
        self.lit_until = None;
        self.lamp = is_open.then(|| {
            cx.spawn(async move |panel, cx| {
                loop {
                    cx.background_executor().timer(LAMP_STEP).await;
                    let Ok(asked) = panel.read_with(cx, |panel, cx| panel.deck.read(cx).live().map(|l| l.clipped()))
                    else {
                        return;
                    };
                    let Some(answer) = asked else { return };
                    let has_clipped = answer.recv().await.unwrap_or(false);
                    let told = panel.update(cx, |panel, cx| panel.light(has_clipped, cx));
                    if told.is_err() {
                        return;
                    }
                }
            })
        });
        cx.notify();
    }

    fn light(&mut self, has_clipped: bool, cx: &mut Context<Self>) {
        let was_lit = self.lit_until.is_some();
        let now = Instant::now();
        if has_clipped {
            self.lit_until = Some(now + LAMP_LIT);
        } else if self.lit_until.is_some_and(|until| until <= now) {
            self.lit_until = None;
        }
        if was_lit != self.lit_until.is_some() {
            cx.notify();
        }
    }

    fn set(&self, change: Change) -> impl Fn(&mut App) + 'static {
        let deck = self.deck.clone();
        move |cx| deck.update(cx, |deck, cx| deck.set_sound(change, cx))
    }

    fn save_file(&self, format: FileFormat, window: &mut Window, cx: &mut Context<Self>) {
        let bar = self.deck.read(cx).bar();
        let (Some(song), Some(name)) = (&bar.song, bar.sound_name()) else { return };
        let file = SoundFile {
            song: song.id.clone(),
            title: song.title.clone(),
            name,
            sound: Some(*bar.sound.heard()),
            format,
        };
        sound_file::save(file, &self.deck, &self.notices, window, cx);
    }

    /// The name of the sound as it is now, the peak lamp and Reset.
    fn header(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let sound = &self.deck.read(cx).bar().sound;
        let is_changed = !sound.heard().is_original() || sound.heard().keep_pitch;
        let is_lit = self.lit_until.is_some();
        let (name, comes) = match sound.tag() {
            Some(tag) => ((tag.clone(), text(tag, 12.0, 16.0, 500.0, t.echo)), tagged()),
            None => {
                let words = text(words.t("sound.originalSound"), 12.0, 16.0, 400.0, t.ink_dim);
                ((String::new(), words), NOTHING)
            }
        };
        let (key, name) = (SharedString::from(name.0), name.1.mt(tw(1.0)).overflow_hidden().text_ellipsis());
        let name = passing("sound-name", Some((key, name)), comes);
        let reset = Change { semitones: Some(0.0), reverb: Some(0.0), keep_pitch: Some(false), size: None };
        let reset = tap("sound-reset", 6.0, !is_changed, Some(self.set(reset)), window, cx)
            .size(tw(8.0))
            .justify_center()
            .when(is_changed, |d| {
                let (fill, ink) = (Hsla::from(t.line).opacity(0.5), t.ink);
                d.hover(move |s| s.bg(fill).text_color(ink))
            })
            .text_color(t.ink_dim)
            .child(crate::primitives::glyph("restart_alt", 18.0, false))
            .child(Tip::new("sound-reset", words.t("sound.reset")));
        div()
            .flex()
            .items_start()
            .justify_between()
            .gap(tw(3.0))
            .px(tw(4.0))
            .pt(tw(4.0))
            .pb(tw(3.0))
            .child(div().min_w_0().child(text(words.t("sound.title"), 13.5, 18.0, 600.0, t.ink)).child(name))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(tw(1.5))
                    .child(
                        div()
                            .relative()
                            .size(tw(2.0))
                            .rounded_full()
                            .bg(if is_lit { t.warning } else { t.line })
                            .child(
                                Tip::new("sound-peak", words.t(if is_lit { "sound.peakOn" } else { "sound.peak" }))
                                    .slow(),
                            ),
                    )
                    .child(reset),
            )
    }

    /// A version that plays is heard with its own sound, which the panel changes and keeps.
    fn editing(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let playing = self.deck.read(cx).bar().sound.playing().cloned()?;
        let words = cx.global::<Words>().clone();
        let key = if playing.owner == Owner::Song { "versions.editingSwitched" } else { "versions.editing" };
        let deck = self.deck.clone();
        let keep = move |cx: &mut App| {
            if let Some(live) = deck.read(cx).live() {
                live.keep_sound();
            }
        };
        let save = tap("sound-keep", 6.0, !playing.is_changed, Some(keep), window, cx)
            .bg(t.accent)
            .px(tw(2.5))
            .py(tw(1.0))
            .child(text(words.t("versions.saveSound"), 12.0, 16.0, 500.0, t.on_accent));
        Some(
            div()
                .mx(tw(4.0))
                .mb(tw(3.0))
                .flex()
                .items_center()
                .justify_between()
                .gap(tw(2.0))
                .rounded(css(8.0))
                .bg(t.accent_soft)
                .px(tw(3.0))
                .py(tw(2.0))
                .child(
                    text(words.with(key, &Options::new().text("name", &playing.name)), 12.0, 16.0, 400.0, t.ink)
                        .min_w_0()
                        .overflow_hidden()
                        .text_ellipsis(),
                )
                .child(save),
        )
    }

    fn speed(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let (heard, unit) = {
            let sound = &self.deck.read(cx).bar().sound;
            (*sound.heard(), sound.unit)
        };
        let units = [
            ("sound-unit-st", Unit::Semitones, words.t("sound.unitSt")),
            ("sound-unit-x", Unit::Factor, "x".into()),
            ("sound-unit-percent", Unit::Percent, "%".into()),
        ]
        .map(|(id, of, name)| {
            let is_on = unit == of;
            let deck = self.deck.clone();
            let choose = move |cx: &mut App| deck.update(cx, |deck, cx| deck.set_sound_unit(of, cx));
            let ink = t.ink;
            tap(id, 4.0, false, Some(choose), window, cx)
                .h(tw(6.0))
                .min_w(tw(7.0))
                .justify_center()
                .px(tw(1.5))
                .text_color(if is_on { t.ink } else { t.ink_dim })
                .when(is_on, |d| d.bg(t.surface_3).shadow(vec![shadow_small(t)]))
                .when(!is_on, |d| d.hover(move |s| s.text_color(ink)))
                .child(crate::primitives::label(name, 11.0, 16.5, 500.0))
        });
        let deck = self.deck.clone();
        // In steps of a tenth of a semitone.
        let move_to = move |place: f32, _: &mut Window, cx: &mut App| {
            let semitones = ((f64::from(place) * 2.0 - 1.0) * RANGE * 10.0).round() / 10.0;
            let change = Change { semitones: Some(semitones), ..Change::default() };
            deck.update(cx, |deck, cx| deck.set_sound(change, cx));
        };
        let reset = self.set(Change { semitones: Some(0.0), ..Change::default() });
        let slider = Slider::new("sound-speed", ((heard.semitones + RANGE) / (2.0 * RANGE)) as f32)
            .step((0.1 / (2.0 * RANGE)) as f32)
            .ink(t.echo)
            .from_middle()
            .always_with_thumb()
            .on_input(move_to.clone())
            .on_commit(move_to)
            .on_reset(move |_, cx| reset(cx));
        let preset = heard.preset();
        let presets = Preset::ALL.map(|of| {
            let choose = self.set(Change { semitones: Some(of.semitones()), ..Change::default() });
            segment(of.label(), words.t(of.label()), preset == Some(of), choose, t, window, cx)
        });
        let mut presets = presets.into_iter();
        let mut three = || div().flex().gap(tw(1.0)).children(presets.by_ref().take(3));
        section(t)
            .child(
                row().child(caption(words.t("sound.speed"), t)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(tw(2.0))
                        .child(tabular(text(speed_label(heard.semitones, unit), 13.5, 18.0, 600.0, t.ink)))
                        .child(div().flex().rounded(css(6.0)).bg(t.surface_2).p(css(2.0)).children(units)),
                ),
            )
            .child(div().mt(tw(2.0)).h(css(31.15)).child(slider))
            .child(
                div()
                    .mt(tw(2.0))
                    .flex()
                    .flex_col()
                    .gap(tw(1.0))
                    .rounded(css(8.0))
                    .bg(t.surface_2)
                    .p(tw(1.0))
                    .child(three())
                    .child(three()),
            )
    }

    fn reverb(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let heard = *self.deck.read(cx).bar().sound.heard();
        let has_chip = (heard.reverb - REVERB_CHIP).abs() < 1e-6 && heard.size == ReverbSize::Hall;
        let toggled = if has_chip {
            Change { reverb: Some(0.0), ..Change::default() }
        } else {
            Change { reverb: Some(REVERB_CHIP), size: Some(ReverbSize::Hall), ..Change::default() }
        };
        let ink = t.ink;
        let chip = tap("sound-plus-reverb", 6.0, false, Some(self.set(toggled)), window, cx)
            .h(tw(6.0))
            .px(tw(2.0))
            .bg(if has_chip { t.accent } else { t.surface_2 })
            .text_color(if has_chip { t.on_accent } else { t.ink_dim })
            .when(!has_chip, |d| d.hover(move |s| s.text_color(ink)))
            .child(crate::primitives::label(words.t("sound.plusReverb"), 11.0, 16.5, 500.0));
        let deck = self.deck.clone();
        let move_to = move |place: f32, _: &mut Window, cx: &mut App| {
            let change = Change { reverb: Some((f64::from(place) * 100.0).round() / 100.0), ..Change::default() };
            deck.update(cx, |deck, cx| deck.set_sound(change, cx));
        };
        let reset = self.set(Change { reverb: Some(0.0), ..Change::default() });
        let slider = Slider::new("sound-reverb", heard.reverb as f32)
            .ink(t.echo)
            .always_with_thumb()
            .on_input(move_to.clone())
            .on_commit(move_to)
            .on_reset(move |_, cx| reset(cx));
        let sizes = [
            (ReverbSize::Room, "sound.size.room"),
            (ReverbSize::Hall, "sound.size.hall"),
            (ReverbSize::Vast, "sound.size.vast"),
        ]
        .map(|(size, key)| {
            let choose = self.set(Change { size: Some(size), ..Change::default() });
            segment(key, words.t(key), heard.size == size, choose, t, window, cx)
        });
        let percent = format!("{} %", (heard.reverb * 100.0).round());
        section(t)
            .child(
                row().child(caption(words.t("sound.reverb"), t)).child(
                    div()
                        .flex()
                        .items_center()
                        .gap(tw(2.0))
                        .child(tabular(text(percent, 13.5, 18.0, 600.0, t.ink)))
                        .child(chip),
                ),
            )
            .child(div().mt(tw(2.0)).h(css(31.15)).child(slider))
            .child(div().mt(tw(2.0)).flex().gap(tw(1.0)).rounded(css(8.0)).bg(t.surface_2).p(tw(1.0)).children(sizes))
    }

    /// Keep pitch, and how long the song is at this speed.
    fn pitch(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let (heard, length) = {
            let bar = self.deck.read(cx).bar();
            (*bar.sound.heard(), bar.song.as_ref().map_or(0.0, |song| song.duration_ms as f64 / 1000.0))
        };
        let is_on = heard.keep_pitch;
        let switch = self.set(Change { keep_pitch: Some(!is_on), ..Change::default() });
        let knob = [(3.0, 0.0), (2.0, -1.0)].map(|(blur, spread): (f32, f32)| {
            BoxShadow::new(px(0.0), css(1.0), Hsla::from(t.shade).opacity(0.1))
                .blur_radius(css(blur) / 2.0)
                .spread_radius(css(spread))
        });
        let track = div()
            .flex_none()
            .relative()
            .w(tw(9.0))
            .h(tw(5.0))
            .rounded_full()
            .bg(if is_on { t.accent } else { t.line })
            .child(
                div()
                    .absolute()
                    .top(tw(0.5))
                    .left(tw(if is_on { 4.5 } else { 0.5 }))
                    .size(tw(4.0))
                    .rounded_full()
                    .bg(t.on_media)
                    .shadow(knob.into()),
            );
        let factor = factor_of(heard.semitones);
        let at_speed = (length > 0.0 && (factor - 1.0).abs() > 1e-6).then(|| {
            let options = Options::new().text("length", minutes(length / factor)).text("original", minutes(length));
            div()
                .mt(tw(2.0))
                .flex()
                .items_center()
                .gap(tw(1.5))
                .child(icon("schedule", 14.0, false, t.ink_dim))
                .child(text(words.with("sound.length", &options), 12.0, 16.0, 400.0, t.ink_dim))
        });
        section(t)
            .child(
                tap("sound-keep-pitch", 6.0, false, Some(switch), window, cx)
                    .w_full()
                    .justify_between()
                    .gap(tw(3.0))
                    .child(
                        div().min_w_0().child(text(words.t("sound.keepPitch"), 13.5, 18.0, 500.0, t.ink)).child(text(
                            words.t("sound.keepPitchShort"),
                            12.0,
                            16.0,
                            400.0,
                            t.ink_dim,
                        )),
                    )
                    .child(track),
            )
            .children(at_speed)
    }

    fn file(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let bar = self.deck.read(cx).bar();
        let is_off = bar.song.is_none() || bar.sound_name().is_none();
        let buttons = FileFormat::ALL.map(|format| {
            let id = if format == FileFormat::Float { "sound-save-float" } else { "sound-save-wav24" };
            let fill = Hsla::from(t.line).opacity(0.5);
            let panel = cx.entity();
            tap(id, 6.0, is_off, None::<fn(&mut App)>, window, cx)
                .h(tw(7.0))
                .gap(tw(1.0))
                .px(tw(2.0))
                .when(!is_off, |d| {
                    d.hover(move |s| s.bg(fill)).on_click(move |_, window, cx| {
                        panel.update(cx, |panel, cx| panel.save_file(format, window, cx));
                    })
                })
                .child(icon("download", 15.0, false, t.ink))
                .child(text(words.t(&format!("versions.format.{}", format.name())), 12.0, 16.0, 500.0, t.ink))
        });
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(tw(2.0))
            .rounded_b(css(11.0))
            .border_t(css(1.0))
            .border_color(t.line)
            .bg(Hsla::from(t.surface_2).opacity(0.5))
            .px(tw(4.0))
            .py(tw(2.5))
            .child(text(words.t("versions.saveFile"), 12.0, 16.0, 400.0, t.ink_dim))
            .child(div().flex().gap(tw(1.0)).children(buttons))
    }
}

/// `4:35`.
fn minutes(seconds: f64) -> String {
    let seconds = seconds.round().max(0.0) as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// Tailwind's `shadow-sm`.
fn shadow_small(t: &Tokens) -> BoxShadow {
    BoxShadow::new(px(0.0), css(1.0), Hsla::from(t.shade).opacity(0.05)).blur_radius(css(2.0) / 2.0)
}

fn section(t: &Tokens) -> Div {
    div().border_t(css(1.0)).border_color(t.line).px(tw(4.0)).py(tw(3.0))
}

fn row() -> Div {
    div().flex().items_center().justify_between()
}

fn caption(words: SharedString, t: &Tokens) -> Div {
    tracked(text(words.to_uppercase(), 11.5, 14.0, 600.0, t.ink_faint), 0.08)
}

/// A control of the panel: what it looks like is up to the caller, a click does `on_click`.
fn tap(
    id: &'static str,
    corner: f32,
    is_off: bool,
    on_click: Option<impl Fn(&mut App) + 'static>,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let focus = (!is_off).then(|| focus(&id.into(), window, cx));
    let ring = focus.as_ref().filter(|focus| focus.visible).map(|_| outline(0.0, Some(corner), 0.0, window, cx));
    div()
        .id(id)
        .debug_selector(|| id.into())
        .flex()
        .items_center()
        .rounded(css(corner))
        .when(is_off, |d| d.opacity(0.4))
        .when(!is_off, |d| d.cursor_pointer())
        .when_some(focus, |d, focus| d.track_focus(&focus.handle))
        .when_some(on_click.filter(|_| !is_off), |d, on_click| d.on_click(move |_, _, cx| on_click(cx)))
        .children(ring)
}

/// One of several choices side by side.
fn segment(
    id: &'static str,
    name: SharedString,
    is_on: bool,
    choose: impl Fn(&mut App) + 'static,
    t: &Tokens,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (fill, ink) = (Hsla::from(t.line).opacity(0.5), t.ink);
    tap(id, 6.0, false, Some(choose), window, cx)
        .flex_1()
        .flex_basis(px(0.0))
        .min_w_0()
        .h(tw(7.0))
        .justify_center()
        .px(tw(2.0))
        .text_color(if is_on { t.on_accent } else { t.ink_dim })
        .when(is_on, |d| d.bg(t.accent).shadow(vec![shadow_small(t)]))
        .when(!is_on, |d| d.hover(move |s| s.bg(fill).text_color(ink)))
        .child(crate::primitives::label(name, 12.0, 16.0, 500.0))
}

impl Render for SoundPanel {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let corner = GroupEffect { origin: point(1.0, 1.0), ..CLEAR };
        let motion = Passage {
            from: shifted(scaled(corner, 0.96), px(0.0), css(6.0)),
            comes: Timing::new(motion::SHORT, Curve::Out),
            to: shifted(scaled(corner, 0.97), px(0.0), css(4.0)),
            goes: Timing::new(ms(130), Curve::EaseIn),
        };
        let panel = self.is_open.then(|| ("panel", self.panel(window, cx)));
        div().absolute().right_0().bottom(relative(1.0)).pb(tw(3.0)).child(passing("sound-panel-place", panel, motion))
    }
}

impl SoundPanel {
    fn panel(&self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Tokens>().clone();
        let header = self.header(&t, window, cx);
        let editing = self.editing(&t, window, cx);
        let (speed, reverb) = (self.speed(&t, window, cx), self.reverb(&t, window, cx));
        let (pitch, file) = (self.pitch(&t, window, cx), self.file(&t, window, cx));
        div()
            .id("sound-panel")
            .debug_selector(|| "sound-panel".into())
            .occlude()
            .w(css(352.0))
            .rounded(css(12.0))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_3)
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)])
            .on_mouse_down_out(cx.listener(|panel, event: &MouseDownEvent, _, cx| {
                if !panel.button.get().contains(&event.position) {
                    panel.set_open(false, cx);
                }
            }))
            .child(header)
            .children(editing)
            .child(speed)
            .child(reverb)
            .child(pitch)
            .child(file)
    }
}
