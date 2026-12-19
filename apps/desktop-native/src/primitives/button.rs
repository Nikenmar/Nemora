//! `Button.tsx`: a pill with an icon, a label or both, in fifteen looks and three sizes.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::focus::{focus, held, outline};
use super::touch::{Touched, popped, sunk, touch};
use super::{glyph, label};
use crate::css::{css, tw};
use crate::layers::{Tip, shadow_float};
use crate::motion::{Curve, Spinning, Timing, glide_colour, ms, spinning};
use crate::theme::Tokens;

/// `ButtonVariant`: what the button weighs on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    /// The one main action of a place: blue.
    Primary,
    /// The usual button, on surface-2.
    Secondary,
    /// The main action over a cover's light, in the text's own colour, and a quieter one beside it.
    Ink,
    InkSoft,
    /// One of several to choose from: blue while it is the chosen one.
    Choice,
    /// A quieter labelled action.
    Outline,
    /// Icon buttons and actions that should not draw the eye.
    Ghost,
    /// The player's skip buttons: the text's own colour, fainter under the mouse, with no fill.
    Plain,
    /// Over a cover, in any theme: white, echo while its state is on.
    OnMedia,
    /// The same on a pane of glass.
    Glass,
    /// In the title bar over a cover: white in any state, with a fill while its state is on.
    OnMediaSquare,
    /// In the title bar of the full screen: quiet until the mouse is on it.
    TitleSquare,
    /// Over the page itself, with a shadow of its own.
    Floating,
    /// Destructive actions.
    Danger,
    /// The answer of a dialog that removes something for good: a solid red block of its own size.
    Remove,
}

/// `size`: `sm`, `md` (the default) or `lg`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

/// The lengths of a size (`SIZES` in `Button.tsx`), in CSS pixels.
struct Sizing {
    height: f32,
    gap: f32,
    padding: f32,
    label: f32,
    /// The font size of an icon-only button; its glyph is `glyph`.
    icon_text: f32,
    glyph: f32,
}

impl Size {
    fn sizing(self) -> Sizing {
        match self {
            Size::Small => Sizing { height: 28.0, gap: 6.0, padding: 12.0, label: 12.0, icon_text: 18.0, glyph: 16.0 },
            Size::Medium => Sizing { height: 32.0, gap: 8.0, padding: 14.0, label: 13.0, icon_text: 20.0, glyph: 18.0 },
            Size::Large => Sizing { height: 40.0, gap: 8.0, padding: 20.0, label: 13.5, icon_text: 22.0, glyph: 20.0 },
        }
    }
}

type OnClick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
/// Given where the menu is to open.
type OnMenu = Box<dyn Fn(Point<Pixels>, &mut Window, &mut App)>;
/// Given where the button is.
type OnOpen = Box<dyn Fn(Bounds<Pixels>, &mut Window, &mut App)>;

