//! `AgentsSettings.tsx`: what AI agents may do through nemora-mcp, the setup of those found here and
//! what they did. The shell holds them to the level; an agent cannot raise it.

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::notices::Notice;
use nemora_i18n::Options;
use nemora_shell::agent::{self, AgentSettings, LogEntry};
use nemora_shell::agent_setup::{self, AgentTarget, SetupDone};
use nemora_shell::native::Native;
use nemora_shell::{Host, app};

use super::Saved;
use crate::css::{css, tw};
use crate::parts::Parts;
use crate::primitives::link::cut;
use crate::primitives::scrollbar::{ROOM, scrollbar};
use crate::primitives::{Button, Segmented, Size, icon, text};
use crate::theme::Tokens;
use crate::words::Words;
use crate::{shelf, shell};

/// What agents can be let do, from nothing to everything.
const LEVELS: [&str; 4] = ["off", "read", "control", "full"];
/// The level until the user chose one, and the place of a level that is not known.
const USUAL: usize = 2;
/// How many of the latest changes are shown.
const SHOWN: usize = 50;
/// How many of them the list shows at once.
const UNSCROLLED: usize = 13;

/// Whom a level is for.
#[derive(Clone, Copy)]
enum Who {
    Agents,
    /// The user's voice launcher, which has a level of its own.
    Reever,
}

/// What the section shows of the profile and of the agents found here.
struct Found {
    settings: AgentSettings,
    targets: Vec<AgentTarget>,
}

pub struct Agents {
    parts: Parts,
    found: Option<Found>,
    /// An agent is being set up.
    is_busy: bool,
    log: ScrollHandle,
    _reading: Task<()>,
}

pub fn body(saved: &Entity<Saved>, window: &mut Window, cx: &mut App) -> Div {
    let saved = saved.clone();
    let agents = window.use_keyed_state("agents", cx, move |_, cx| Agents::new(saved.read(cx).parts().clone(), cx));
    div().child(agents)
}

impl Agents {
    fn new(parts: Parts, cx: &mut Context<Self>) -> Self {
        cx.observe_global::<Words>(|_, cx| cx.notify()).detach();
        let mut view = Self { parts, found: None, is_busy: false, log: ScrollHandle::new(), _reading: Task::ready(()) };
        view.load(cx);
        view
    }

    fn load(&mut self, cx: &mut Context<Self>) {
        let read = |reader: &shelf::Reader| {
            let settings = reader.db(|db| Ok(agent::settings_of(db)))??;
            Ok(Found { settings, targets: agent_setup::agent_targets()? })
        };
        let shelf = self.parts.shelf.clone();
        self._reading = shelf::ask(self, &shelf, cx, read, |view, found, cx| {
            match found {
                Ok(found) => view.found = Some(found),
                Err(error) => log::warn!("what agents may do: {error}"),
            }
            cx.notify();
        });
    }

    /// Does `act` in the shell and shows what came of it.
    fn act(&self, cx: &mut Context<Self>, act: impl FnOnce(&app::App) -> Result<(), String> + Send + 'static) {
        let view = cx.weak_entity();
        self.parts.work(
            "agents",
            cx,
            move |host| act(host.app()),
            move |done, parts, cx| {
                if let Err(error) = done {
                    parts.tell(said(error, "error"), cx);
                }
                let _ = view.update(cx, |view, cx| view.load(cx));
            },
        );
    }

    fn allow(&mut self, who: Who, level: usize, cx: &mut Context<Self>) {
        let level = LEVELS[level].to_owned();
        if let Some(found) = &mut self.found {
            match who {
                Who::Agents => found.settings.access.clone_from(&level),
                Who::Reever => found.settings.reever = Some(level.clone()),
            }
            cx.notify();
        }
        self.act(cx, move |app| match who {
            Who::Agents => agent::agent_set_access(app, level),
            Who::Reever => agent::agent_set_reever_access(app, level),
        });
    }

    fn set_up(&mut self, target: &AgentTarget, cx: &mut Context<Self>) {
        let Some(mcp) = self.found.as_ref().and_then(|found| found.settings.mcp_path.clone()) else { return };
        self.is_busy = true;
        cx.notify();
        let (id, name, view) = (target.id.clone(), target.name.clone(), cx.weak_entity());
        let set_up = move |_: &Native| agent_setup::setup(&id, &mcp);
        self.parts.work("the setup of an agent", cx, set_up, move |done, parts, cx| {
            let notice = match done {
                Ok(done) => said(told(&name, &done, cx.global::<Words>()), "smart_toy"),
                Err(error) => said(error, "error"),
            };
            parts.tell(notice, cx);
            let _ = view.update(cx, |view, cx| {
                view.is_busy = false;
                view.load(cx);
                cx.notify();
            });
        });
    }

