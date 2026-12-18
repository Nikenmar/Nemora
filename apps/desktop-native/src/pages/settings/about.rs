//! `AboutSettings.tsx`: the version, where Nemora comes from and what it stands on, how much there is in
//! the library, and what puts it back to how it was at first.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_core::time::now_ms;
use nemora_i18n::{Component, Options, Own, Piece};
use nemora_shell::shellops::open_log_file;

use super::Saved;
use crate::covers::Stock;
use crate::css::{css, tw};
use crate::layers::{Prompt, Prompts, Tip};
use crate::parts::Parts;
use crate::playlists::notice;
use crate::primitives::focus::{focus, outline};
use crate::primitives::{Button, Rich, icon, text};
use crate::prompts::release_notes::{self, VERSION};
use crate::prompts::{licences, open_link, privacy, shortcuts, start_over};
use crate::system::journal;
use crate::theme::Tokens;
use crate::words::{Words, short_count};

const HOME: &str = "https://github.com/Nikenmar/Nemora";
const ISSUES: &str = "https://github.com/Nikenmar/Nemora/issues";
const NEW_ISSUE: &str = "https://github.com/Nikenmar/Nemora/issues/new/choose";
const AUTHOR: &str = "https://github.com/Nikenmar";
const FORK: &str = "https://github.com/Nikenmar/Nora-CMRFork";
const NORA: &str = "https://github.com/Sandakan/Nora";
const NORA_AUTHOR: &str = "https://github.com/Sandakan";

const GITHUB: &[u8] = include_bytes!("../../../../desktop/src/renderer/src/assets/images/svg/github.svg");

/// The width of a comfortable line (`max-w-prose`, 65 characters of the body face).
const PROSE: f32 = 618.34;

/// The frame around the counts: 3 in the view, which Chromium cuts down to whole device pixels.
const FRAME: f32 = 2.6;

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let parts = saved.read(cx).parts().clone();
    let t = cx.global::<Tokens>().clone();
    div()
        .pl(tw(2.0))
        .child(head(&parts, &t, window, cx))
        .child(div().mb(tw(4.0)).flex().child(badge(&parts, &t, window, cx)))
        .child(lineage(&parts, cx))
        .child(actions(&parts, cx))
        .child(counts(saved, &t, cx))
        .child(resets(&parts, cx))
        .child(thanks(&parts, &t, cx))
}

/// The application's own mark, its version and the way to its pages.
fn head(parts: &Parts, t: &Tokens, window: &mut Window, cx: &mut App) -> Div {
    let words = cx.global::<Words>().clone();
    let mark = parts.covers.stock(Stock::Logo, css(48.0), window);
    let small = |words: SharedString| text(words, 14.0, 20.0, 300.0, t.ink);
    let age = release_notes::released_at().map(|at| {
        let ago = small(format!("({})", words.elapsed(at, now_ms())).into());
        div().id("about-age").relative().child(ago).child(Tip::new("about-age", words.released_on(at)))
    });
    let version = format!("v{VERSION}{}", if age.is_some() { " \u{2022}\u{a0}" } else { "" });
    let name = div()
        .ml(tw(4.0))
        .child(text("Nemora", 18.0, 28.0, 500.0, t.ink))
        .child(div().flex().child(small(version.into())).children(age));
    let website = div().h(tw(8.0)).pt(tw(1.0)).child(icon("language", 24.0, false, t.ink_dim)).into_any_element();
    let github = svg().data(GITHUB).w(css(24.0)).h(css(23.5)).text_color(t.ink).into_any_element();
    let pages = [
        page("about-website", website, words.t("settingsPage.noraWebsite"), HOME, parts, window, cx),
        page("about-github", github, words.t("settingsPage.noraGithubRepo"), HOME, parts, window, cx),
    ];
    div()
        .mb(tw(2.0))
        .flex()
        .items_center()
        .justify_between()
        .p(tw(2.0))
        .child(
            div()
                .flex()
                .items_center()
                .children(mark.map(|mark| img(mark).flex_none().size(css(48.0)).rounded(css(6.0))))
                .child(name),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(tw(6.0))
                .children(pages.map(|page| page.opacity(0.7).hover(|s| s.opacity(1.0)))),
        )
}

