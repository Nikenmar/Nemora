//! Nemora Cloud Sync as the window shows it: what the service (`nemora_app::cloud`) says of itself
//! and what the user asks of it.

use gpui_kit::{Context, Entity};
use nemora_app::cloud::{Order, Problem, Stage, Status};
use nemora_app::notices::Notice;

use crate::deck::Deck;
use crate::player::Live;
use crate::words::Words;

/// Whoever shows it observes this entity.
pub struct CloudSync {
    deck: Entity<Deck>,
    /// None in a window that only shows a profile or asks nothing of the internet.
    status: Option<Status>,
}

impl CloudSync {
    pub fn new(deck: Entity<Deck>, cx: &mut Context<Self>) -> Self {
        let status = deck.read(cx).live().and_then(Live::cloud).map(|cloud| cloud.status());
        Self { deck, status }
    }

    pub fn status(&self) -> Option<&Status> {
        self.status.as_ref()
    }

    pub fn order(&mut self, order: Order, cx: &mut Context<Self>) {
        if let Some(cloud) = self.deck.read(cx).live().and_then(Live::cloud) {
            cloud.order(order);
            self.status = Some(cloud.status());
            cx.notify();
        }
    }

    /// Reads the status again. A notice comes back when the sync has just stopped and waits for the
    /// user, who may be on another page.
    pub fn follow(&mut self, cx: &mut Context<Self>) -> Option<Notice> {
        let status = self.deck.read(cx).live().and_then(Live::cloud).map(|cloud| cloud.status());
        let stuck = |status: &Option<Status>| {
            let status = status.as_ref().filter(|status| status.stage == Stage::On)?;
            status.problem.clone().filter(|problem| !problem.will_pass())
        };
        let (was, is) = (stuck(&self.status), stuck(&status));
        self.status = status;
        cx.notify();
        let problem = is.filter(|is| was.as_ref() != Some(is))?;
        Some(notice(&problem, cx.global::<Words>()))
    }

    /// What the service would say at a stage, for the stand, whose window has none.
    #[cfg(feature = "parity")]
    pub fn pretend(&mut self, stage: &str, cx: &mut Context<Self>) {
        match pretended::status(stage) {
            Some(status) => self.status = Some(status),
            None => eprintln!("--input cloud:{stage}: no such stage"),
        }
        cx.notify();
    }
}

#[cfg(feature = "parity")]
mod pretended {
    use nemora_app::cloud::github::Repository;
    use nemora_app::cloud::music::{Load, Moving, Music, Stored, Way, Weighed};
    use nemora_app::cloud::{Counts, Doing, Member, Past, Problem, Seen, Stage, Status, Wish};

    /// 27 December 2026, 14:05 in London.
    const NOW: i64 = 1_798_380_300_000;
    const HOUR: i64 = 3_600_000;

    fn counts(of: &[(&str, usize)]) -> Counts {
        of.iter().map(|(kind, count)| ((*kind).to_owned(), *count)).collect()
    }

    fn repository(name: &str, is_private: bool) -> Repository {
        Repository { name: name.into(), url: format!("https://github.com/{name}.git"), is_private }
    }