    fn levels(&self, who: Who, level: usize, cx: &Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let id = match who {
            Who::Agents => "agent-level",
            Who::Reever => "reever-level",
        };
        let choices = LEVELS.map(|level| words.t(&format!("agentsSettings.level.{level}")));
        let pick = cx.listener(move |view, level: &usize, _, cx| view.allow(who, *level, cx));
        let choice = Segmented::new(id, choices, level).on_pick(move |level, window, cx| pick(&level, window, cx));
        div().flex().child(choice)
    }

    fn access(&self, settings: &AgentSettings, t: &Tokens, cx: &Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let place = |level: &str| LEVELS.iter().position(|known| *known == level).unwrap_or(USUAL);
        let level = place(&settings.access);
        let reever = settings.reever.as_deref().map(|level| {
            div()
                .mt(tw(4.0))
                .child(title(words.t("agentsSettings.reeverTitle"), t).mb(tw(1.0)))
                .child(small(words.t("agentsSettings.reeverHint"), t).mb(tw(2.0)))
                .child(self.levels(Who::Reever, place(level), cx))
        });
        div()
            .mb(tw(5.0))
            .child(title(words.t("agentsSettings.accessTitle"), t).mb(tw(2.0)))
            .child(self.levels(Who::Agents, level, cx))
            .child(small(words.t(&format!("agentsSettings.levelHint.{}", LEVELS[level])), t).mt(tw(2.0)))
            .children(reever)
    }

    fn connect(&self, found: &Found, t: &Tokens, cx: &Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let section = div().mb(tw(5.0)).child(title(words.t("agentsSettings.connectTitle"), t).mb(tw(2.0)));
        let Some(mcp) = &found.settings.mcp_path else {
            return section.child(small(words.t("agentsSettings.noServer"), t));
        };
        let command: SharedString = format!("\"{mcp}\"").into();
        let copy = {
            let (command, parts) = (command.to_string(), self.parts.clone());
            move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                parts.tell(said(cx.global::<Words>().t("agentsSettings.copied"), "smart_toy"), cx);
            }
        };
        let shown = div()
            .min_w_0()
            .flex_1()
            .rounded(css(8.0))
            .bg(t.surface_2)
            .px(tw(3.0))
            .py(tw(2.0))
            .child(cut(text(command, 12.0, 16.0, 400.0, t.ink).font_family("Consolas")));
        let copy = Button::new("copy-agent-command")
            .label(words.t("agentsSettings.copy"))
            .icon("content_copy")
            .size(Size::Small)
            .on_click(copy);
        section
            .child(small(words.t("agentsSettings.connectHint"), t).mb(tw(2.0)))
            .child(div().mb(tw(3.0)).flex().items_center().gap(tw(2.0)).child(shown).child(copy))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(tw(1.5))
                    .children(found.targets.iter().map(|target| self.target(target, t, cx))),
            )
            .child(small(words.t("agentsSettings.setupHint"), t).mt(tw(2.0)))
    }

    fn target(&self, target: &AgentTarget, t: &Tokens, cx: &Context<Self>) -> Stateful<Div> {
        let words = cx.global::<Words>();
        let hover = t.surface_2;
        let state = match target.configured {
            true => div()
                .flex()
                .items_center()
                .gap(tw(1.0))
                .child(icon("check_circle", 18.0, false, t.echo))
                .child(small(words.t("agentsSettings.configured"), t))
                .into_any_element(),
            false => {
                let set_up = target.clone();
                let key = if target.detected { "agentsSettings.setUp" } else { "agentsSettings.setUpAnyway" };
                Button::new(SharedString::from(format!("set-up-{}", target.id)))
                    .label(words.t(key))
                    .icon("add_link")
                    .size(Size::Small)
                    .disabled(self.is_busy)
                    .on_click(cx.listener(move |view, _, _, cx| view.set_up(&set_up, cx)))
                    .into_any_element()
            }
        };
        div()
            .id(SharedString::from(target.id.clone()))
            .flex()
            .items_center()
            .gap(tw(3.0))
            .rounded(css(8.0))
            .px(tw(2.0))
            .py(tw(1.5))
            .hover(move |s| s.bg(hover))
            .child(
                div().min_w_0().flex_1().child(text(target.name.clone(), 13.5, 18.0, 400.0, t.ink)).child(cut(text(
                    target.place.clone(),
                    12.0,
                    16.0,
                    400.0,
                    t.ink_dim,
                ))),
            )
            .child(div().flex_none().child(state))
    }

    fn history(&self, log: &[LogEntry], t: &Tokens, is_small: bool, cx: &Context<Self>) -> Div {
        let words = cx.global::<Words>();
        let clear = (!log.is_empty()).then(|| {
            Button::new("clear-agent-log")
                .label(words.t("agentsSettings.clearLog"))
                .icon("delete_sweep")
                .size(Size::Small)
                .on_click(cx.listener(|view, _, _, cx| view.act(cx, agent::agent_log_clear)))
        });
        let head = div()
            .mb(tw(2.0))
            .flex()
            .items_center()
            .justify_between()
            .gap(tw(2.0))
            .child(title(words.t("agentsSettings.logTitle"), t))
            .children(clear);
        let list = match log.is_empty() {
            true => small(words.t("agentsSettings.noLog"), t),
            false => {
                let rows = log.iter().take(SHOWN).map(|entry| did(entry, t, is_small, words));
                let rows = div()
                    .id("agent-log")
                    .flex()
                    .flex_col()
                    .gap(tw(1.0))
                    .max_h(tw(64.0))
                    .overflow_y_scroll()
                    .track_scroll(&self.log)
                    .when(log.len() > UNSCROLLED, |rows| rows.pr(px(ROOM)))
                    .children(rows);
                div().relative().child(rows).child(scrollbar("agent-log-scrollbar", &self.log, cx))
            }
        };
        div().child(head).child(list)
    }
}

