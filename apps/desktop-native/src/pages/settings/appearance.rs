//! `AppearanceSettings.tsx`: the theme, the accent, the shade of the dark frame and what moves with
//! the music.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::json::Json;
use nemora_core::color::{ACCENT_PRESETS, AccentId, FRAME_SHADES, FrameShadeId};
use serde::Serialize;

use super::saved::Setting::{Not, Own};
use super::theme_preview::theme_preview;
use super::{Saved, check, description, rows};
use crate::css::{css, tw};
use crate::layers::Tip;
use crate::look::{Choice, opaque};
use crate::motion::{Curve, Timing, ms};
use crate::outside::is_dark;
use crate::primitives::focus::{focus, outline};
use crate::primitives::touch::{Touched, sunk, touch};
use crate::primitives::{Rich, icon, text};
use crate::theme::{Appearance, Tokens};
use crate::words::Words;

/// What moves with the music; each is off until it is turned on.
const VISUALS: [(&str, &str); 4] = [
    ("isBreathingCoverLight", "breathingCoverLight"),
    ("isLiveRowEqualizer", "liveRowEqualizer"),
    ("isAmbientFullScreen", "ambientFullScreen"),
    ("isFullScreenSpectrum", "fullScreenSpectrum"),
];

/// The view's name of a colour.
fn name_of(id: impl Serialize) -> String {
    match serde_json::to_value(id) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let choice = saved.read(cx).settings().look();
    let themes =
        div().child(description(words.t("settingsPage.changeTheme"), &t)).child(themes(&choice, saved, &t, window, cx));

    let from_cover = div()
        .mt(tw(4.0))
        .pl(tw(4.0))
        .child(check(saved, Own("isAccentFromCover"), "settingsPage.accentFromCover", cx))
        .child(description(words.t("settingsPage.accentFromCoverDescription"), &t).ml(tw(8.0)));
    let is_dark = t.appearance == Appearance::Dark;
    let accents = div()
        .child(description(words.t("settingsPage.accentColorDescription"), &t))
        .child(accents(choice.accent, saved, &t, window, cx))
        .child(from_cover)
        .when(is_dark, |d| {
            d.child(description(words.t("settingsPage.frameShadeDescription"), &t).mt(tw(5.0))).child(frames(
                choice.frame,
                saved,
                &t,
                window,
                cx,
            ))
        });

    let light = div()
        .child(description(words.t("settingsPage.enableImageBasedDynamicThemesDescription"), &t))
        .child(check(saved, Not("isCoverLightDisabled"), "settingsPage.enableImageBasedDynamicThemes", cx));

    let about = Rich::new("visuals", 13.5, 18.0)
        .dim()
        .strong(&words.t("settingsPage.visuals"))
        .plain(&format!(". {}", words.t("settingsPage.visualsDescription")));
    let visuals = div().child(about).children(VISUALS.map(|(key, name)| {
        let about = description(words.t(&format!("settingsPage.{name}Description")), &t);
        div().mt(tw(2.0)).child(check(saved, Own(key), &format!("settingsPage.{name}"), cx)).child(about.ml(tw(8.0)))
    }));
    rows(&t, [themes, accents, light, visuals])
}

/// The three themes to choose from, each by its picture.
fn themes(choice: &Choice, saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().clone();
    let [light, dark] = [Appearance::Light, Appearance::Dark].map(|appearance| choice.tokens(appearance, None));
    let look = saved.read(cx).parts().look.read(cx);
    let chosen = if look.follows_windows() { None } else { Some(look.appearance()) };
    let all = [
        ("lightThemeRadioBtn", "settingsPage.lightTheme", Some(Appearance::Light), &light, None),
        ("darkThemeRadioBtn", "settingsPage.darkTheme", Some(Appearance::Dark), &dark, None),
        ("systemThemeRadioBtn", "settingsPage.systemTheme", None, &light, Some(&dark)),
    ];
    let cards = all.map(|(id, name, theme, whole, half)| {
        let is_on = theme == chosen;
        let focus = focus(&id.into(), window, cx);
        let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
        let hover = Rgba { a: t.line.a * 0.6, ..t.line };
        let saved = saved.clone();
        div()
            .id(id)
            .debug_selector(|| id.to_owned())
            .relative()
            .flex_none()
            .mb(tw(2.0))
            .p(tw(4.0))
            .rounded(css(12.0))
            .flex()
            .flex_col()
            .items_center()
            .gap(tw(3.0))
            .cursor_pointer()
            .track_focus(&focus.handle)
            .map(|d| if is_on { d.bg(t.accent_soft) } else { d.bg(t.surface_2).hover(move |s| s.bg(hover)) })
            .on_click(move |_, window, cx| {
                let of_windows = if is_dark(window) { Appearance::Dark } else { Appearance::Light };
                let parts = saved.read(cx).parts().clone();
                parts.choose_theme(theme.unwrap_or(of_windows), theme.is_none(), cx);
            })
            // A ring around the card, outside of its box.
            .when(is_on, |d| {
                let ring = div().absolute().inset(css(-2.0)).rounded(css(14.0)).border(css(2.0)).border_color(t.echo);
                d.child(ring)
            })
            .child(theme_preview(whole, half, t))
            .child(text(words.t(name), 13.5, 18.0, 500.0, if is_on { t.echo } else { t.ink }))
            .children(ring)
    });
    div().flex().items_center().justify_between().max_w(css(768.0)).pl(tw(4.0)).pt(tw(4.0)).children(cards)
}

