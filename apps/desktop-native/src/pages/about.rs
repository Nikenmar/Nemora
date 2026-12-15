//! `Biography.tsx` and the links to what the library does not have (`UnAvailableArtist.tsx`,
//! `UnAvailableTrack.tsx`): what the internet tells, under the songs of an artist and of an album.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_i18n::{Component, Options, Own, Piece};

use crate::css::{css, tw};
use crate::online_info::{About, Entry};
use crate::parts::Parts;
use crate::primitives::{Button, Rich, SectionTitle, text};
use crate::prompts::open_link;
use crate::theme::Tokens;
use crate::words::Words;

/// The card with what is written of `name`.
pub fn about(name: &str, about: &About, parts: &Parts, cx: &App) -> Div {
    let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
    let span = [Component { name: "span", own: Own::Nothing }];
    let pieces = words.catalog().trans("biography.aboutName", &Options::new(), Some(&span));
    let title: String =
        pieces.iter().map(|piece| if let Piece::Text(said) = piece { said.as_str() } else { name }).collect();
    let link = |url: &str, title: SharedString| {
        let (url, parts) = (url.to_owned(), parts.clone());
        move |window: &mut Window, cx: &mut App| open_link::open(&url, title.clone(), &parts, window, cx)
    };
    let mut said = Rich::new("about-text", 13.5, 20.0).plain(&about.text);
    if let Some(url) = &about.more {
        let title = words.with("common.readMoreAboutTitle", &Options::new().text("title", name));
        said = said.plain(" ").link(&words.t("biography.readMore"), link(url, title));
    }
    let tags = about.tags.iter().enumerate().fold(Rich::new("about-tags", 13.5, 20.0), |rich, (at, tag)| {
        let title = words.with("biography.goToTagInLastFm", &Options::new().text("name", &*tag.name));
        // The words of a tag stay on a line.
        let name = format!("#{}", tag.name.replace(' ', "\u{a0}"));
        let rich = if at > 0 { rich.plain("\u{2003}\u{200b}") } else { rich };
        rich.link(&name, link(&tag.url, title))
    });
    let shade = |down: f32, blur: f32, spread: f32| {
        let ink = Rgba { a: 0.1, ..t.shade };
        BoxShadow::new(px(0.0), css(down), ink.into()).blur_radius(css(blur) / 2.0).spread_radius(css(spread))
    };
    div()
        .flex_none()
        .m(tw(4.0))
        .p(tw(4.0))
        .rounded(css(8.0))
        .bg(t.surface_2)
        // Tailwind's `shadow-md`.
        .shadow(vec![shade(4.0, 6.0, -1.0), shade(2.0, 4.0, -2.0)])
        .child(text(title, 15.0, 20.0, 600.0, t.ink).whitespace_normal().mb(tw(2.0)))
        .when(!about.text.is_empty(), |card| card.child(said))
        .when(!about.tags.is_empty(), |card| card.child(div().mt(tw(4.0)).child(tags)))
}

/// Buttons that open the pages of what the library does not have, under their title.
pub fn elsewhere(
    id: &'static str,
    title: SharedString,
    entries: Vec<(SharedString, Entry)>,
    parts: &Parts,
    cx: &App,
) -> Div {
    let words = cx.global::<Words>();
    let buttons = entries.into_iter().enumerate().map(|(at, (label, entry))| {
        let title = words.with("artistInfoPage.viewInLastFm", &Options::new().text("name", &*entry.name));
        let parts = parts.clone();
        Button::new((id, at)).label(label).icon("open_in_new").tooltip(title.clone()).on_click(move |_, window, cx| {
            open_link::open(&entry.url, title.clone(), &parts, window, cx);
        })
    });
    div()
        .child(SectionTitle::new(title).light())
        .child(div().flex().flex_wrap().gap_x(tw(3.0)).gap_y(tw(2.0)).children(buttons))
}
