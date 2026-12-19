//! What the Search page says before a search (`SearchStartPlaceholder.tsx`) and when nothing is found
//! (`NoSearchResultsContainer.tsx`), each with searches to take up.

use gpui_kit::*;
use nemora_i18n::Options;

use super::SearchPage;
use crate::css::{css, tw};
use crate::layers::{Menu, MenuItem, Menus};
use crate::primitives::link::link;
use crate::primitives::{Button, icon, text};
use crate::search;
use crate::theme::Tokens;
use crate::words::Words;

/// The letters of a search its button shows.
const LETTERS: usize = 20;

/// Before anything is typed: the searches there were.
pub fn start(recent: &[String], window: &mut Window, cx: &mut Context<SearchPage>) -> Div {
    let page = blank("search", "searchPage.searchForAnythingInLibrary", cx).flex_1().pt(tw(0.0));
    if recent.is_empty() {
        return page.pb(tw(4.0));
    }
    let buttons = recent.iter().enumerate().map(|(at, query)| past(at, query, true, cx)).collect();
    let echo = cx.global::<Tokens>().echo;
    let view = cx.weak_entity();
    let forget = link(
        "forget-searches",
        text("Clear search history", 13.0, 19.5, 500.0, echo),
        move |_, cx| {
            let _ = view.update(cx, |page, cx| forget(None, page, cx));
        },
        window,
        cx,
    );
    page.child(shelf(buttons).mt(tw(7.0)).w(relative(0.9)).max_w(css(800.0))).child(div().mt(tw(4.0)).child(forget))
}

/// Nothing is found: what a shorter search would find.
pub fn nothing(suggestions: &[String], cx: &mut Context<SearchPage>) -> Div {
    let buttons: Vec<_> = suggestions.iter().enumerate().map(|(at, query)| past(at, query, false, cx)).collect();
    let page = blank("search_off", "searchPage.noResults", cx).mt(tw(16.0)).pb(tw(8.0));
    if buttons.is_empty() { page } else { page.child(shelf(buttons).mt(tw(5.0)).px(relative(0.15))) }
}

fn blank(sign: &'static str, said: &str, cx: &App) -> Div {
    let (t, words) = (cx.global::<Tokens>(), cx.global::<Words>());
    let sign = div()
        .flex_none()
        .size(tw(14.0))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(t.surface_2)
        .child(icon(sign, 28.0, false, t.ink_dim));
    let said = text(words.t(said), 15.0, 20.0, 600.0, t.ink).mt(tw(4.0));
    div().w_full().flex().flex_col().items_center().justify_center().child(sign).child(said)
}

fn shelf(buttons: Vec<Button>) -> Div {
    div().flex().flex_wrap().items_center().justify_center().gap_x(tw(2.0)).gap_y(tw(3.0)).children(buttons)
}

/// `RecentSearchResult.tsx`: a search to take up. One that was kept can be forgotten by its menu.
fn past(at: usize, query: &str, is_kept: bool, cx: &mut Context<SearchPage>) -> Button {
    let words = cx.global::<Words>();
    let mut shown: String = query.chars().take(LETTERS).collect();
    if shown.len() < query.len() {
        shown.push('…');
    }
    let tip = words.with("searchPage.recentSearchResultTooltipLabel", &Options::new().text("value", query));
    let query = query.to_owned();
    let button = Button::new(("past-search", at)).label(shown).icon("search").sides(16.0).echoing().tooltip(tip);
    let button = button.on_click(cx.listener({
        let query = query.clone();
        move |page, _, _, cx| page.search_for(query.clone(), cx)
    }));
    if !is_kept {
        return button;
    }
    let page = cx.weak_entity();
    button.on_menu(move |at, window, cx| {
        let (page, query) = (page.clone(), query.clone());
        let item = MenuItem::new("Remove from search history", move |_, cx| {
            let _ = page.update(cx, |page, cx| forget(Some(query.clone()), page, cx));
        });
        Menus::show(Menu::new().item(item.icon("delete")), at, window, cx);
    })
}

fn forget(query: Option<String>, page: &SearchPage, cx: &mut Context<SearchPage>) {
    let view = cx.weak_entity();
    search::forget(query, &page.parts, cx, move |cx| {
        let _ = view.update(cx, |page, cx| {
            page.is_stale = true;
            cx.notify();
        });
    });
}