impl Render for Agents {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let intro = small(cx.global::<Words>().t("agentsSettings.intro"), &t).mb(tw(4.0));
        let section = div().child(intro);
        let Some(found) = &self.found else { return section };
        section.child(self.access(&found.settings, &t, cx)).child(self.connect(found, &t, cx)).child(self.history(
            &found.settings.log,
            &t,
            shell::Size::of(window).is_small(),
            cx,
        ))
    }
}

/// The heading of a part of the section.
fn title(words: SharedString, t: &Tokens) -> Div {
    text(words, 13.5, 18.0, 500.0, t.ink)
}

/// Grey words that take as many lines as they need.
fn small(words: SharedString, t: &Tokens) -> Div {
    text(words, 12.0, 16.0, 400.0, t.ink_dim).whitespace_normal()
}

/// What one agent did: when, which one and what.
fn did(entry: &LogEntry, t: &Tokens, is_small: bool, words: &Words) -> Div {
    let cell = |words: SharedString, weight, ink| cut(text(words, 12.0, 16.0, weight, ink));
    let when = cell(words.moment(entry.at as i64), 400.0, t.ink_dim);
    let agent = cell(entry.agent.clone().into(), 500.0, t.ink);
    let what = cell(entry.detail.clone().into(), 400.0, t.ink_dim);
    div()
        .flex()
        .when(is_small, |row| row.flex_col())
        .when(!is_small, |row| row.gap(tw(3.0)))
        .child(when.when(!is_small, |cell| cell.flex_none().w(css(144.0))))
        .child(agent.when(!is_small, |cell| cell.flex_none().w(css(128.0))))
        .child(what.when(!is_small, |cell| cell.flex_1()))
}

fn said(words: impl Into<String>, icon: &'static str) -> Notice {
    let mut notice = Notice::new("agents", words).icon(icon);
    notice.duration = Some(std::time::Duration::from_secs(6));
    notice
}

/// What came of setting an agent up.
fn told(name: &str, done: &SetupDone, words: &Words) -> String {
    let named = Options::new().text("name", name);
    if done.already {
        return words.with("agentsSettings.already", &named).into();
    }
    let file = |file: &str| Options::new().text("name", name).text("file", file);
    let set_up = words.with("agentsSettings.done", &file(&done.file));
    match &done.backup {
        Some(backup) => format!("{set_up} {}", words.with("agentsSettings.backup", &file(backup))),
        None => set_up.into(),
    }
}