/// A colour to choose: a disc in it, with its name in a tip.
struct Swatch {
    id: SharedString,
    name: SharedString,
    is_on: bool,
    fill: Rgba,
    mark: Rgba,
}

impl Swatch {
    /// The disc, finished by `with`; it is a little larger under the mouse.
    fn disc(self, with: impl FnOnce(Stateful<Div>) -> Stateful<Div>, window: &mut Window, cx: &mut App) -> AnyElement {
        let id = ElementId::from(self.id.clone());
        let touch = touch(&id, window, cx);
        let timing = Timing::new(ms(150), Curve::Colour);
        let scale = sunk(&id, *touch.read(cx), (1.1, 1.1), timing, window, cx);
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(2.0, None, 0.0, window, cx));
        let name = self.id.to_string();
        let disc = div()
            .id(id)
            .touched(&touch)
            .debug_selector(|| name)
            .relative()
            .flex_none()
            .size(css(36.0))
            .rounded_full()
            .flex()
            .items_center()
            .justify_center()
            .bg(self.fill)
            .cursor_pointer()
            .track_focus(&focus.handle)
            .child(Tip::new(SharedString::from(format!("{}-tip", self.id)), self.name))
            .when(self.is_on, |d| d.child(icon("check", 18.0, false, self.mark)))
            .children(ring);
        group(with(disc)).scale(scale).into_any_element()
    }
}

/// A row of colours, and the name of the chosen one after them.
fn palette(discs: Vec<AnyElement>, chosen: SharedString, t: &Tokens) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(tw(3.0))
        .pl(tw(4.0))
        .pt(tw(4.0))
        .children(discs)
        .child(text(chosen, 12.0, 16.0, 400.0, t.ink_dim).ml(tw(1.0)))
}

/// Each accent as this theme draws it, ringed by its echo: the two colours the choice changes.
fn accents(chosen: AccentId, saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().clone();
    let named = |id| words.t(&format!("settingsPage.accentColors.{}", name_of(id)));
    let discs = ACCENT_PRESETS.iter().map(|(id, _)| {
        let id = *id;
        let shown = Choice { accent: id, is_accent_from_cover: false, ..Choice::default() }.tokens(t.appearance, None);
        let swatch = Swatch {
            id: format!("accent-{}", name_of(id)).into(),
            name: named(id),
            is_on: id == chosen,
            fill: shown.accent,
            mark: t.on_accent,
        };
        let saved = saved.clone();
        let with = move |disc: Stateful<Div>| {
            disc.border(css(3.0))
                .border_color(shown.echo)
                .on_click(move |_, _, cx| choose(&saved, "accentColor", name_of(id), cx))
        };
        swatch.disc(with, window, cx)
    });
    let discs = discs.collect();
    palette(discs, named(chosen), t)
}

fn frames(chosen: FrameShadeId, saved: &Entity<Saved>, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().clone();
    let named = |id| words.t(&format!("settingsPage.frameShades.{}", name_of(id)));
    let discs = FRAME_SHADES.iter().map(|(id, shade)| {
        let (id, is_on) = (*id, *id == chosen);
        let swatch = Swatch {
            id: format!("frame-{}", name_of(id)).into(),
            name: named(id),
            is_on,
            fill: opaque(*shade),
            mark: t.ink,
        };
        let saved = saved.clone();
        let ring = div().absolute().inset(css(-5.0)).rounded_full().border(css(2.0)).border_color(t.ink);
        let edge = Rgba { a: 0.5, ..t.ink_faint };
        let with = move |disc: Stateful<Div>| {
            disc.border(px(1.0))
                .border_color(edge)
                .when(is_on, |d| d.child(ring))
                .on_click(move |_, _, cx| choose(&saved, "frameShade", name_of(id), cx))
        };
        swatch.disc(with, window, cx)
    });
    let discs = discs.collect();
    palette(discs, named(chosen), t)
}

fn choose(saved: &Entity<Saved>, key: &'static str, name: String, cx: &mut App) {
    saved.update(cx, |saved, cx| saved.choose(key, Json::String(name), cx));
}
