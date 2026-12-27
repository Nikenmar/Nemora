//! Nemora Cloud Sync: signing in, the repository, a look before the first sync, and then how it goes.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::cloud::github::Repository;
use nemora_app::cloud::{Counts, Doing, Member, Order, Past, Problem, Seen, Stage, Status, named};
use nemora_i18n::Options;

use super::cloud_bin::List;
use super::cloud_music::{Lists, music};
use super::storage::size_words;
use super::{Saved, placed};
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, Size, Variant, busy, icon, text};
use crate::prompts::open_link;
use crate::shelf::Changed;
use crate::theme::Tokens;
use crate::words::Words;

/// How many of the latest syncs are shown.
const SHOWN: usize = 6;

pub struct Cloud {
    pub(super) parts: Parts,
    /// What the music can be chosen by.
    pub(super) lists: Lists,
    /// Whose songs are shown by name.
    pub(super) open_list: Option<List>,
    pub(super) _reading: Task<()>,
}

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let saved = saved.clone();
    let cloud = window.use_keyed_state("cloud", cx, move |_, cx| Cloud::new(saved.read(cx).parts().clone(), cx));
    div().child(cloud)
}

impl Cloud {
    fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Words>(|_, cx| cx.notify()).detach();
        cx.observe(&parts.cloud, |_, _, cx| cx.notify()).detach();
        cx.subscribe(&parts.shelf, |cloud, _, Changed(batch), cx| {
            if batch.playlists_catalog || batch.playlists_general || batch.music_folders {
                cloud.read_lists(cx);
            }
        })
        .detach();
        let mut cloud = Self { parts, lists: Lists::default(), open_list: None, _reading: Task::ready(()) };
        cloud.read_lists(cx);
        cloud
    }

    /// A button that asks the service for something.
    pub(super) fn ask(&self, id: &'static str, words: &str, order: Order, cx: &App) -> Button {
        let cloud = self.parts.cloud.clone();
        Button::new(id)
            .label(cx.global::<Words>().t(words))
            .size(Size::Small)
            .on_click(move |_, _, cx| cloud.update(cx, |cloud, cx| cloud.order(order.clone(), cx)))
    }

    /// A button that opens a page of GitHub.
    fn open(&self, id: &'static str, words: &str, url: &str, cx: &App) -> Button {
        let (parts, url, title) = (self.parts.clone(), url.to_owned(), cx.global::<Words>().t(words));
        Button::new(id)
            .label(title.clone())
            .icon("open_in_new")
            .size(Size::Small)
            .on_click(move |_, window, cx| open_link::open(&url, title.clone(), &parts, window, cx))
    }

    fn cancel(&self, cx: &App) -> Button {
        self.ask("cloud-cancel", "common.cancel", Order::Cancel, cx).variant(Variant::Ghost)
    }

    fn off(&self, status: Option<&Status>, t: &Tokens, cx: &App) -> Div {
        let is_possible = status.is_some_and(|status| status.is_possible);
        let is_asking = status.is_some_and(|status| status.doing.is_some());
        let sign_in = self.ask("cloud-sign-in", "cloudSync.signIn", Order::SignIn, cx);
        let sign_in = sign_in.icon("login").variant(Variant::Primary).disabled(!is_possible).pending(is_asking);
        let why_not = status.filter(|status| !status.is_possible).map(|_| said("cloudSync.notHere", t, cx));
        div().child(row().child(sign_in)).children(why_not.map(|words| words.mt(tw(2.0))))
    }

    fn code(&self, code: &str, page: &str, t: &Tokens, cx: &App) -> Div {
        let shown = text(code.to_owned(), 28.0, 36.0, 600.0, t.ink).font_family("Consolas");
        let open = {
            let (parts, code, page) = (self.parts.clone(), code.to_owned(), page.to_owned());
            let title = cx.global::<Words>().t("cloudSync.openGitHub");
            Button::new("cloud-open-github")
                .label(title.clone())
                .icon("open_in_new")
                .size(Size::Small)
                .variant(Variant::Primary)
                .on_click(move |_, window, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                    open_link::open(&page, title.clone(), &parts, window, cx);
                })
        };
        div()
            .child(said("cloudSync.codeHint", t, cx))
            .child(div().my(tw(4.0)).flex().child(shown))
            .child(row().child(open).child(self.cancel(cx)))
    }

    /// `pages`: where a repository is made and where access is given.
    fn choosing(&self, found: &[Repository], pages: (&str, &str), t: &Tokens, cx: &App) -> Div {
        let links = row()
            .mt(tw(3.0))
            .child(self.open("cloud-new-repository", "cloudSync.make", pages.0, cx))
            .child(self.open("cloud-give-access", "cloudSync.giveAccess", pages.1, cx))
            .child(self.cancel(cx));
        let list = (!found.is_empty()).then(|| {
            let rows = found.iter().map(|repository| self.repository(repository, t, cx));
            div()
                .mb(tw(4.0))
                .child(title("cloudSync.chooseHint", t, cx).mb(tw(2.0)))
                .child(div().flex().flex_col().gap(tw(1.0)).children(rows))
        });
        div().children(list).child(said("cloudSync.makeHint", t, cx)).child(links)
    }

    fn repository(&self, repository: &Repository, t: &Tokens, cx: &App) -> Stateful<Div> {
        let (cloud, name, hover) = (self.parts.cloud.clone(), repository.name.clone(), t.surface_2);
        let (sign, ink) = if repository.is_private { ("lock", t.ink) } else { ("visibility", t.ink_dim) };
        let row = div()
            .id(SharedString::from(format!("repository-{name}")))
            .flex()
            .items_center()
            .gap(tw(3.0))
            .rounded(css(8.0))
            .px(tw(2.0))
            .py(tw(1.5))
            .child(icon(sign, 18.0, false, t.ink_dim))
            .child(cut(text(name.clone(), 13.5, 18.0, 400.0, ink)));
        if !repository.is_private {
            return row.child(said("cloudSync.isPublic", t, cx));
        }
        row.cursor_pointer().hover(move |s| s.bg(hover)).on_click(move |_, _, cx| {
            cloud.update(cx, |cloud, cx| cloud.order(Order::Choose(name.clone()), cx));
        })
    }

    fn meeting(&self, seen: Option<&Seen>, status: &Status, t: &Tokens, cx: &App) -> Div {
        let name = status.repository.as_ref().map(|repository| heading(repository.name.clone(), t).mb(tw(2.0)));
        let section = div().children(name);
        let Some(seen) = seen else {
            if status.doing.is_some() {
                return section.child(at_work("cloudSync.looking", t, cx));
            }
            let again = self.ask("cloud-again", "cloudSync.again", Order::Again, cx).icon("refresh");
            return section.child(row().child(again).child(self.cancel(cx)));
        };
        let who = match seen.is_empty {
            true => said("cloudSync.isEmpty", t, cx),
            false => members(&seen.devices, t, cx),
        };
        let join = self.ask("cloud-join", "cloudSync.join", Order::Join, cx).icon("sync").variant(Variant::Primary);
        section
            .child(who)
            .child(come_and_gone(&seen.came, &seen.went, t, cx).my(tw(3.0)))
            .child(said("cloudSync.joinHint", t, cx).mb(tw(3.0)))
            .child(row().child(join.pending(status.doing.is_some())).child(self.cancel(cx)))
    }

    fn on(&self, status: &Status, t: &Tokens, cx: &Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let state = match (status.doing, &status.problem, status.synced_at) {
            (Some(Doing::Looking), ..) => at_work("cloudSync.looking", t, cx),
            (Some(_), ..) => at_work("cloudSync.syncing", t, cx),
            (None, None, Some(at)) => {
                let when = Options::new().text("when", words.moment(at));
                let words = words.with("cloudSync.lastSync", &when);
                row().child(icon("check_circle", 18.0, false, t.echo)).child(text(words, 13.5, 18.0, 400.0, t.ink))
            }
            (None, Some(problem), _) => wrong(problem, t, cx),
            (None, None, None) => div(),
        };
        let is_busy = status.doing.is_some();
        let first = match status.problem == Some(Problem::SignIn) {
            true => self.ask("cloud-sign-in", "cloudSync.signIn", Order::SignIn, cx).icon("login"),
            false => self.ask("cloud-sync", "cloudSync.sync", Order::Sync, cx).icon("sync"),
        };
        let buttons = row()
            .mt(tw(3.0))
            .child(first.variant(Variant::Primary).disabled(is_busy))
            .child(self.ask("cloud-look", "cloudSync.look", Order::Look, cx).disabled(is_busy));
        let seen = status.seen.as_ref().map(|seen| match seen.came.is_empty() && seen.went.is_empty() {
            true => said("cloudSync.isSame", t, cx),
            false => come_and_gone(&seen.came, &seen.went, t, cx),
        });
        let journal = (!status.past.is_empty()).then(|| {
            let rows = status.past.iter().take(SHOWN).map(|past| one_sync(past, t, cx));
            div()
                .mt(tw(5.0))
                .child(title("cloudSync.journal", t, cx).mb(tw(2.0)))
                .child(div().flex().flex_col().gap(tw(2.0)).children(rows))
        });
        div()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(tw(4.0))
                    .child(state.min_w_0())
                    .children(self.page_of(status).map(|page| div().flex_none().child(page))),
            )
            .child(buttons)
            .children(seen.map(|words| words.mt(tw(3.0))))
            .child(self.automatic(status, t, cx).mt(tw(5.0)))
            .child(music(self, status, t, cx).mt(tw(5.0)))
            .child(members(&status.devices, t, cx).mt(tw(5.0)))
            .children(journal)
            .child(self.leave(is_busy, t, cx).mt(tw(5.0)))
    }

    /// The repository, which opens on GitHub.
    fn page_of(&self, status: &Status) -> Option<Button> {
        let repository = status.repository.as_ref()?;
        let (parts, title) = (self.parts.clone(), SharedString::from(repository.name.clone()));
        let url = repository.url.trim_end_matches(".git").to_owned();
        let button = Button::new("cloud-repository").label(title.clone()).icon("open_in_new").size(Size::Small);
        Some(
            button
                .variant(Variant::Ghost)
                .on_click(move |_, window, cx| open_link::open(&url, title.clone(), &parts, window, cx)),
        )
    }

    fn automatic(&self, status: &Status, t: &Tokens, cx: &App) -> Div {
        let cloud = self.parts.cloud.clone();
        let turn = Checkbox::new("cloud-automatic", status.is_automatic)
            .label(cx.global::<Words>().t("cloudSync.automatic"))
            .on_change(move |is_on, _, cx| {
                let order = Order::SetAutomatic(*is_on);
                cloud.update(cx, |cloud, cx| cloud.order(order, cx));
            });
        div().child(said("cloudSync.automaticHint", t, cx)).child(placed(turn))
    }

    fn leave(&self, is_busy: bool, t: &Tokens, cx: &App) -> Div {
        let leave = self.ask("cloud-leave", "cloudSync.leave", Order::Leave, cx).variant(Variant::Outline);
        row().child(leave.disabled(is_busy)).child(said("cloudSync.leaveHint", t, cx))
    }
}

