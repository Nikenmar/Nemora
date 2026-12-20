//! Nemora (NEMORA.md, F32): the middle button scrolls the way Chromium's autoscroll does on
//! Windows (`AutoscrollController`, middle click).
//!
//! The middle button pressed over a scrolled element that can move starts it there, at the place
//! pressed, which a round mark shows. The mouse away from that place scrolls towards it, the faster
//! the farther: nothing within 15 px, then `0.008 * distance^2.2` pixels a second on each side
//! (Chromium's `-0.000008 * distance^2.2` handed to a fling; the unit is taken as a millisecond,
//! which is an estimate). On a side the element cannot move, the scrolled element around it moves.
//! Let go at once, the button leaves it going until any button or key is pressed, and the press
//! that stops it does nothing else; held while the mouse moved, letting it go stops it. The wheel,
//! a key, or the window losing its focus stop it too.

use std::{
    cell::RefCell,
    rc::{Rc, Weak},
    time::{Duration, Instant},
};

use super::wheel_motion::{Gliding, Track};
use crate::{
    App, BorderStyle, Bounds, CursorStyle, DispatchPhase, Global, Hitbox, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Point, ScrollEvent, Window, point, px, quad, rgb,
    size,
};

/// With this global ([`MiddleClickAutoscroll::init`]) the middle button autoscrolls. Without it
/// nothing differs from upstream.
#[derive(Default)]
pub struct MiddleClickAutoscroll {
    session: Option<Session>,
    /// The button whose press stopped it: its letting go does nothing either.
    swallows_up: Option<MouseButton>,
}

impl Global for MiddleClickAutoscroll {}

impl MiddleClickAutoscroll {
    /// Turns autoscroll on: the global, and a key that stops it.
    pub fn init(cx: &mut App) {
        cx.set_global(Self::default());
        cx.observe_keystrokes(|_, window, cx| {
            if stop(cx) {
                window.refresh();
            }
        })
        .detach();
    }
}

/// No movement this near the place pressed (Chromium's `kNoMiddleClickAutoscrollRadius`).
const STILL_WITHIN: f32 = 15.0;
/// Pixels a second at a distance `d` beyond that: `SPEED * d^POWER`.
const SPEED: f32 = 0.008;
const POWER: f32 = 2.2;
/// The longest step a frame takes, so that a frame late after a pause does not jump.
const LONGEST_STEP: Duration = Duration::from_millis(50);
/// The mark at the place pressed.
const MARK: f32 = 26.0;

/// What letting go of the middle button does.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// The button is down and the mouse still: letting it go leaves it going.
    Pressed,
    /// The button is held and the mouse has moved: letting it go stops it.
    Held,
    /// The button was let go at once: the mouse steers until a button or a key.
    Going,
}

/// One autoscroll, from the press that starts it.
struct Session {
    /// Where the middle button was pressed, in the window.
    origin: Point<Pixels>,
    mouse: Point<Pixels>,
    mode: Mode,
    /// The elements it scrolls, innermost first: each on the sides those within it cannot move.
    tracks: Vec<Weak<RefCell<Track>>>,
    /// While the press that starts it is handed on: the elements around the first one join.
    joining: bool,
}

impl Session {
    fn live(&self) -> impl Iterator<Item = (Rc<RefCell<Track>>, Panning)> + '_ {
        self.tracks.iter().filter_map(|track| {
            let track = track.upgrade()?;
            let panning = track.borrow().panning?;
            Some((track, panning))
        })
    }

    /// The sides it scrolls on, by all its elements.
    fn sides(&self) -> Point<bool> {
        self.live().fold(point(false, false), |all, (_, panning)| {
            point(all.x || panning.sides.x, all.y || panning.sides.y)
        })
    }

    /// Pixels a second on each of `sides`, towards the end the mouse is on.
    fn velocity(&self, sides: Point<bool>) -> Point<f32> {
        let speed = |away: Pixels, side: bool| {
            let away = f32::from(away);
            if !side || away.abs() <= STILL_WITHIN { 0.0 } else { away.signum() * SPEED * away.abs().powf(POWER) }
        };
        let away = self.mouse - self.origin;
        point(speed(away.x, sides.x), speed(away.y, sides.y))
    }
}

