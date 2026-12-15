//! `SteeringBar.tsx`: what steers Smart Shuffle this session, each as a chip that takes it back, and
//! the session's filters when the settings offer them.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::smart_shuffle::{Filter, Steer, Steered, Steering};
use nemora_i18n::Options;

use crate::css::{css, tw};
use crate::parts::Parts;
use crate::player::Press;
use crate::primitives::focus::{focus, outline};
use crate::primitives::{glyph, label, text};
use crate::theme::Tokens;
use crate::words::Words;

/// What is on, and the act that takes it back.
fn taken(steering: &Steering, words: &Words) -> Vec<(SharedString, Steer)> {
    let named = |key: &str, name: &str| words.with(&format!("smartShuffle.{key}"), &Options::new().text("name", name));
    let title = |song: &String| steering.titles.get(song).unwrap_or(song).clone();
    let mut chips = Vec::new();
    if steering.mode.is_some() {
        chips.push((named("chipMode", &words.shuffle_mode(steering.mode)), Steer::Mode(None)));
    }
    if steering.lens.is_some() || !steering.lens_songs.is_empty() {
        let name = steering.lens_name.as_deref().unwrap_or_default();
        chips.push((named("chipLens", name), Steer::Lens { tierlist: None, songs: Vec::new(), name: None }));
    }
    if steering.follow {
        let name = steering.follow_name.as_deref().unwrap_or_default();
        chips.push((named("chipRadio", name), Steer::Follow { on: false, name: None }));
    }
    let artist = |name: &String| (named("chipLess", name), Steer::Remove(Steered::LessArtists, name.clone()));
    let more = |song: &String| (named("chipMore", &title(song)), Steer::Remove(Steered::MoreLike, song.clone()));
    let later = |song: &String| (named("chipNotNow", &title(song)), Steer::Remove(Steered::NotNow, song.clone()));
    chips.extend(steering.less_artists.iter().map(artist));
    chips.extend(steering.more_like.iter().map(more));
    chips.extend(steering.not_now.iter().map(later));
    chips
}

/// A pill of the bar.
struct Chip {
    id: ElementId,
    said: SharedString,
    /// The signs before the words and after them.
    signs: [Option<&'static str>; 2],
    /// The fill and the colour of the words, at rest and under the mouse.
    rest: (Option<Rgba>, Rgba),
    hover: (Option<Rgba>, Rgba),
    act: Steer,
}

impl Chip {
    fn under_mouse(style: StyleRefinement, (fill, ink): (Option<Rgba>, Rgba)) -> StyleRefinement {
        let style = style.text_color(ink);
        match fill {
            Some(fill) => style.bg(fill),
            None => style,
        }
    }

    fn draw(self, parts: &Parts, window: &mut Window, cx: &mut App) -> Stateful<Div> {
        let Self { id, said, signs, rest, hover, act } = self;
        let deck = parts.deck.clone();
        let focus = focus(&id, window, cx);
        let ring = focus.visible.then(|| outline(0.0, None, 0.0, window, cx));
        let name = id.to_string();
        let [before, after] = signs.map(|sign| sign.map(|sign| glyph(sign, 14.0, false)));
        div()
            .id(id)
            .debug_selector(move || name)
            .relative()
            .flex_none()
            .flex()
            .items_center()
            .gap(tw(1.0))
            .h(tw(7.0))
            .max_w(css(256.0))
            .px(tw(3.0))
            .rounded_full()
            .cursor_pointer()
            .when_some(rest.0, |d, fill| d.bg(fill))
            .text_color(rest.1)
            .hover(move |s| Chip::under_mouse(s, hover))
            .track_focus(&focus.handle)
            .on_click(move |_, _, cx| deck.read(cx).press(Press::Steer(act.clone())))
            .children(before)
            .child(div().min_w_0().truncate().child(label(said, 12.0, 16.0, 400.0)))
            .children(after)
            .children(ring)
    }
}

pub fn chips(parts: &Parts, window: &mut Window, cx: &mut App) -> Option<Div> {
    let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
    let bar = parts.deck.read(cx).bar();
    if !bar.is_smart {
        return None;
    }
    let (steering, has_filters) = (bar.steering.clone(), bar.preferences.filters_session);
    let taken = if bar.preferences.hides_steering { Vec::new() } else { taken(&steering, &words) };
    if taken.is_empty() && !has_filters {
        return None;
    }
    let under_mouse = (Some(Rgba { a: 0.7 * t.line.a, ..t.line }), t.ink);
    let heading = |key: &str| text(words.t(key), 12.0, 16.0, 400.0, t.ink_dim).flex_none().mr(tw(1.0));
    let mut line = div().flex_none().mb(tw(4.0)).mr(tw(4.0)).flex().flex_wrap().items_center().gap(tw(2.0));
    let count = taken.len();
    if count > 0 {
        line = line.child(heading("smartShuffle.steering"));
    }
    for (at, (said, act)) in taken.into_iter().enumerate() {
        let rest = (Some(t.accent_soft), t.ink);
        let chip =
            Chip { id: ("steered", at).into(), said, signs: [None, Some("close")], rest, hover: under_mouse, act };
        line = line.child(chip.draw(parts, window, cx));
    }
    if count > 1 {
        let clear = Chip {
            id: "steering-clear".into(),
            said: words.t("smartShuffle.clearSteering"),
            signs: [None; 2],
            rest: (None, t.ink_dim),
            hover: (None, t.ink),
            act: Steer::Clear,
        };
        line = line.child(clear.draw(parts, window, cx));
    }
    if has_filters {
        line = line.child(heading("smartShuffle.filters").ml(tw(2.0)));
        let filters = [
            (Filter::OnlyUnheard, "onlyUnheard", steering.only_unheard),
            (Filter::OnlyRanked, "onlyRanked", steering.only_ranked),
            (Filter::BoostNew, "boostNew", steering.boost_new),
        ];
        for (filter, key, is_on) in filters {
            let rest = if is_on { (Some(t.accent), t.on_accent) } else { (Some(t.surface_2), t.ink) };
            let chip = Chip {
                id: key.into(),
                said: words.t(&format!("smartShuffle.{key}")),
                signs: [is_on.then_some("check"), None],
                rest,
                hover: if is_on { rest } else { under_mouse },
                act: Steer::Filter(filter, !is_on),
            };
            line = line.child(chip.draw(parts, window, cx));
        }
    }
    Some(line)
}
