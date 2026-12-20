//! Pictures from the internet, such as the artists' ones: downloaded once into the profile and read
//! from there afterwards, as the web view's own cache keeps what its images load.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant};

use async_channel::Sender;
use gpui_kit::{App, EntityId};
use nemora_app::net::{NetClient, PrivacyEntry};
use nemora_core::covers::cover_hash;

/// The folder of the profile they are kept in.
const FOLDER: &str = "online-pictures";
const WORKERS: usize = 2;
/// How long one that did not come is left alone.
const REST: Duration = Duration::from_secs(60);

/// A picture on the internet and its place on the disk.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Online {
    url: String,
    file: PathBuf,
    /// What it is downloaded for, an artist's picture unless [`under`](Self::under) says otherwise.
    privacy: PrivacyEntry,
}

impl Online {
    pub fn new(profile: &Path, url: &str) -> Self {
        let file = profile.join(FOLDER).join(cover_hash(url.as_bytes()));
        Self { url: url.to_owned(), file, privacy: PrivacyEntry::ArtistPictures }
    }

    /// The same picture, downloaded for `privacy`.
    pub fn under(self, privacy: PrivacyEntry) -> Self {
        Self { privacy, ..self }
    }

    /// Its file, if it has been downloaded before.
    pub fn file(&self) -> Option<&Path> {
        self.file.is_file().then_some(&*self.file)
    }

    /// Its file, downloaded first if it has not been before.
    pub fn fetched(&self) -> Result<PathBuf, String> {
        if self.file().is_none() {
            self.download(&NetClient::new())?;
        }
        Ok(self.file.clone())
    }

    /// Downloads it. The file appears whole or not at all, and only with a picture in it.
    fn download(&self, net: &NetClient) -> Result<(), String> {
        let bytes = net.picture(&self.url, self.privacy).map_err(|error| error.to_string())?;
        self.keep(&bytes)
    }

    fn keep(&self, bytes: &[u8]) -> Result<(), String> {
        image::load_from_memory(bytes).map_err(|error| error.to_string())?;
        let coming = self.file.with_extension("part");
        let folder = self.file.parent().unwrap_or(Path::new(""));
        std::fs::create_dir_all(folder)
            .and_then(|()| std::fs::write(&coming, bytes))
            .and_then(|()| std::fs::rename(&coming, &self.file))
            .map_err(|error| error.to_string())
    }
}

enum State {
    Here,
    /// On its way, and the views that want it.
    Coming(HashSet<EntityId>),
    Failed(Instant),
}

/// What has been asked for since the window opened.
pub struct Downloads {
    states: Rc<RefCell<HashMap<Online, State>>>,
    ask: Sender<Online>,
}

impl Downloads {
    pub fn new(cx: &mut App) -> Self {
        let (ask, asked) = async_channel::unbounded::<Online>();
        let (hand, ready) = async_channel::unbounded();
        for _ in 0..WORKERS {
            let (asked, hand) = (asked.clone(), hand.clone());
            std::thread::spawn(move || {
                let net = NetClient::new();
                while let Ok(online) = asked.recv_blocking() {
                    let result = online.download(&net);
                    if hand.try_send((online, result)).is_err() {
                        return;
                    }
                }
            });
        }
        let states: Rc<RefCell<HashMap<Online, State>>> = Rc::default();
        let into = Rc::downgrade(&states);
        cx.spawn(async move |cx| {
            while let Ok((online, result)) = ready.recv().await {
                let Some(states) = into.upgrade() else { return };
                let state = match result {
                    Ok(()) => State::Here,
                    Err(error) => {
                        log::info!("the picture {}: {error}", online.url);
                        State::Failed(Instant::now())
                    }
                };
                let before = states.borrow_mut().insert(online, state);
                if let Some(State::Coming(views)) = before {
                    cx.update(|cx| views.into_iter().for_each(|view| cx.notify(view)));
                }
            }
        })
        .detach();
        Self { states, ask }
    }

    /// Its file, or none while it is on its way; `view` is drawn again when it has come.
    pub fn file<'a>(&self, online: &'a Online, view: EntityId) -> Option<&'a Path> {
        let mut states = self.states.borrow_mut();
        match states.get_mut(online) {
            Some(State::Here) => return Some(&online.file),
            Some(State::Coming(views)) => {
                views.insert(view);
                return None;
            }
            Some(State::Failed(when)) if when.elapsed() < REST => return None,
            _ => {}
        }
        if online.file.is_file() {
            states.insert(online.clone(), State::Here);
            return Some(&online.file);
        }
        states.insert(online.clone(), State::Coming(HashSet::from([view])));
        // The workers live as long as this does.
        let _ = self.ask.try_send(online.clone());
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picture_is_kept() {
        let profile = std::env::temp_dir().join(format!("nemora-online-{}", std::process::id()));
        let online = Online::new(&profile, "https://example.com/a.jpg");
        assert_ne!(online, Online::new(&profile, "https://example.com/b.jpg"));

        assert!(online.keep(b"<html>not found</html>").is_err());
        assert_eq!(online.file(), None);

        let mut bytes = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(2, 2).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        online.keep(bytes.get_ref()).unwrap();
        assert!(online.file().is_some());
        std::fs::remove_dir_all(&profile).unwrap();
    }
}