    pub fn status(stage: &str) -> Option<Status> {
        let vault = repository("listener/nemora-vault", true);
        let status = Status {
            stage: Stage::Off,
            doing: None,
            problem: None,
            login: None,
            repository: Some(vault.clone()),
            is_automatic: true,
            synced_at: Some(NOW),
            past: Vec::new(),
            seen: None,
            devices: Vec::new(),
            is_possible: true,
            music: Music::default(),
        };
        let laptop = Member { name: "LAPTOP".into(), kind: "desktop".into(), last: NOW - 3 * HOUR };
        let phone = Member { name: "Pixel 9".into(), kind: "phone".into(), last: NOW - 20 * HOUR };
        let choosing = |repositories| Stage::Choosing {
            repositories,
            new_repository: "https://github.com/new".into(),
            give_access: "https://github.com/apps/nemora-cloud-sync".into(),
        };
        let went =
            counts(&[("play", 12_480), ("doc", 31), ("heart", 214), ("lyrics", 96), ("duel", 640), ("song", 846)]);
        let on = Status {
            stage: Stage::On,
            devices: vec![laptop.clone(), phone.clone()],
            past: vec![
                Past {
                    at: NOW,
                    came: counts(&[("play", 7)]),
                    went: counts(&[("play", 3), ("doc", 1)]),
                    merged: vec![],
                },
                Past {
                    at: NOW - 4 * HOUR,
                    came: counts(&[("doc", 2), ("heart", 5), ("song", 12)]),
                    went: Counts::new(),
                    merged: vec!["Road".into(), "Night".into()],
                },
                Past { at: NOW - 28 * HOUR, came: Counts::new(), went: Counts::new(), merged: vec![] },
            ],
            ..status.clone()
        };
        let load = |songs, megabytes: u64| Load { songs, bytes: megabytes << 20 };
        let folder = Some(r"E:\Music".into());
        let sends = Music {
            sends: true,
            folder: folder.clone(),
            weighed: Some(Weighed { same: 312, to_send: load(1487, 30_412), ..Weighed::default() }),
            ..Music::default()
        };
        let takes = Music {
            wish: Wish::Some { favorites: true, playlists: Vec::new() },
            folder,
            weighed: Some(Weighed {
                same: 1204,
                different: 24,
                away: load(571, 11_920),
                wanted: load(96, 2_140),
                ..Weighed::default()
            }),
            ..Music::default()
        };
        let moving = |way, done, all, speed: u64| Some(Moving { way, done, all, speed: speed << 20 });
        Some(match stage {
            "music" => Status { music: Music { sends: false, ..sends }, ..on },
            "music-sends" => {
                let moving = moving(Way::Sending, load(312, 6_144), load(1799, 36_556), 26);
                Status { music: Music { moving, ..sends }, ..on }
            }
            "music-takes" => {
                let moving = moving(Way::Taking, load(4, 96), load(100, 2_236), 14);
                Status { music: Music { moving, ..takes }, ..on }
            }
            "music-waits" => {
                let failed = vec![("Artist - Song".into(), "the file is being changed".into())];
                Status { music: Music { is_paused: true, failed, ..takes }, is_automatic: false, ..on }
            }
            "music-doubted" => Status { music: Music { doubted: 214, ..takes }, ..on },
            "music-full" => Status { music: Music { problem: Some(Problem::NoRoom(3 << 30)), ..takes }, ..on },
            "music-bin" => {
                let song = |name: &str, megabytes: u64, days: i64| Stored {
                    song: name.into(),
                    name: name.into(),
                    size: megabytes << 20,
                    at: nemora_core::time::now_ms() - days * 24 * HOUR,
                };
                let weighed = Some(Weighed { same: 1797, ..Weighed::default() });
                let alone = vec![song("Artist - Only in the repository", 31, 90)].into();
                let bin = vec![song("Artist - Deleted today", 28, 0), song("Artist - Deleted long ago", 9, 27)].into();
                let stored = load(1798, 36_500);
                Status { music: Music { weighed, wish: Wish::All, stored, alone, bin, ..sends }, ..on }
            }
            "music-done" => {
                let weighed = Some(Weighed { same: 1799, ..Weighed::default() });
                Status { music: Music { weighed, wish: Wish::All, ..sends }, ..on }
            }
            "off" => status,
            "impossible" => Status { is_possible: false, ..status },
            "code" => Status {
                stage: Stage::Code { code: "WDJB-MJHT".into(), page: "https://github.com/login/device".into() },
                ..status
            },
            "choosing" => Status { stage: choosing(Vec::new()), ..status },
            "choice" => Status {
                stage: choosing(vec![vault, repository("listener/notes", true), repository("listener/site", false)]),
                problem: Some(Problem::NotOurs),
                ..status
            },
            "looking" => Status { stage: Stage::Meeting { seen: None }, doing: Some(Doing::Looking), ..status },
            "first" => Status {
                stage: Stage::Meeting {
                    seen: Some(Seen { is_empty: true, devices: Vec::new(), came: Counts::new(), went }),
                },
                ..status
            },
            "meeting" => {
                let seen =
                    Seen { is_empty: false, devices: vec![laptop, phone], came: went, went: counts(&[("play", 9)]) };
                Status { stage: Stage::Meeting { seen: Some(seen) }, ..status }
            }
            "on" => on,
            "syncing" => Status { doing: Some(Doing::Syncing), ..on },
            "seen" => {
                let seen =
                    Seen { is_empty: false, devices: Vec::new(), came: Counts::new(), went: counts(&[("play", 2)]) };
                Status { seen: Some(seen), ..on }
            }
            "away" => Status { problem: Some(Problem::Away(String::new())), ..on },
            "signed-out" => Status { problem: Some(Problem::SignIn), ..on },
            _ => return None,
        })
    }
}

fn notice(problem: &Problem, words: &Words) -> Notice {
    let said = words.t(&format!("cloudSync.problem.{}", problem.key()));
    let mut notice = Notice::new("cloud", format!("{}: {said}", words.t("cloudSync.title"))).icon("sync_problem");
    notice.duration = Some(std::time::Duration::from_secs(10));
    notice
}