/// A picture that opens a page.
fn page(
    id: &'static str,
    picture: AnyElement,
    title: SharedString,
    url: &'static str,
    parts: &Parts,
    window: &mut Window,
    cx: &mut App,
) -> Stateful<Div> {
    let (focus, parts) = (focus(&id.into(), window, cx), parts.clone());
    let ring = focus.visible.then(|| outline(2.0, Some(4.0), 0.0, window, cx));
    let tip = Tip::new(id, title.clone());
    div()
        .id(id)
        .debug_selector(|| id.into())
        .relative()
        .cursor_pointer()
        .track_focus(&focus.handle)
        .on_click(move |_, window, cx| open_link::open(url, title.clone(), &parts, window, cx))
        .child(picture)
        .child(tip)
        .children(ring)
}

/// The way to the open issues, drawn as the badge it was in the view. That one was a picture of
/// img.shields.io, asked for each time the settings were opened; this one asks for nothing.
fn badge(parts: &Parts, t: &Tokens, window: &mut Window, cx: &mut App) -> Stateful<Div> {
    let half = |words: &'static str, fill: u32| {
        div()
            .h_full()
            .flex()
            .items_center()
            .px(css(6.0))
            .bg(rgb(fill))
            .child(text(words, 11.0, 14.0, 500.0, t.on_media))
    };
    let title = cx.global::<Words>().t("settingsPage.noraGithubIssues");
    let badge = div()
        .flex()
        .h(css(20.0))
        .rounded(css(3.0))
        .overflow_hidden()
        .child(half("issues", 0x555555))
        .child(half("GitHub", 0x4a9a10));
    page("about-issues", badge.into_any_element(), title, ISSUES, parts, window, cx)
}

/// What Nemora is, what it began as and its licence.
fn lineage(parts: &Parts, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let prose = |id| Rich::new(id, 14.0, 22.75);
    let begun = linked(
        prose("about-lineage").dim(),
        "settingsPage.basedOnNora",
        &[
            ("NoraLink", NORA, "settingsPage.noraRepo"),
            ("SandakanLink", NORA_AUTHOR, "settingsPage.sandakanProfile"),
            ("ForkLink", FORK, "settingsPage.cmrForkRepo"),
        ],
        parts,
        words,
    );
    let button = [Component { name: "Button", own: Own::Text }];
    let licence = words.catalog().trans("settingsPage.appLicenseNotice", &Options::new(), Some(&button)).iter().fold(
        Rich::new("about-licence", 14.0, 32.0).dim(),
        |rich, piece| match piece {
            Piece::Text(said) => rich.plain(said),
            piece => rich.action(&piece.words(), |window, cx| Prompts::show(licences::own(), window, cx)),
        },
    );
    div()
        .mb(tw(4.0))
        .flex()
        .flex_col()
        .gap(tw(3.0))
        .max_w(css(PROSE))
        .px(tw(2.0))
        .child(prose("about-what").plain(&built_natively(&words.t("settingsPage.noraDescription"))))
        .child(begun)
        .child(licence)
}

/// The words of the web build say that it is made with Tauri and React; this one is made with GPUI.
fn built_natively(words: &str) -> String {
    let parts = words.rfind("Tauri").zip(words.rfind("React")).filter(|(tauri, react)| tauri < react);
    let Some((tauri, react)) = parts else { return words.to_owned() };
    let (before, and) = (&words[..tauri], &words[tauri + "Tauri".len()..react]);
    let Some(rust) = before.rfind("Rust") else { return words.to_owned() };
    format!("{}{and}GPUI{}", &before[..rust + "Rust".len()], &words[react + "React".len()..])
}

