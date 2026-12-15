//! The application of a window without a web view: the services behind it, shared by its threads.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

use crate::agent::Agents;
use crate::agent_library::UndoStack;
use crate::app::App;
use crate::watch::FolderWatch;
use crate::{Events, Host};

type Heard = Box<dyn Fn(&str, Value) + Send + Sync>;

struct Services {
    app: App,
    folders: FolderWatch,
    agents: Agents,
    undo: UndoStack,
    heard: Heard,
}

#[derive(Clone)]
pub struct Native(Arc<Services>);

impl Native {
    /// `heard` is told of every notification by its name in the web view (`nemora://...`), on the
    /// thread it comes from.
    pub fn new(app: App, heard: impl Fn(&str, Value) + Send + Sync + 'static) -> Self {
        Self(Arc::new(Services {
            app,
            folders: FolderWatch::default(),
            agents: Agents::default(),
            undo: UndoStack::default(),
            heard: Box::new(heard),
        }))
    }

    /// Runs one of the application's commands, which are asynchronous, on a thread of its own.
    pub fn run<F: Future<Output = ()>>(&self, name: &str, work: impl FnOnce(Self) -> F + Send + 'static) {
        let host = self.clone();
        let spawned = std::thread::Builder::new().name(name.to_owned()).spawn(move || {
            match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                Ok(runtime) => runtime.block_on(work(host)),
                Err(error) => log::warn!("a runtime for a command: {error}"),
            }
        });
        if let Err(error) = spawned {
            log::warn!("the thread {name}: {error}");
        }
    }
}

impl Events for Native {
    fn emit<S: Serialize + Clone>(&self, name: &str, payload: S) -> Result<(), String> {
        (self.0.heard)(name, serde_json::to_value(payload).map_err(|e| e.to_string())?);
        Ok(())
    }
}

impl Host for Native {
    fn app(&self) -> &App {
        &self.0.app
    }

    fn folders(&self) -> &FolderWatch {
        &self.0.folders
    }

    fn agents(&self) -> &Agents {
        &self.0.agents
    }

    fn undo(&self) -> &UndoStack {
        &self.0.undo
    }
}
