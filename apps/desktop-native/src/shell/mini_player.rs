//! `MiniPlayer/MiniPlayer.tsx`: the cover as the whole window, and over it, while the mouse is there
//! or the song is paused, the controls.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::backdrop::Backdrop;
use super::controls::{PlayButton, volume_slider};
use super::lyrics_view::LyricsView;
use super::seek_bar::SeekBar;
use super::up_next;
use crate::css::{css, tw};
use crate::filter::Filter;
use crate::layers::Tip;
use crate::lyrics::Lyrics;
use crate::motion::{Curve, Timing, glide, ms, share};
use crate::parts::Parts;
use crate::player::{Bar, Press};
use crate::primitives::link::cut;
use crate::primitives::touch::{Touched, touch};
use crate::primitives::{Button, Size, Variant, glyph, text};
use crate::shapes::Shape;
use crate::theme::Tokens;
use crate::words::Words;

pub struct MiniPlayer {
    parts: Parts,
    seek_bar: Entity<SeekBar>,
    lyrics: Entity<LyricsView>,
    backdrop: Backdrop,
    /// The mouse is over the window, title bar included.
    is_hovered: bool,
    /// What Windows said of the mouse at the last frame: it leaves without a move of its own.
    was_in_window: bool,
    /// Around the volume, which the keyboard shows too.
    volume_focus: FocusHandle,
    /// The look of the cover before the last change, the one now and when it changed: one passes
    /// into the other (`transition-[filter]`).
    cover_look: (Filter, Filter, Option<std::time::Instant>),
}

/// `transition-[filter] delay-100 duration-200 ease-in-out` of the cover.
const COVER_LOOK: Timing = Timing::new(ms(200), Curve::EaseInOut).after(ms(100));

/// Tailwind's `transition` of 150 ms, of the lines and of the words over the cover.
const STEPS_BACK: Timing = Timing::new(ms(150), Curve::Colour);