/// The words of `key` with links in place of its components.
fn linked(rich: Rich, key: &str, links: &[(&'static str, &'static str, &str)], parts: &Parts, words: &Words) -> Rich {
    let own: Vec<Component> = links.iter().map(|(name, ..)| Component { name, own: Own::Text }).collect();
    words.catalog().trans(key, &Options::new(), Some(&own)).iter().fold(rich, |rich, piece| {
        let (said, name) = match piece {
            Piece::Component { name, .. } => (piece.words(), name.as_str()),
            piece => (piece.words(), ""),
        };
        let Some((_, url, title)) = links.iter().find(|(link, ..)| *link == name) else { return rich.plain(&said) };
        let (url, title, parts) = (*url, words.t(title), parts.clone());
        rich.link(&said, move |window, cx| open_link::open(url, title.clone(), &parts, window, cx))
    })
}

/// Buttons in the middle, in as many rows as they need.
fn row(buttons: impl IntoIterator<Item = Button>) -> Div {
    let buttons = buttons.into_iter().map(|button| div().mb(tw(4.0)).mr(tw(4.0)).child(button));
    div().flex().flex_wrap().items_center().justify_center().children(buttons)
}

fn button(id: &'static str, icon: &'static str, label: &str, cx: &App) -> Button {
    Button::new(id).icon(icon).label(cx.global::<Words>().t(label))
}

/// Opens the dialog that `prompt` makes.
fn opens(prompt: impl Fn(&mut App) -> Prompt + 'static) -> impl Fn(&ClickEvent, &mut Window, &mut App) + 'static {
    move |_, window, cx| {
        let prompt = prompt(cx);
        Prompts::show(prompt, window, cx);
    }
}

fn actions(parts: &Parts, cx: &App) -> Div {
    let (of_log, of_library) = (parts.clone(), parts.clone());
    let open_log = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        let logs = journal::folder().ok_or_else(|| "LOCALAPPDATA is not set".to_owned());
        if let Err(error) = open_log_file(logs, "Nemora") {
            of_log.tell(notice("openLogFile", error).icon("error"), cx);
        }
    };
    let rescan = move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
        if let Some(live) = of_library.live(cx) {
            live.rescan();
        }
    };
    row([
        button("about-notes", "new_releases", "settingsPage.releaseNotes", cx)
            .on_click(opens(|_| release_notes::prompt())),
        button("about-privacy", "shield", "privacySettings.button", cx).on_click(opens(|_| privacy::prompt())),
        button("about-licences", "receipt_long", "settingsPage.openSourceLicenses", cx)
            .on_click(opens(licences::open_source)),
        button("about-log", "description", "settingsPage.openLogFile", cx).on_click(open_log),
        button("about-resync", "sync", "settingsPage.resyncLibrary", cx).on_click(rescan),
        button("about-shortcuts", "trail_length_short", "settingsPage.appShortcuts", cx)
            .on_click(opens(|_| shortcuts::prompt())),
    ])
    .mt(tw(12.0))
    .px(tw(8.0))
}

/// How much there is in the library.
fn counts(saved: &Entity<Saved>, t: &Tokens, cx: &App) -> Div {
    let (words, counted) = (cx.global::<Words>(), saved.read(cx).counts);
    let of = |count: Option<usize>, key: &str, is_first: bool| {
        let number = count.map_or_else(|| "\u{2014}".into(), |count| short_count(count as i64));
        let name = words.count(key, count.unwrap_or_default()).to_lowercase();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .items_center()
            .py(tw(4.0))
            .when(!is_first, |cell| cell.border_l(css(FRAME)).border_color(t.surface_2))
            .child(text(number, 15.0, 20.0, 600.0, t.ink))
            .child(text(name, 18.0, 28.0, 400.0, t.ink).opacity(0.75))
    };
    div()
        .mx_auto()
        .my(tw(8.0))
        .w_full()
        .max_w(css(896.0))
        .flex()
        .rounded(css(8.0))
        .border(css(FRAME))
        .border_color(t.surface_2)
        .child(of(counted.map(|all| all.songs), "common.song", true))
        .child(of(counted.map(|all| all.artists), "common.artist", false))
        .child(of(counted.map(|all| all.albums), "common.album", false))
        .child(of(counted.map(|all| all.playlists), "common.playlist", false))
        .child(of(counted.map(|all| all.genres), "common.genre", false))
}

