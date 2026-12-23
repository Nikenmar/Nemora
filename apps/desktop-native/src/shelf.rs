//! Reading the library for the pages: what a page shows is read here, at once from a profile that is
//! only read, on another thread from the one that plays, and the pages hear when it has changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::{AppContext, Context, Entity, EventEmitter, Task};
use nemora_app::events::{Batch, DataUpdate};
use nemora_core::covers::CoverStore;
use nemora_core::db::Db;
use nemora_core::library::{self, AlbumsIndex};
use nemora_core::search::Corpus;
use nemora_shell::native::Native;
use nemora_shell::{Host, guessr};

use crate::online::Online;

/// Where the library is.
#[derive(Clone)]
pub enum Store {
    /// A window without a profile.
    Nothing,
    /// A profile that is only read.
    Profile(PathBuf),
    Live(Native),
}

/// The library open for one piece of work.
pub struct Reader<'a> {
    from: From<'a>,
}

enum From<'a> {
    Profile { db: Box<Db>, covers: CoverStore, profile: &'a Path },
    Live(&'a nemora_shell::app::App),
}

impl Store {
    /// Runs `work` here and now.
    pub fn read<T>(&self, work: impl FnOnce(&Reader) -> Result<T, String>) -> Result<T, String> {
        let from = match self {
            Self::Nothing => return Err("there is no profile".to_owned()),
            Self::Profile(profile) => {
                let db =
                    Db::open_read_only(&profile.join("nemora.db")).map_err(|e| format!("open the profile: {e}"))?;
                From::Profile { db: Box::new(db), covers: CoverStore::new(profile.join("covers")), profile }
            }
            Self::Live(host) => From::Live(host.app()),
        };
        work(&Reader { from })
    }
}

impl Reader<'_> {
    /// Reads the database. The other methods may not be called from `f`: they read it too.
    pub fn db<T>(&self, f: impl FnOnce(&Db) -> nemora_core::Result<T>) -> Result<T, String> {
        match &self.from {
            From::Profile { db, .. } => f(db),
            From::Live(app) => f(&app.read()),
        }
        .map_err(|error| error.to_string())
    }

    /// Rediscover is today's from here on. A page that opens asks for it before it reads, so the
    /// list of another day is never seen on it; a page that is open leaves the list alone.
    pub fn begin_day(&self) {
        if let From::Live(app) = &self.from
            && let Err(error) = nemora_shell::foryou::begin_rediscover(app, &nemora_shell::clock::local_day())
        {
            log::warn!("today's Rediscover: {error}");
        }
    }

    /// The folder of the profile.
    pub fn profile(&self) -> &Path {
        match &self.from {
            From::Profile { profile, .. } => profile,
            From::Live(app) => &app.profile,
        }
    }

    /// Every album with its songs, as the application keeps them between the questions.
    pub fn albums(&self) -> Result<Arc<AlbumsIndex>, String> {
        match &self.from {
            From::Profile { db, .. } => library::albums_index(db).map(Arc::new),
            From::Live(app) => app.albums_index(),
        }
        .map_err(|error| error.to_string())
    }

    /// What the search looks through.
    pub fn corpus(&self) -> Result<Arc<Corpus>, String> {
        match &self.from {
            From::Profile { db, .. } => library::search_corpus(db).map(Arc::new),
            From::Live(app) => app.corpus(),
        }
        .map_err(|error| error.to_string())
    }

    /// The songs of Song Guessr.
    pub fn guessr(&self) -> Result<Arc<guessr::Index>, String> {
        match &self.from {
            From::Profile { db, .. } => guessr::build(db).map(Arc::new).map_err(|error| error.to_string()),
            From::Live(app) => guessr::index(app),
        }
    }

    /// The picture with this hash, shrunk to a thumbnail size of the store.
    pub fn cover(&self, hash: Option<&str>, size: u32) -> Option<PathBuf> {
        let covers = match &self.from {
            From::Profile { covers, .. } => covers,
            From::Live(app) => &app.covers,
        };
        hash.map(|hash| covers.thumbnail_path(hash, size))
    }

    /// The picture at this address, kept in the profile once it has been shown.
    pub fn online(&self, url: &str) -> Online {
        let profile = match &self.from {
            From::Profile { profile, .. } => profile,
            From::Live(app) => &*app.profile,
        };
        Online::new(profile, url)
    }
}

/// The library changed.
#[derive(Debug, Clone)]
pub struct Changed(pub Rc<Batch>);

/// What the pages read from, and the order of each of them as the user left it.
pub struct Shelf {
    store: Store,
    /// `sortingStates`: a list's order by the view's name of the list, both as 3.0.5 spells them.
    sorts: HashMap<String, String>,
    /// The suggestions ignored since the application started, by the slice they are saved in: the
    /// profile gets them later.
    ignored: Vec<(&'static str, String)>,
}

impl EventEmitter<Changed> for Shelf {}

impl Shelf {
    pub fn new(store: Store, sorts: HashMap<String, String>) -> Self {
        Self { store, sorts, ignored: Vec::new() }
    }

    pub fn of_profile(profile: &Path, sorts: HashMap<String, String>) -> Self {
        let store = if profile.as_os_str().is_empty() { Store::Nothing } else { Store::Profile(profile.to_owned()) };
        Self::new(store, sorts)
    }

    pub fn store(&self) -> &Store {
        &self.store
    }

    pub fn sort(&self, list: &str) -> Option<&str> {
        self.sorts.get(list).map(String::as_str).filter(|order| !order.is_empty())
    }

    pub(crate) fn set_sort(&mut self, list: &str, order: &str) {
        self.sorts.insert(list.to_owned(), order.to_owned());
    }

    /// The names ignored in this slice since the application started.
    pub fn ignored(&self, slice: &str) -> Vec<String> {
        self.ignored.iter().filter(|(kept, _)| *kept == slice).map(|(_, name)| name.clone()).collect()
    }

    pub(crate) fn ignore(&mut self, slice: &'static str, name: &str) {
        self.ignored.push((slice, name.to_owned()));
    }

    /// The core says these kinds of its data have changed.
    pub fn changed(&mut self, kinds: Vec<String>, cx: &mut Context<Self>) {
        let updates: Vec<_> = kinds.into_iter().map(DataUpdate::new).collect();
        cx.emit(Changed(Rc::new(Batch::new(&updates))));
    }
}

/// Reads with `work` for the view and gives it the answer. The task forgets the question when it is
/// dropped, so a view that keeps only its last one never gets an answer to an older question.
pub fn ask<V: 'static, T: Send + 'static>(
    view: &mut V,
    shelf: &Entity<Shelf>,
    cx: &mut Context<V>,
    work: impl FnOnce(&Reader) -> Result<T, String> + Send + 'static,
    then: impl FnOnce(&mut V, Result<T, String>, &mut Context<V>) + 'static,
) -> Task<()> {
    let store = shelf.read(cx).store().clone();
    if !matches!(store, Store::Live(_)) {
        then(view, store.read(work), cx);
        return Task::ready(());
    }
    let answer = cx.background_spawn(async move { store.read(work) });
    cx.spawn(async move |view, cx| {
        let answer = answer.await;
        let _ = view.update(cx, |view, cx| then(view, answer, cx));
    })
}