impl MiniPlayer {
    pub fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        let seek_bar = cx.new(|_| SeekBar::new(parts.deck.clone()));
        cx.observe(&seek_bar, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.deck, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.shapes, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.up_next, |_, _, cx| cx.notify()).detach();
        cx.observe(&parts.lyrics, |_, _, cx| cx.notify()).detach();
        Self {
            lyrics: cx.new(|cx| LyricsView::new(parts.clone(), Shape::Mini, cx)),
            parts,
            seek_bar,
            backdrop: Backdrop::default(),
            is_hovered: false,
            was_in_window: false,
            volume_focus: cx.focus_handle(),
            cover_look: (Filter::default(), Filter::default(), None),
        }
    }

    /// The cover as `look` has it, coming from the look before while that changes. The pictures of
    /// both are kept, so it passes from one to the other rather than through every blur between.
    fn cover(
        &mut self,
        cover: Option<&std::path::Path>,
        look: Filter,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<Div> {
        if look != self.cover_look.1 {
            self.cover_look = (self.cover_look.1, look, Some(cx.background_executor().now()));
        }
        let (was, now, since) = self.cover_look;
        let coming = since.and_then(|since| share(since, COVER_LOOK, window, cx));
        let Some(coming) = coming else {
            return self.backdrop.draw(cover, now, 1.0, window, cx);
        };
        let under = self.backdrop.draw(cover, was, 1.0, window, cx)?;
        let over = self.backdrop.draw(cover, now, 1.0, window, cx)?;
        Some(div().absolute().inset_0().child(under).child(div().absolute().inset_0().opacity(coming).child(over)))
    }

    fn press(&self, press: Press) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
        let deck = self.parts.deck.clone();
        move |_, _, cx| deck.read(cx).press(press.clone())
    }

    /// Follows the mouse over the window. Its own hitbox would lose it to the window's buttons.
    fn follow_mouse(&self, cx: &Context<Self>) -> Canvas<()> {
        let mini = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, (), window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Capture {
                        return;
                    }
                    let is_over =
                        Bounds { origin: Point::default(), size: window.viewport_size() }.contains(&event.position);
                    let _ = mini.update(cx, |mini, cx| {
                        if mini.is_hovered != is_over {
                            mini.is_hovered = is_over;
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
    }

    /// `TitleBarContainer`: the window is dragged by it.
    fn title_bar(&self, t: &Tokens, is_shown: bool, window: &Window, cx: &App) -> Div {
        let words = cx.global::<Words>();
        let shapes = &self.parts.shapes;
        let is_on_top = shapes.read(cx).is_on_top();
        let control = |id: &'static str, icon: &'static str, tip: &str| {
            Button::new(id).icon(icon).variant(Variant::OnMediaSquare).tooltip(words.t(tip))
        };
        let leave = control("go-to-main-player", "pip_exit", "player.goToMainPlayer").size(Size::Large).square(32.0);
        let leave = leave.on_click({
            let shapes = shapes.clone();
            move |_, window, cx| shapes.update(cx, |shapes, cx| shapes.change(Shape::Normal, window, cx))
        });
        let (icon, tip) = match is_on_top {
            true => ("move_down", "miniPlayer.alwaysOnTopEnabled"),
            false => ("move_up", "miniPlayer.alwaysOnTopDisabled"),
        };
        let on_top = control("always-on-top", icon, tip).lit(is_on_top).on_click({
            let shapes = shapes.clone();
            move |_, window, cx| shapes.update(cx, |shapes, cx| shapes.toggle_on_top(window, cx))
        });
        let window_button = |name: &'static str, area: Option<WindowControlArea>, fill: Rgba, ink: Rgba| {
            div()
                .id(name)
                .flex_none()
                .w(css(32.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.ink_dim)
                .when_some(area, |d, area| d.window_control_area(area))
                // Takes the mouse from the drag area around it.
                .occlude()
                .hover(move |s| s.bg(fill).text_color(ink))
                .child(glyph(name, 18.0, false))
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h((window.viewport_size().height * 0.15).min(css(36.0)))
            .flex()
            .justify_end()
            .window_control_area(WindowControlArea::Drag)
            .when(!is_shown, |d| d.opacity(0.0))
            // Chromium rounds the first icon down the window, so its 4 px are a hair more here.
            .child(div().flex_none().mt(css(4.02)).occlude().flex().child(leave).child(on_top))
            .child(window_button("minimize", Some(WindowControlArea::Min), Rgba { a: 0.6, ..t.line }, t.ink))
            // Nemora's own, which may hide the window instead (`system::close`).
            .child(
                window_button("close", None, t.danger, t.on_media)
                    .on_click(|_, window, cx| crate::system::close(window, cx)),
            )
    }

    fn controls(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let button = |id: &'static str, icon: &'static str, tip: &str| {
            Button::new(id).icon(icon).variant(Variant::OnMedia).tooltip(words.t(tip))
        };
        let skip = |id: &'static str, icon: &'static str, tip: &str| {
            button(id, icon, tip).filled().size(Size::Large).square(36.0)
        };
        let like =
            button("like", "favorite", if bar.is_known { "player.likeDislike" } else { "player.likeDislikeDisabled" })
                .active(bar.is_liked)
                .disabled(!bar.is_known)
                .on_click(self.press(Press::Like));
        let play = PlayButton { side: 44.0, icon: 20.0, fill: t.on_media, ink: t.shade };
        let height = window.viewport_size().height;
        let is_lyrics = self.parts.lyrics.read(cx).is_wanted_in(Shape::Mini);
        div()
            .absolute()
            .left_0()
            .w_full()
            .top(height * 0.45 - css(44.0) / 2.0)
            .flex()
            .items_center()
            .justify_center()
            .gap(tw(2.0))
            .child(like)
            .child(skip("previous", "skip_previous", "player.prevSong").on_click(self.press(Press::Back)))
            .child(play.draw(&self.parts.deck, window, cx))
            .child(skip("next", "skip_next", "player.nextSong").on_click(self.press(Press::Next)))
            .child(button("lyrics", "lyrics", "player.lyrics").active(is_lyrics).on_click({
                let lyrics = self.parts.lyrics.clone();
                move |_, _, cx| lyrics.update(cx, Lyrics::toggle)
            }))
    }

    /// The song's name and, under the mouse, the volume in its place.
    fn info(&self, t: &Tokens, bar: &Bar, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = ElementId::Name("mini-info".into());
        let is_volume = self.volume_focus.contains_focused(window, cx);
        let touched = touch(&id, window, cx);
        // Under the mouse the words step back and the volume comes, 200 ms after it came; with the
        // keyboard on the volume at once (`delay-200`, `group-focus-within/info:delay-0`).
        let wait = if is_volume { ms(0) } else { ms(200) };
        let back = if touched.read(cx).is_over || is_volume { 1.0 } else { 0.0 };
        let back = glide("mini-info-back", back, STEPS_BACK.after(wait), window, cx);
        let soft = Rgba { a: 0.8, ..t.on_media };
        let words = cx.global::<Words>().clone();
        let names = bar.song.as_ref().map(|song| {
            let artists = match song.artists.is_empty() {
                true => words.t("common.unknownArtist"),
                false => song.artists.join(", ").into(),
            };
            let title = cut(text(song.title.clone(), 15.0, 20.0, 600.0, t.on_media))
                .max_w_full()
                .child(Tip::of_cut_text("mini-title", song.title.clone()));
            let below =
                up_next::line(&self.parts, soft, Rgba { a: 0.6, ..t.on_media }, window, cx).unwrap_or_else(|| {
                    cut(text(artists.clone(), 12.0, 16.0, 400.0, soft)).child(Tip::of_cut_text("mini-artists", artists))
                });
            let words = div().id("mini-words").w_full().flex().flex_col().items_center();
            group(words.child(title).child(below.max_w_full())).opacity(1.0 - 0.5 * back).blur(css(4.0) * back)
        });
        let mute = Button::new("mute")
            .icon(if bar.is_muted { "volume_off" } else { "volume_up" })
            .active(bar.is_muted)
            .tooltip(words.t("player.muteUnmute"))
            .on_click(self.press(Press::Mute));
        let slider = volume_slider("volume-bar", &self.parts.deck, cx).ink(Rgba { a: 0.5, ..t.ink }).echo_on_hover();
        let volume = div()
            .id("mini-volume")
            .track_focus(&self.volume_focus)
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .gap(tw(2.0))
            .opacity(back)
            .child(mute)
            .child(div().w(css(129.0)).child(slider));
        div()
            .id(id)
            .touched(&touched)
            .absolute()
            .left_0()
            .bottom_0()
            .w_full()
            .h(relative(0.5))
            .px(tw(4.0))
            .flex()
            .items_center()
            .justify_center()
            .children(names)
            .child(volume)
    }

    /// The seek bar along the window's bottom; it comes up and grows while the controls show.
    fn seek(&self, t: &Tokens, is_active: bool, window: &Window, cx: &App) -> Div {
        let slider = SeekBar::slider(&self.seek_bar, "seek-bar", cx).ink(t.accent).rest(Rgba { a: 0.25, ..t.accent });
        let (slider, lift, inset) = match is_active {
            true => (slider.thick(12.0), css(12.0), window.viewport_size().width * 0.025),
            false => (slider.coverage(&[0.92, 1.0, 1.0, 1.0]), px(0.0), px(0.0)),
        };
        // The mouse finds it by 24 px, the track's 4 in their middle.
        div().absolute().left(inset).right(inset).bottom(lift - css(10.0)).child(slider)
    }
}

impl Render for MiniPlayer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let bar = self.parts.deck.read(cx).bar().clone();
        let is_in_window = window.is_window_hovered();
        if self.was_in_window && !is_in_window {
            self.is_hovered = false;
        }
        self.was_in_window = is_in_window;
        let is_active = self.is_hovered || window.focused(cx).is_some();
        let is_shown = is_active || !bar.is_playing;

        let is_lyrics = self.parts.lyrics.read(cx).is_wanted_in(Shape::Mini);
        let filter = match (bar.is_playing, is_active) {
            _ if is_lyrics => Filter { blur: 16.0, brightness: 0.25, ..Filter::default() },
            (false, _) => Filter { blur: 16.0, brightness: 0.75, ..Filter::default() },
            (true, true) => Filter { blur: 2.0, brightness: 0.75, ..Filter::default() },
            (true, false) => Filter::default(),
        };
        let cover = bar.song.as_ref().and_then(|song| song.cover.clone());
        let cover = self.cover(cover.as_deref(), filter, window, cx);
        let shade = |a: f32| Rgba { a, ..t.shade };
        let dusk = css_linear_gradient(180.0, &css_color_stops(&[0.0, 0.3, 0.85].map(|a| (shade(a).into(), None))));
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(t.canvas)
            .child(self.follow_mouse(cx))
            .children(cover)
            .when(!is_lyrics, |d| d.child(div().absolute().size_full().bg(dusk)))
            // Under the controls the lines step back, blurred and darker (`blur-sm brightness-50`).
            .when(is_lyrics, |d| {
                let back = glide("mini-lyrics-back", if is_shown { 1.0 } else { 0.0 }, STEPS_BACK, window, cx);
                let lines = div().absolute().inset_0().child(self.lyrics.clone());
                d.child(group(lines).opacity(1.0 - 0.5 * back).blur(css(4.0) * back))
            })
            .when(!is_lyrics || is_shown, |d| d.child(self.info(&t, &bar, window, cx)))
            .when(is_shown, |d| d.child(self.controls(&t, &bar, window, cx)))
            .child(self.seek(&t, is_active, window, cx))
            .child(self.title_bar(&t, is_shown, window, cx))
    }
}