fn resets(parts: &Parts, cx: &App) -> Div {
    let [of_reset, of_settings, of_history] = [(); 3].map(|()| parts.clone());
    row([
        button("about-reset", "auto_mode", "settingsPage.resetApp", cx)
            .on_click(opens(move |_| start_over::reset(&of_reset))),
        button("about-clear", "delete", "settingsPage.clearOptionalData", cx)
            .on_click(opens(move |_| start_over::clear_settings(&of_settings))),
        button("about-history", "clear", "settingsPage.clearHistory", cx)
            .on_click(move |_, window, cx| start_over::clear_history(&of_history, window, cx)),
    ])
    .mb(tw(4.0))
}

/// Where to write about it, who makes it and how it came to be.
fn thanks(parts: &Parts, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let light = |id| Rich::new(id, 14.0, 20.0).light();
    let contact = [("Hyperlink", NEW_ISSUE, "settingsPage.createIssueOnNoraGithubRepo")];
    let contact = linked(light("about-contact"), "settingsPage.contact", &contact, parts, words);
    let names = ["span", "Hyperlink"].map(|name| Component { name, own: Own::Text });
    let made = words.catalog().trans("settingsPage.loveNora", &Options::new(), Some(&names));
    let made = made.iter().map(|piece| match piece {
        // As a sign of the text in its colour, not as the picture the system has for it.
        Piece::Component { name, .. } if name == "span" => {
            text(piece.words(), 14.0, 20.0, 300.0, t.danger).font_family("Segoe UI Symbol").into_any_element()
        }
        Piece::Component { .. } => {
            let (title, parts) = (words.t("settingsPage.sandakanGithubProfile"), parts.clone());
            let open = move |window: &mut Window, cx: &mut App| {
                open_link::open(AUTHOR, title.clone(), &parts, window, cx);
            };
            light("about-author").link(&piece.words(), open).into_any_element()
        }
        // The spaces at the ends of a piece would go with the line's.
        piece => text(piece.words().replace(' ', "\u{a0}"), 14.0, 20.0, 300.0, t.ink).into_any_element(),
    });
    let note = text(words.t("settingsPage.originsNote"), 12.0, 19.5, 300.0, t.ink)
        .whitespace_normal()
        .max_w(css(PROSE * 12.0 / 14.0))
        .opacity(0.8);
    let origins = div()
        .mt(tw(6.0))
        .pt(tw(4.0))
        .border_t(css(1.0))
        .border_color(t.surface_2)
        .child(text(words.t("settingsPage.origins"), 12.0, 16.0, 500.0, t.ink_dim).mb(tw(1.0)))
        .child(note);
    div().mt(tw(4.0)).child(contact).child(div().mt(tw(6.0)).flex().flex_wrap().children(made)).child(origins)
}

#[cfg(test)]
mod tests {
    use nemora_i18n::intl::languages;

    use super::built_natively;
    use crate::words::Words;

    #[test]
    fn every_language_says_what_this_build_is_made_with() {
        let words = |language: &str| Words::saved(Some(language)).t("settingsPage.noraDescription");
        assert!(built_natively(&words("en")).ends_with("Built with Rust and GPUI."));
        assert!(built_natively(&words("ru")).ends_with("Сделано на Rust и GPUI."));
        for language in languages() {
            let said = built_natively(&words(language));
            assert!(said.contains("GPUI") && !said.contains("Tauri") && !said.contains("React"), "{language}: {said}");
        }
    }
}