impl Render for Cloud {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let status = self.parts.cloud.read(cx).status().cloned();
        let page = div().pb(tw(3.0)).child(said("cloudSync.intro", &t, cx).mb(tw(4.0)));
        let Some(status) = &status else { return page.child(self.off(None, &t, cx)) };
        let stage = match &status.stage {
            Stage::Off => self.off(Some(status), &t, cx),
            Stage::Code { code, page } => self.code(code, page, &t, cx),
            // Not "make a repository" to someone who may have one: it is being asked.
            Stage::Choosing { .. } if status.doing.is_some() => at_work("cloudSync.looking", &t, cx),
            Stage::Choosing { repositories, new_repository, give_access } => {
                self.choosing(repositories, (new_repository, give_access), &t, cx)
            }
            Stage::Meeting { seen } => self.meeting(seen.as_ref(), status, &t, cx),
            Stage::On => return page.child(self.on(status, &t, cx)),
        };
        page.children(status.problem.as_ref().map(|problem| wrong(problem, &t, cx).mb(tw(4.0)))).child(stage)
    }
}

pub(super) fn row() -> Div {
    div().flex().flex_wrap().items_center().gap(tw(2.0))
}

/// Grey words that take as many lines as they need.
pub(super) fn small(words: impl Into<SharedString>, t: &Tokens) -> Div {
    text(words, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal()
}

pub(super) fn said(key: &str, t: &Tokens, cx: &App) -> Div {
    small(cx.global::<Words>().t(key), t)
}

fn heading(words: impl Into<SharedString>, t: &Tokens) -> Div {
    text(words, 13.5, 18.0, 500.0, t.ink)
}

pub(super) fn title(key: &str, t: &Tokens, cx: &App) -> Div {
    heading(cx.global::<Words>().t(key), t)
}

fn at_work(key: &str, t: &Tokens, cx: &App) -> Div {
    let words = text(cx.global::<Words>().t(key), 13.5, 18.0, 400.0, t.ink);
    row().child(busy("cloud-at-work", 18.0, t.ink_dim)).child(words)
}

/// What went wrong, and what GitHub said to it.
pub(super) fn wrong(problem: &Problem, t: &Tokens, cx: &App) -> Div {
    let (words, key) = (cx.global::<Words>(), format!("cloudSync.problem.{}", problem.key()));
    let words = match problem {
        Problem::NoRoom(bytes) => words.with(&key, &Options::new().text("size", size_words(*bytes as f64, words))),
        _ => words.t(&key),
    };
    let words = text(words, 13.5, 18.0, 400.0, t.ink).whitespace_normal();
    let detail = problem.said().map(|said| small(said.to_owned(), t));
    div()
        .flex()
        .gap(tw(2.0))
        .child(icon("error", 18.0, false, t.danger))
        .child(div().flex_1().min_w_0().child(words).children(detail))
}

fn members(devices: &[Member], t: &Tokens, cx: &App) -> Div {
    let one = |device: &Member| {
        let kind = if device.kind == "phone" { "smartphone" } else { "computer" };
        row()
            .child(icon(kind, 18.0, false, t.ink_dim))
            .child(cut(text(device.name.clone(), 13.5, 18.0, 400.0, t.ink)))
            .child(small(cx.global::<Words>().moment(device.last), t))
    };
    let list = match devices.is_empty() {
        true => said("cloudSync.noDevices", t, cx),
        false => div().flex().flex_col().gap(tw(1.0)).children(devices.iter().map(one)),
    };
    div().child(title("cloudSync.devices", t, cx).mb(tw(2.0))).child(list)
}

/// "Listens 12 · Songs 3", or "nothing".
fn counted(counts: &Counts, words: &Words) -> String {
    let part =
        |(name, count)| format!("{} {}", words.t(&format!("cloudSync.kinds.{name}")), words.number(count as f64));
    let parts: Vec<String> = named(counts).into_iter().map(part).collect();
    if parts.is_empty() { words.t("cloudSync.nothing").to_string() } else { parts.join(" · ") }
}

/// Words after an arrow down for what comes, up for what goes.
fn with_arrow(sign: &'static str, words: String, t: &Tokens) -> Div {
    div().flex().gap(tw(2.0)).child(icon(sign, 16.0, false, t.ink_dim)).child(small(words, t).flex_1().min_w_0())
}

fn come_and_gone(came: &Counts, went: &Counts, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let line = |key: &str, counts| format!("{}: {}", words.t(key), counted(counts, words));
    div()
        .flex()
        .flex_col()
        .gap(tw(1.0))
        .child(with_arrow("arrow_downward", line("cloudSync.willCome", came), t))
        .child(with_arrow("arrow_upward", line("cloudSync.willGo", went), t))
}

/// A line of the journal: when, what came and what went.
fn one_sync(past: &Past, t: &Tokens, cx: &App) -> Div {
    let words = cx.global::<Words>();
    let half = |sign, counts: &Counts| (!counts.is_empty()).then(|| with_arrow(sign, counted(counts, words), t));
    let is_quiet = past.came.is_empty() && past.went.is_empty();
    let merged = (!past.merged.is_empty()).then(|| {
        let names = Options::new().text("names", past.merged.join(", "));
        small(words.with("cloudSync.merged", &names), t)
    });
    let what = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(tw(0.5))
        .when(is_quiet, |lines| lines.child(said("cloudSync.isSame", t, cx)))
        .children(half("arrow_downward", &past.came))
        .children(half("arrow_upward", &past.went))
        .children(merged);
    div().flex().gap(tw(3.0)).child(small(words.moment(past.at), t).flex_none().w(css(144.0))).child(what)
}
