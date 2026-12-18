//! What is saved, as the sections show it: told of a change only when there is one.

use std::sync::Arc;

use gpui_kit::{BorrowAppContext, Context, Task};
use nemora_app::json::Json;
use nemora_core::library::{self, SummaryCounts};
use nemora_core::time::now_ms;
use nemora_core::{features, listening, lyrics_job};
use serde_json::Value;

use super::jobs::{Job, Progress};
use super::storage::Measure;
use crate::parts::Parts;
use crate::playlists::notice;
use crate::settings::Settings;
use crate::shelf::{self, Changed, Reader};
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

    /// What is kept in `localStorage.preferences` for it to be on or off; nothing for what is kept in
    /// the user data.
    pub fn kept(self, is_on: bool) -> Option<(&'static str, bool)> {
        match self {
            Self::Own(key) => Some((key, is_on)),
            Self::Not(key) => Some((key, !is_on)),
            Self::User(_) => None,
        }
    }
}

/// What the page reads of the profile once.
struct Read {
    user: Value,
    skips: (usize, usize),
    energy: (i64, i64),
    lyrics: (i64, i64),
}

fn count(reader: &Reader) -> Result<SummaryCounts, String> {
    let albums = reader.albums()?.rows.len();
    reader.db(|db| library::summary_counts(db, Some(albums)))
}

fn read(reader: &Reader) -> Result<Read, String> {
    reader.db(|db| {
        Ok(Read {
            user: nemora_app::user_data::get(db)?,
            skips: listening::summary(db, now_ms())?,
            energy: features::progress(db)?,
            lyrics: lyrics_job::progress(db)?,
        })
    })
}

pub struct Saved {
    parts: Parts,
    settings: Arc<Settings>,
    /// The speed of everything that plays.
    rate: f64,
    /// The user data; null until it is read.
    user: Value,
    /// The skips of the last week: those that counted and those taken for browsing.
    pub skips: Option<(usize, usize)>,
    /// How far each [`Job`] got, as it was last asked.
    pub jobs: [Option<Progress>; 2],
    pub follows: [Task<()>; 2],
    pub measure: Measure,
    /// How much there is in the library.
    pub counts: Option<SummaryCounts>,
    _reading: Task<()>,
    _counting: Task<()>,
}

impl Saved {
    pub fn new(parts: &Parts, cx: &mut Context<Self>) -> Self {
        cx.observe(&parts.deck, |saved, deck, cx| {
            let bar = deck.read(cx).bar();
            if !Arc::ptr_eq(&saved.settings, &bar.settings) || saved.rate != bar.rate {
                (saved.settings, saved.rate) = (bar.settings.clone(), bar.rate);
                cx.notify();
            }
        })
        .detach();
        cx.observe(&parts.look, |_, _, cx| cx.notify()).detach();
        let bar = parts.deck.read(cx).bar();
        let (settings, rate) = (bar.settings.clone(), bar.rate);
        let mut saved = Self {
            parts: parts.clone(),
            settings,
            rate,
            user: Value::Null,
            skips: None,
            jobs: [None, None],
            follows: [Task::ready(()), Task::ready(())],
            measure: Measure::Still,
            counts: None,
            _reading: Task::ready(()),
            _counting: Task::ready(()),
        };
        saved.count(cx);
        cx.subscribe(&parts.shelf, |saved, _, Changed(batch), cx| {
            let is_other = batch.songs_structural || batch.artists || batch.albums || batch.genres;
            if is_other || batch.playlists_catalog || batch.playlists_general || batch.music_folders {
                saved.count(cx);
            }
        })
        .detach();
        saved._reading = shelf::ask(&mut saved, &parts.shelf, cx, read, |saved, read, cx| {
            match read {
                Ok(read) => {
                    (saved.user, saved.skips) = (read.user, Some(read.skips));
                    saved.jobs = [read.energy, read.lyrics].map(|job| Some(Progress::of(job)));
                }
                Err(error) => log::warn!("what the settings show: {error}"),
            }
            for job in [Job::Energy, Job::Lyrics] {
                saved.follow_job(job, cx);
            }
            cx.notify();
        });
        saved
    }

    fn count(&mut self, cx: &mut Context<Self>) {
        let shelf = self.parts.shelf.clone();
        self._counting = shelf::ask(self, &shelf, cx, count, |saved, counts, cx| {
            match counts {
                Ok(counts) => saved.counts = Some(counts),
                Err(error) => log::warn!("how much there is in the library: {error}"),
            }
            cx.notify();
        });
    }

    pub fn job(&self, job: Job) -> Option<&Progress> {
        self.jobs[job as usize].as_ref()
    }

    pub fn parts(&self) -> &Parts {
        &self.parts
    }

    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    pub fn rate(&self) -> f64 {
        self.rate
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
                // As in the web build, the setting is kept only once Windows has it.
                #[cfg(windows)]
                if key == "autoLaunchApp"
                    && let Err(error) = crate::system::autostart::register(is_on, cx)
                {
                    return log::warn!("the start with Windows: {error}");
                }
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

    /// What the user data has under this name; null until it is read.
    pub fn user(&self, key: &str) -> &Value {
        &self.user[key]
    }

    /// Shows what the shell has written into the user data.
    pub fn set_user(&mut self, key: &str, value: Value) {
        self.user[key] = value;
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