/// An element in an autoscroll.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Panning {
    /// The sides it scrolls on.
    sides: Point<bool>,
    /// When it last moved the element.
    moved_at: Option<Instant>,
}

/// Listens for the middle button over an element whose sides `scrolls` (its overflow), and while
/// something autoscrolls, for what stops it. Once a frame, while it is painted.
pub(crate) fn listen(gliding: &Gliding, hitbox: &Hitbox, scrolls: Point<bool>, window: &mut Window, cx: &App) {
    let Some(autoscroll) = cx.try_global::<MiddleClickAutoscroll>() else { return };
    let is_going = autoscroll.session.is_some() || autoscroll.swallows_up.is_some();
    let view = window.current_view();
    let (gliding, hitbox) = (gliding.clone(), hitbox.clone());
    window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
        if phase == DispatchPhase::Bubble
            && event.button == MouseButton::Middle
            && hitbox.should_handle_scroll(window)
            && press(&gliding, event.position, scrolls, window, cx)
        {
            cx.notify(view);
        }
    });
    if !is_going {
        return;
    }
    // The same for every element in it: the first one to hear an event acts on it.
    window.on_mouse_event(move |event: &MouseDownEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && stop(cx) {
            cx.global_mut::<MiddleClickAutoscroll>().swallows_up = Some(event.button);
            cx.stop_propagation();
            cx.notify(view);
        }
    });
    window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && released(event.button, cx) {
            cx.stop_propagation();
            cx.notify(view);
        }
    });
    window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && moved(event.position, cx) {
            cx.notify(view);
        }
    });
    window.on_mouse_event(move |_: &ScrollEvent, phase, _, cx| {
        if phase == DispatchPhase::Capture && stop(cx) {
            cx.notify(view);
        }
    });
}

/// The middle button pressed at `at` over an element: whether it joins an autoscroll, as it does
/// when it can move on a side no element within it took.
fn press(gliding: &Gliding, at: Point<Pixels>, scrolls: Point<bool>, window: &mut Window, cx: &mut App) -> bool {
    let most = gliding.borrow().most();
    let can = point(scrolls.x && most.x > px(0.0), scrolls.y && most.y > px(0.0));
    let joining = cx.global::<MiddleClickAutoscroll>().session.as_ref().filter(|session| session.joining);
    let sides = match joining {
        Some(session) => {
            let taken = session.sides();
            point(can.x && !taken.x, can.y && !taken.y)
        }
        None => can,
    };
    let joins = joining.is_some();
    if !sides.x && !sides.y {
        return false;
    }
    if !joins {
        // One left by elements no longer drawn.
        stop(cx);
        cx.global_mut::<MiddleClickAutoscroll>().session =
            Some(Session { origin: at, mouse: at, mode: Mode::Pressed, tracks: Vec::new(), joining: true });
        window.defer(cx, |_, cx| {
            if let Some(session) = cx.global_mut::<MiddleClickAutoscroll>().session.as_mut() {
                session.joining = false;
            }
        });
    }
    let mut track = gliding.borrow_mut();
    track.stop_gliding();
    track.panning = Some(Panning { sides, moved_at: None });
    drop(track);
    if let Some(session) = cx.global_mut::<MiddleClickAutoscroll>().session.as_mut() {
        session.tracks.push(Rc::downgrade(gliding));
    }
    true
}

/// The mouse moved to `to`: whether something autoscrolls.
fn moved(to: Point<Pixels>, cx: &mut App) -> bool {
    let Some(session) = cx.global_mut::<MiddleClickAutoscroll>().session.as_mut() else { return false };
    session.mouse = to;
    if session.mode == Mode::Pressed && session.velocity(session.sides()) != point(0.0, 0.0) {
        session.mode = Mode::Held;
    }
    true
}

/// A button let go: whether it belonged to autoscroll, which a held autoscroll stops at.
fn released(button: MouseButton, cx: &mut App) -> bool {
    let autoscroll = cx.global_mut::<MiddleClickAutoscroll>();
    if autoscroll.swallows_up == Some(button) {
        autoscroll.swallows_up = None;
        return true;
    }
    let Some(session) = autoscroll.session.as_mut().filter(|_| button == MouseButton::Middle) else { return false };
    match session.mode {
        Mode::Pressed => session.mode = Mode::Going,
        Mode::Held => {
            stop(cx);
        }
        Mode::Going => {}
    }
    true
}

