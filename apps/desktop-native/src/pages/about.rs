//! `Biography.tsx` and the links to what the library does not have (`UnAvailableArtist.tsx`,
//! `UnAvailableTrack.tsx`): what the internet tells, under the songs of an artist and of an album.

use gpui_kit::base::SelectableText;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::net::SpotifyArtistPage;
use nemora_app::net::spotify_page::site_name;
use nemora_i18n::{Component, Options, Own, Piece};

use crate::css::{css, css_line, tw};
use crate::online_info::{About, Entry};
use crate::parts::Parts;
use crate::primitives::link::link;
use crate::primitives::{Button, Rich, SectionTitle, Variant, text};
use crate::prompts::open_link;
use crate::theme::Tokens;
use crate::words::Words;

/// A text longer than this, in letters, shows its beginning until the rest is asked for.
const LONG: usize = 900;
/// The beginning ends with a paragraph when one ends between this and [`LONG`]'s two thirds.
const SHORT: usize = 250;

/// The card with what is written of `name`.
pub fn about(name: &str, about: &About, parts: &Parts, cx: &App) -> Div {
    let words = cx.global::<Words>();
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
    card(name, cx)
        .when(!about.text.is_empty(), |card| card.child(said))
        .when(!about.tags.is_empty(), |card| card.child(div().mt(tw(4.0)).child(tags)))
}

/// The card with what the artist's page on Spotify tells: its text, from its beginning only until
/// `is_whole` when it is long, and their pages elsewhere. None when it tells neither.
pub fn of_artist(
    name: &str,
    page: &SpotifyArtistPage,
    is_whole: bool,
    turn: impl Fn(&mut Window, &mut App) + 'static,
    parts: &Parts,
    window: &mut Window,
    cx: &mut App,
) -> Option<Div> {
    if page.about.is_none() && page.links.is_empty() {
        return None;
    }
    let said = page.about.as_ref().map(|whole| {
        let beginning = beginning(whole);
        let more = beginning.map(|_| {
            let key = if is_whole { "biography.showLess" } else { "biography.readMore" };
            let (words, echo) = (cx.global::<Words>().t(key), cx.global::<Tokens>().echo);
            let more = link("about-more", text(words, 13.5, 20.0, 500.0, echo), turn, window, cx);
            div().flex().mt(tw(1.0)).child(more)
        });
        let shown = match beginning.filter(|_| !is_whole) {
            Some(beginning) => format!("{beginning}\u{2026}"),
            None => whole.clone(),
        };
        // The words can be chosen and copied, as on the web, where `::selection` is `accent-soft`.
        let t = cx.global::<Tokens>();
        let shown = SelectableText::new("about-text", shown).selection_color(t.accent_soft.into());
        let shown = div()
            .debug_selector(|| "about-text".to_owned())
            .text_size(css(13.5))
            .line_height(css_line(20.0))
            .font_weight(FontWeight::NORMAL)
            .text_color(t.ink)
            .whitespace_normal()
            .child(shown);
        div().child(shown).children(more)
    });
    let links = page.links.iter().enumerate().map(|(at, url)| {
        let (site, url, parts) = (SharedString::from(site_name(url)), url.clone(), parts.clone());
        let title = SharedString::from(format!("{name} · {site}"));
        Button::new(("artist-link", at))
            .label(site)
            .icon("open_in_new")
            // The card is of the colour a button is filled with elsewhere.
            .variant(Variant::InkSoft)
            .tooltip(url.clone())
            .on_click(move |_, window, cx| open_link::open(&url, title.clone(), &parts, window, cx))
    });
    let links = div().flex().flex_wrap().gap_x(tw(3.0)).gap_y(tw(2.0)).children(links);
    let has_text = said.is_some();
    Some(
        card(name, cx)
            .children(said)
            .when(!page.links.is_empty(), |card| card.child(links.when(has_text, |links| links.mt(tw(4.0))))),
    )
}

/// The beginning of a long text: its first paragraphs, or as many words as fit. None of a short one.
fn beginning(text: &str) -> Option<&str> {
    let end = text.char_indices().nth(LONG)?.0;
    let fitting = &text[..text[..end].char_indices().nth(LONG * 2 / 3).map_or(end, |(at, _)| at)];
    let paragraph = fitting.rfind('\n').filter(|at| fitting[..*at].chars().count() >= SHORT);
    // Where no words are apart, as in Japanese, the letters themselves end it.
    let cut = paragraph.or_else(|| fitting.rfind(' ').filter(|at| *at > fitting.len() / 2)).unwrap_or(fitting.len());
    Some(fitting[..cut].trim_end_matches([' ', '\n', ',', '.']))
}

/// The card under its title, "About" whom.
fn card(name: &str, cx: &App) -> Div {
    let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
    let span = [Component { name: "span", own: Own::Nothing }];
    let pieces = words.catalog().trans("biography.aboutName", &Options::new(), Some(&span));
    let title: String =
        pieces.iter().map(|piece| if let Piece::Text(said) = piece { said.as_str() } else { name }).collect();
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
}

/// Buttons that open the pages of what the library does not have, under their title. `view` is the
/// string that says where they open.
pub fn elsewhere(
    id: &'static str,
    title: SharedString,
    view: &str,
    entries: Vec<(SharedString, Entry)>,
    parts: &Parts,
    cx: &App,
) -> Div {
    let words = cx.global::<Words>();
    let buttons = entries.into_iter().enumerate().map(|(at, (label, entry))| {
        let title = words.with(view, &Options::new().text("name", &*entry.name));
        let parts = parts.clone();
        Button::new((id, at)).label(label).icon("open_in_new").tooltip(title.clone()).on_click(move |_, window, cx| {
            open_link::open(&entry.url, title.clone(), &parts, window, cx);
        })
    });
    div()
        .child(SectionTitle::new(title).light())
        .child(div().flex().flex_wrap().gap_x(tw(3.0)).gap_y(tw(2.0)).children(buttons))
}

#[cfg(test)]
mod tests {
    use super::{LONG, beginning};

    #[test]
    fn a_long_text_shows_its_beginning() {
        assert_eq!(beginning("They sing."), None);
        assert_eq!(beginning(&"a".repeat(LONG)), None);
        // The paragraphs that fit, when they say enough.
        let (first, second) = ("They sing. ".repeat(30), "They play. ".repeat(100));
        assert_eq!(beginning(&format!("{first}\n\n{second}")), Some(first.trim_end_matches([' ', '.'])));
        // Else whole words.
        let cut = format!("Hi.\n\n{second}");
        let cut = beginning(&cut).unwrap();
        assert!(cut.ends_with("play") || cut.ends_with("They"), "{cut}");
        assert!(cut.chars().count() <= LONG * 2 / 3);
        // And letters where words are not apart.
        assert_eq!(beginning(&"\u{97f3}".repeat(2000)).unwrap().chars().count(), LONG * 2 / 3);
    }
}
