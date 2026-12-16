//! What is saved, as the sections show it: told of a change only when there is one.

use std::sync::Arc;

use gpui_kit::{BorrowAppContext, Context, Task};
use nemora_app::json::Json;
use serde_json::Value;

use crate::parts::Parts;
use crate::playlists::notice;
use crate::settings::Settings;
use crate::shelf;
use crate::words::Words;

/// Where a setting that is on or off is kept, by the view's name of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Setting {
    /// Of `localStorage.preferences`.
    Own(&'static str),
    /// As above, and kept the other way round: what is on until it is turned off.
    Not(&'static str),
    /// Of the user data's preferences, which the shell goes by.
    User(&'static str),
}

impl Setting {
    pub fn key(self) -> &'static str {
        let (Self::Own(key) | Self::Not(key) | Self::User(key)) = self;
        key
    }
}

pub struct Saved {
    parts: Parts,
    settings: Arc<Settings>,
    /// The user data; null until it is read.
    user: Value,
    _reading: Task<()>,
}

impl Saved {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |saved, deck, cx| {
            let bar = deck.read(cx).bar();
            if !Arc::ptr_eq(&saved.settings, &bar.settings) {
                saved.settings = bar.settings.clone();
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.look, |_, _, cx| cx.notify()).detach();
        let settings = parts.deck.read(cx).bar().settings.clone();
        let mut saved = Self { parts: parts.clone(), settings, user: Value::Null, _reading: Task::ready(()) };
        saved._reading = shelf::ask(
            &mut saved,
            &parts.shelf,
            cx,
            |reader| reader.db(nemora_app::user_data::get),
            |saved, user, cx| {
                match user {
                    Ok(user) => saved.user = user,
                    Err(error) => log::warn!("the user data: {error}"),
                }
                cx.notify();
            },
        );
        saved
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn is_on(&self, setting: Setting) -> bool {
        match setting {
            Setting::Own(key) => self.settings.is_on(key),
            Setting::Not(key) => !self.settings.is_on(key),
            Setting::User(key) => self.user["preferences"][key].as_bool().unwrap_or(false),
        }
    }

    pub fn turn(&mut self, setting: Setting, is_on: bool, cx: &mut Context<Self>) {
        let Some(live) = self.parts.live(cx) else { return };
        match setting {
            Setting::Own(key) => live.prefer(key, is_on),
            Setting::Not(key) => live.prefer(key, !is_on),
            Setting::User(key) => {
                live.prefer_for_user(key, is_on.into());
                self.user["preferences"][key] = is_on.into();
                cx.notify();
            }
        }
    }

    /// Keeps a setting of `localStorage.preferences` that is one of several.
    pub fn choose(&self, key: &'static str, value: Json, cx: &Context<Self>) {
        if let Some(live) = self.parts.live(cx) {
            live.set("preferences", key, value);
        }
    }

    /// Keeps how often duels are offered.
    pub fn offer_duels(&self, often: &str, cx: &Context<Self>) {
        if let Some(live) = self.parts.live(cx) {
            live.set("duels", "frequency", Json::String(often.to_owned()));
        }
    }

    /// The language the user chose: `system` or the code of one.
    pub fn language(&self) -> &str {
        self.user["language"].as_str().unwrap_or("system")
    }

    /// The whole window speaks this language from now on.
    pub fn speak(&mut self, language: &str, cx: &mut Context<Self>) {
        let Some(live) = self.parts.live(cx) else { return };
        live.choose_language(language);
        self.user["language"] = language.into();
        cx.update_global(|words: &mut Words, _| *words = Words::saved(Some(language)));
        cx.refresh_windows();
        let said = notice("languageChanged", cx.global::<Words>().t("notifications.languageChanged"));
        self.parts.clone().tell(said.icon("translate"), cx);
    }
}