/// Stops whatever autoscrolls: whether something did.
fn stop(cx: &mut App) -> bool {
    if !cx.has_global::<MiddleClickAutoscroll>() {
        return false;
    }
    let Some(session) = cx.global_mut::<MiddleClickAutoscroll>().session.take() else { return false };
    let mut was = false;
    for (track, _) in session.live() {
        track.borrow_mut().panning = None;
        was = true;
    }
    was
}

/// Moves an autoscrolling element on before it is laid out; `most` is how far it can go.
pub(crate) fn advance(gliding: &Gliding, offset: &mut Point<Pixels>, most: Point<Pixels>, window: &Window, cx: &mut App) {
    let Some(panning) = gliding.borrow().panning else { return };
    let velocity = match cx.try_global::<MiddleClickAutoscroll>().and_then(|autoscroll| autoscroll.session.as_ref()) {
        Some(session) if window.is_window_active() => session.velocity(panning.sides),
        Some(_) => {
            stop(cx);
            return;
        }
        None => {
            gliding.borrow_mut().panning = None;
            return;
        }
    };
    let now = cx.background_executor().now();
    let step = panning.moved_at.map_or(Duration::ZERO, |at| now.saturating_duration_since(at).min(LONGEST_STEP));
    if let Some(panning) = gliding.borrow_mut().panning.as_mut() {
        panning.moved_at = Some(now);
    }
    if velocity == point(0.0, 0.0) {
        return;
    }
    let step = step.as_secs_f32();
    let to = *offset - point(px(velocity.x * step), px(velocity.y * step));
    *offset = point(to.x.clamp(-most.x, px(0.0)), to.y.clamp(-most.y, px(0.0)));
    window.request_animation_frame();
}

/// Paints the mark at the place pressed, and the cursor, from the innermost element of an
/// autoscroll.
pub(crate) fn paint(gliding: &Gliding, window: &mut Window, cx: &App) {
    let Some(session) = cx.try_global::<MiddleClickAutoscroll>().and_then(|autoscroll| autoscroll.session.as_ref())
    else {
        return;
    };
    if !session.live().next().is_some_and(|(track, _)| Rc::ptr_eq(&track, gliding)) {
        return;
    }
    let sides = session.sides();
    window.set_window_cursor_style(match (sides.x, sides.y) {
        (true, false) => CursorStyle::ResizeLeftRight,
        _ => CursorStyle::ResizeUpDown,
    });
    let radius = px(MARK / 2.0);
    let center = session.origin;
    let circle = Bounds::new(center - point(radius, radius), size(radius * 2.0, radius * 2.0));
    window.paint_quad(quad(circle, radius, rgb(0xfafafa), px(1.0), rgb(0x8a8a8a), BorderStyle::Solid));
    let ink = rgb(0x3c3c3c);
    let dot = px(1.5);
    let middle = Bounds::new(center - point(dot, dot), size(dot * 2.0, dot * 2.0));
    window.paint_quad(quad(middle, dot, ink, px(0.0), ink, BorderStyle::Solid));
    // A small triangle on each side it scrolls on, pointing out.
    let arrow = |toward: Point<f32>| {
        let (tip, base, half) = (MARK / 2.0 - 3.0, MARK / 2.0 - 7.5, 4.0);
        let at = |along: f32, across: f32| {
            center + point(px(toward.x * along - toward.y * across), px(toward.y * along + toward.x * across))
        };
        let mut path = PathBuilder::fill();
        path.move_to(at(tip, 0.0));
        path.line_to(at(base, half));
        path.line_to(at(base, -half));
        path.close();
        path.build().ok()
    };
    let mut toward = Vec::new();
    if sides.y {
        toward.extend([point(0.0, -1.0), point(0.0, 1.0)]);
    }
    if sides.x {
        toward.extend([point(-1.0, 0.0), point(1.0, 0.0)]);
    }
    for path in toward.into_iter().filter_map(arrow) {
        window.paint_path(path, ink);
    }
}