/// A button. Without a variant it is `Secondary` with a label and `Ghost` without one, as in the view.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    label: Option<SharedString>,
    icons: Vec<&'static str>,
    variant: Option<Variant>,
    size: Size,
    active: bool,
    lit: bool,
    filled: bool,
    disabled: bool,
    pending: bool,
    turning: Option<Curve>,
    square: Option<f32>,
    icon_size: Option<f32>,
    label_size: Option<f32>,
    wide: Option<f32>,
    is_filling: bool,
    gap: Option<f32>,
    sides: Option<f32>,
    tall: Option<f32>,
    is_echoing: bool,
    tooltip: Option<SharedString>,
    focus_handle: Option<FocusHandle>,
    on_click: Option<OnClick>,
    on_menu: Option<OnMenu>,
    on_open: Option<OnOpen>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            label: None,
            icons: Vec::new(),
            variant: None,
            size: Size::Medium,
            active: false,
            lit: false,
            filled: false,
            disabled: false,
            pending: false,
            turning: None,
            square: None,
            icon_size: None,
            label_size: None,
            wide: None,
            is_filling: false,
            gap: None,
            sides: None,
            tall: None,
            is_echoing: false,
            tooltip: None,
            focus_handle: None,
            on_click: None,
            on_menu: None,
            on_open: None,
        }
    }

    pub fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// One icon; call again for the view's `a;b` (several glyphs side by side).
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icons.push(name);
        self
    }

    pub fn variant(mut self, variant: Variant) -> Self {
        self.variant = Some(variant);
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// `isActive`: the button's state is on; its icon is filled, a ghost one turns echo.
    pub fn active(mut self, active: bool) -> Self {
        self.active = active;
        self
    }

    /// A ghost button in the echo colour without its state being on: what it opens is open.
    pub fn lit(mut self, lit: bool) -> Self {
        self.lit = lit;
        self
    }

    /// Its icon is filled whatever its state, as of the skip buttons.
    pub fn filled(mut self) -> Self {
        self.filled = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// `pendingAnimationOnDisabled`: while disabled, a turning ring stands in for the icon.
    pub fn pending(mut self, pending: bool) -> Self {
        self.pending = pending;
        self
    }

    /// While it is at work its icon turns round once a second, with this curve.
    pub fn turning(mut self, is_at_work: bool, curve: Curve) -> Self {
        self.turning = is_at_work.then_some(curve);
        self
    }

    /// The side of an icon button that is not its size's own (`!h-9 !w-9`), in CSS pixels.
    pub fn square(mut self, side: f32) -> Self {
        self.square = Some(side);
        self
    }

    /// The size of its icon where it is not that of the button's size, in CSS pixels.
    pub fn icon_size(mut self, size: f32) -> Self {
        self.icon_size = Some(size);
        self
    }

    /// The font size of its label where it is not that of the button's size, in CSS pixels.
    pub fn label_size(mut self, size: f32) -> Self {
        self.label_size = Some(size);
        self
    }

    /// The width of a labelled button that is not its label's own, in CSS pixels.
    pub fn wide(mut self, width: f32) -> Self {
        self.wide = Some(width);
        self
    }

    /// It takes what room the others in its row leave (`flex-1`).
    pub fn filling(mut self) -> Self {
        self.is_filling = true;
        self
    }

    /// The space between its icon and its label where it is not that of its size, in CSS pixels.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = Some(gap);
        self
    }

    /// The space at both sides of what it says where it is not that of its size, in CSS pixels.
    pub fn sides(mut self, space: f32) -> Self {
        self.sides = Some(space);
        self
    }

    /// Its height where it is not that of its size, in CSS pixels.
    pub fn tall(mut self, height: f32) -> Self {
        self.tall = Some(height);
        self
    }

    /// What it says takes the light accent under the mouse (`hover:text-echo`).
    pub fn echoing(mut self) -> Self {
        self.is_echoing = true;
        self
    }

    /// `tooltipLabel`: what an icon does, or more than the label says.
    pub fn tooltip(mut self, words: impl Into<SharedString>) -> Self {
        self.tooltip = Some(words.into());
        self
    }

    /// Its place in the Tab order is this handle, which its owner keeps (a tab stop): the owner can give
    /// it the keyboard before it is drawn.
    pub fn focus_handle(mut self, handle: &FocusHandle) -> Self {
        self.focus_handle = Some(handle.clone());
        self
    }

    pub fn on_click(mut self, handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// The right mouse button: a menu opens at the mouse.
    pub fn on_menu(mut self, handler: impl Fn(Point<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_menu = Some(Box::new(handler));
        self
    }

    /// A click that opens something at the button itself, as a menu does. The button keeps the
    /// keyboard's focus for when that closes.
    pub fn on_open(mut self, handler: impl Fn(Bounds<Pixels>, &mut Window, &mut App) + 'static) -> Self {
        self.on_open = Some(Box::new(handler));
        self
    }

    fn look(&self) -> Variant {
        self.variant.unwrap_or(if self.label.is_none() && !self.icons.is_empty() {
            Variant::Ghost
        } else {
            Variant::Secondary
        })
    }
}

/// The fill, text colour and hover fill of a look (`VARIANTS` in `Button.tsx`).
struct Colors {
    fill: Option<Hsla>,
    ink: Hsla,
    border: Option<Hsla>,
    hover_fill: Hsla,
    hover_ink: Hsla,
}

fn colors(look: Variant, active: bool, t: &Tokens) -> Colors {
    let line_70 = Hsla::from(Rgba { a: t.line.a * 0.7, ..t.line });
    match look {
        Variant::Primary => Colors {
            fill: Some(t.accent.into()),
            ink: t.on_accent.into(),
            border: None,
            hover_fill: t.accent_hover.into(),
            hover_ink: t.on_accent.into(),
        },
        Variant::Ink => Colors {
            fill: Some(t.ink.into()),
            ink: t.canvas.into(),
            border: None,
            hover_fill: t.ink.into(),
            hover_ink: t.canvas.into(),
        },
        Variant::InkSoft => Colors {
            fill: Some(Rgba { a: 0.1, ..t.ink }.into()),
            ink: t.ink.into(),
            border: None,
            hover_fill: Rgba { a: 0.2, ..t.ink }.into(),
            hover_ink: t.ink.into(),
        },
        Variant::Choice if active => Colors {
            fill: Some(t.accent_soft.into()),
            ink: t.echo.into(),
            border: None,
            hover_fill: t.accent_soft.into(),
            hover_ink: t.echo.into(),
        },
        Variant::Secondary | Variant::Choice => Colors {
            fill: Some(t.surface_2.into()),
            ink: t.ink.into(),
            border: None,
            hover_fill: line_70,
            hover_ink: t.ink.into(),
        },
        Variant::Outline => Colors {
            fill: None,
            ink: t.ink.into(),
            border: Some(t.line.into()),
            hover_fill: t.surface_2.into(),
            hover_ink: t.ink.into(),
        },
        Variant::Ghost => {
            let ink: Hsla = if active { t.echo.into() } else { t.ink_dim.into() };
            Colors {
                fill: None,
                ink,
                border: None,
                hover_fill: t.glass_hover.into(),
                hover_ink: if active { t.echo.into() } else { t.ink.into() },
            }
        }
        Variant::Plain => Colors {
            fill: None,
            ink: t.ink.into(),
            border: None,
            hover_fill: transparent_black(),
            hover_ink: t.ink.into(),
        },
        Variant::OnMedia | Variant::Glass => {
            let ink = if active { t.echo } else { t.on_media };
            let white = |a: f32| Hsla::from(Rgba { a, ..t.on_media });
            let is_glass = look == Variant::Glass;
            Colors {
                fill: is_glass.then(|| white(0.1)),
                ink: ink.into(),
                border: None,
                hover_fill: white(if is_glass { 0.2 } else { 0.15 }),
                hover_ink: ink.into(),
            }
        }
        Variant::OnMediaSquare => Colors {
            fill: active.then(|| t.surface_2.into()),
            ink: t.on_media.into(),
            border: None,
            hover_fill: t.glass_hover.into(),
            hover_ink: t.on_media.into(),
        },
        Variant::TitleSquare => Colors {
            fill: None,
            ink: t.ink_dim.into(),
            border: None,
            hover_fill: t.surface_2.into(),
            hover_ink: t.ink.into(),
        },
        Variant::Floating => Colors {
            fill: Some(t.surface_3.into()),
            ink: t.ink.into(),
            border: Some(t.glass_border.into()),
            hover_fill: t.surface_3.into(),
            hover_ink: t.ink.into(),
        },
        Variant::Danger => Colors {
            fill: Some(t.danger_soft.into()),
            ink: t.danger.into(),
            border: None,
            hover_fill: t.danger.into(),
            hover_ink: t.on_accent.into(),
        },
        Variant::Remove => Colors {
            fill: Some(t.danger.into()),
            ink: t.on_media.into(),
            border: None,
            hover_fill: t.danger.into(),
            hover_ink: t.on_media.into(),
        },
    }
}

/// `animate-spin-ease`: what is waited for, a ring that turns round once a second.
pub fn spinner(id: impl Into<ElementId>, color: impl Into<Hsla>) -> Spinning {
    spinning(id, ms(1000), Curve::EaseInOut, ring(color.into()))
}

/// 16 px, a 2 px border in this colour with its top side clear, so three quarters of a ring between
/// the box's diagonals.
fn ring(color: Hsla) -> impl IntoElement {
    let size = tw(4.0);
    let width = css(2.0);
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let radius = (f32::from(size) - f32::from(width)) / 2.0;
            let center = bounds.center();
            let at = |degrees: f32| {
                let r = degrees.to_radians();
                point(center.x + px(radius * r.cos()), center.y + px(radius * r.sin()))
            };
            let mut path = PathBuilder::stroke(width);
            path.move_to(at(-45.0));
            path.arc_to(point(px(radius), px(radius)), px(0.0), true, true, at(225.0));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    )
    .flex_none()
    .size(size)
}

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        // A disabled button is out of the Tab order, as a disabled <button> is.
        let focus = (!self.disabled).then(|| match self.focus_handle.clone() {
            Some(handle) => held(handle, window, cx),
            None => focus(&self.id, window, cx),
        });
        let look = self.look();
        let sizing = self.size.sizing();
        let mut colors = colors(look, self.active || self.lit, &t);
        // A button that becomes another one takes its colours in a moment (`transition-colors`).
        let changes = Timing::new(ms(150), Curve::Out);
        colors.ink = glide_colour((self.id.clone(), "ink"), colors.ink, changes, window, cx);
        let clear = colors.fill.unwrap_or(colors.ink).opacity(0.0);
        let fill = glide_colour((self.id.clone(), "fill"), colors.fill.unwrap_or(clear), changes, window, cx);
        colors.fill = (fill.a > 0.0).then_some(fill);
        let icon_only = self.label.is_none() && !self.icons.is_empty();
        let pending_now = self.pending && self.disabled;
        let filled = self.active || self.filled || matches!(look, Variant::Primary | Variant::Ink);

        let tip = self.tooltip.filter(|words| self.label.as_ref() != Some(words)).map(|words| {
            let tip = Tip::new(self.id.clone(), words).focused(focus.as_ref().is_some_and(|focus| focus.visible));
            if icon_only { tip } else { tip.slow() }
        });

        let name = self.id.to_string();
        let id = self.id.clone();
        let touch = touch(&id, window, cx);
        let heart = self.icons.contains(&"favorite").then(|| popped((id.clone(), "pop"), self.active, window, cx));
        let mut button = div()
            .id(self.id)
            .touched(&touch)
            .debug_selector(|| name)
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .h(css(self.tall.unwrap_or(sizing.height)))
            .rounded_full()
            .whitespace_nowrap()
            .text_color(colors.ink)
            .when_some(colors.fill, |b, fill| b.bg(fill))
            .when_some(colors.border, |b, border| b.border(css(1.0)).border_color(border))
            .when(look == Variant::Floating, |b| b.shadow(vec![shadow_float(&t)]));
        button = if icon_only {
            button.size(css(self.square.unwrap_or(sizing.height))).text_size(css(sizing.icon_text))
        } else {
            let button = button.gap(css(self.gap.unwrap_or(sizing.gap))).px(css(self.sides.unwrap_or(sizing.padding)));
            button.when_some(self.wide, |b, width| b.w(css(width))).when(self.is_filling, |b| b.flex_1().min_w_0())
        };
        let corner = match look {
            Variant::Remove => Some(8.0),
            Variant::OnMediaSquare | Variant::TitleSquare => Some(6.0),
            _ => None,
        };
        button = button.when_some(corner, |b, corner| b.rounded(css(corner)));
        if look == Variant::Remove {
            // `h-10 w-48`.
            button = button.w(css(192.0)).h(css(40.0));
        }
        if self.disabled {
            button = button.opacity(0.4);
        } else {
            let hover_ink = if self.is_echoing { t.echo.into() } else { colors.hover_ink };
            let hover_fill = colors.hover_fill;
            let faint = match look {
                Variant::Plain => Some(0.8),
                Variant::Ink => Some(0.9),
                _ => None,
            };
            button = button.cursor_pointer().hover(move |s| {
                let s = s.bg(hover_fill).text_color(hover_ink);
                if let Some(faint) = faint { s.opacity(faint) } else { s }
            });
            if let Some(handler) = self.on_click {
                button = button.on_click(move |event, window, cx| {
                    // `removeFocusOnClick`: Space after a click is the player's again.
                    window.blur(cx);
                    handler(event, window, cx);
                });
            }
            if let Some(handler) = self.on_open {
                let place = Rc::new(Cell::new(Bounds::default()));
                let kept = place.clone();
                button = button
                    .child(canvas(move |bounds, _, _| kept.set(bounds), |_, _, _, _| ()).absolute().size_full())
                    .on_click(move |event, window, cx| {
                        if !event.is_keyboard() {
                            window.blur(cx);
                        }
                        handler(place.get(), window, cx);
                    });
            }
        }
        if let Some(handler) = self.on_menu {
            button = button.on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                handler(event.position, window, cx);
            });
        }

        if let Some(focus) = &focus {
            button = button.track_focus(&focus.handle);
            if focus.visible {
                let border = if colors.border.is_some() { 1.0 } else { 0.0 };
                button = button.child(outline(2.0, corner, border, window, cx));
            }
        }
        if pending_now {
            button = button.child(spinner((id.clone(), "pending"), colors.ink));
        } else {
            for name in &self.icons {
                let sign = glyph(name, self.icon_size.unwrap_or(sizing.glyph), filled);
                button = match (heart.filter(|_| *name == "favorite"), self.turning) {
                    (Some(heart), _) => {
                        button.relative().child(group(sign).scale(heart.scale)).children(heart.ring(cx))
                    }
                    (None, Some(curve)) => button.child(spinning((id.clone(), "turns"), ms(1000), curve, sign)),
                    (None, None) => button.child(sign),
                };
            }
        }
        if let Some(text) = self.label {
            // `leading-none`: the label's line is its font size.
            let size = self.label_size.unwrap_or(sizing.label);
            button = button.child(label(text, size, size, 500.0));
        }
        let pressed = if self.disabled { 1.0 } else { 0.97 };
        let scale = sunk(&id, *touch.read(cx), (1.0, pressed), Timing::new(ms(150), Curve::Out), window, cx);
        group(button.children(tip)).scale(scale)
    }
}
