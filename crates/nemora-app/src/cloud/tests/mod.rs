//! The service from the first click on, with a GitHub and a storage of the test's own and a clock
//! that it moves.

mod music;

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::OnceLock;

use nemora_core::playlists;
use nemora_core::sync::{Change, Pushed, Snapshot};

use super::*;
use crate::net::{HttpRequest, HttpResponse, TransportError};

const MINUTE: i64 = 60_000;

thread_local!(static CLOCK: Cell<i64> = const { Cell::new(0) });

fn wait(ms: i64) {
    CLOCK.set(CLOCK.get() + ms);
}

/// GitHub with one account.
#[derive(Default)]
struct Hub {
    is_away: bool,
    /// It answers, but what is sent does not arrive.
    is_deaf: bool,
    /// What it says to a code; nothing: the user has not typed it.
    word: Option<&'static str>,
    /// The tokens that hold, and how many there ever were.
    tokens: Vec<u32>,
    given: u32,
    /// Seconds a token holds; 0: for good.
    holds: i64,
    /// Name and whether it is private.
    repositories: Vec<(&'static str, bool)>,
    asked: Vec<String>,
    /// Every state of the only storage there is.
    states: Vec<BTreeMap<String, Vec<u8>>>,
    /// The pieces of music in it, and how many times some were put there.
    pieces: HashMap<String, Vec<u8>>,
    puts: usize,
    /// Happens in the middle of the next piece that is fetched.
    in_the_middle: Option<Box<dyn FnOnce() + Send>>,
}

type Shared<T> = Arc<Mutex<T>>;

impl Hub {
    fn knows(&self, token: &str) -> bool {
        self.tokens.iter().any(|n| token == format!("t{n}"))
    }

    fn answer(&mut self, request: &HttpRequest) -> Result<HttpResponse, TransportError> {
        if self.is_away {
            return Err(TransportError::Offline);
        }
        let path = request.url.split_once(".com/").unwrap().1.split('?').next().unwrap().to_owned();
        let body = request.body.clone().unwrap_or_default();
        self.asked.push(path.clone());
        let with = request.headers.iter().find(|(name, _)| name == "Authorization");
        let is_signed = with.is_some_and(|(_, value)| self.knows(value.trim_start_matches("Bearer ")));
        let said = match path.as_str() {
            "login/device/code" => serde_json::json!({
                "device_code": "d", "user_code": "WDJB-MJHT", "verification_uri": "https://github.com/login/device",
                "expires_in": 900, "interval": 5,
            }),
            "login/oauth/access_token" => {
                let is_renewal = body.contains("grant_type=refresh_token");
                let old = self.tokens.iter().position(|n| body.contains(&format!("refresh_token=r{n}")));
                match self.word {
                    _ if is_renewal && old.is_none() => serde_json::json!({ "error": "bad_refresh_token" }),
                    None if !is_renewal => serde_json::json!({ "error": "authorization_pending" }),
                    Some(word) if word != "yes" && !is_renewal => serde_json::json!({ "error": word }),
                    _ => {
                        if let Some(old) = old {
                            self.tokens.remove(old);
                        }
                        self.given += 1;
                        self.tokens.push(self.given);
                        let mut token = serde_json::json!({ "access_token": format!("t{}", self.given) });
                        if self.holds > 0 {
                            token["expires_in"] = self.holds.into();
                            token["refresh_token"] = format!("r{}", self.given).into();
                        }
                        token
                    }
                }
            }
            _ if !is_signed => {
                return Ok(HttpResponse { status: 401, status_text: String::new(), body: "{}".into() });
            }
            "user" => serde_json::json!({ "login": "listener" }),
            "user/installations" => serde_json::json!({ "installations": [{ "id": 7 }] }),
            "user/installations/7/repositories" => {
                let one = |(name, is_private): &(&str, bool)| {
                    serde_json::json!({
                        "full_name": name, "clone_url": format!("https://github.com/{name}.git"),
                        "private": is_private, "archived": false, "permissions": { "push": true },
                    })
                };
                serde_json::json!({ "repositories": self.repositories.iter().map(one).collect::<Vec<_>>() })
            }
            other => panic!("nobody should ask for {other}"),
        };
        Ok(HttpResponse { status: 200, status_text: String::new(), body: said.to_string() })
    }
}

struct Shelf {
    hub: Shared<Hub>,
    token: String,
    seen: Option<String>,
}

impl Shelf {
    fn hub(&self) -> Result<std::sync::MutexGuard<'_, Hub>, SyncError> {
        let hub = self.hub.lock().unwrap();
        if hub.is_away {
            return Err(Trouble::Away("gone".into()).into());
        }
        if !hub.knows(&self.token) {
            return Err(Trouble::SignIn.into());
        }
        Ok(hub)
    }
}

fn blob(bytes: &[u8]) -> String {
    format!("{}-{}", bytes.len(), bytes.iter().fold(7u64, |sum, b| sum.wrapping_mul(31) + u64::from(*b)))
}

impl Storage for Shelf {
    fn snapshot(&mut self) -> Result<Snapshot, SyncError> {
        let states = self.hub()?.states.clone();
        let files = states.last().into_iter().flatten().map(|(path, bytes)| (path.clone(), blob(bytes))).collect();
        self.seen = Some(states.len().to_string());
        Ok(Snapshot { revision: states.len().to_string(), files })
    }

    fn read(&mut self, _: &Snapshot, paths: &[String]) -> Result<Vec<Vec<u8>>, SyncError> {
        let hub = self.hub()?;
        Ok(paths.iter().map(|p| hub.states.last().unwrap()[p].clone()).collect())
    }

    fn push(&mut self, _: &Snapshot, changes: &[Change], _: &str) -> Result<Pushed, SyncError> {
        let mut hub = self.hub()?;
        if hub.is_deaf {
            return Err(Trouble::Away("gone in the middle".into()).into());
        }
        let mut files = hub.states.last().cloned().unwrap_or_default();
        for Change { path, content } in changes {
            match content {
                Some(bytes) => files.insert(path.clone(), bytes.clone()),
                None => files.remove(path),
            };
        }
        hub.states.push(files);
        let seen = hub.states.len().to_string();
        drop(hub);
        self.seen = Some(seen);
        Ok(Pushed::Done(changes.iter().map(|c| c.content.as_deref().map(blob)).collect()))
    }

    fn seen_at(&self) -> Option<&str> {
        self.seen.as_deref()
    }
}

struct House {
    name: &'static str,
    /// Where its music is, made when it is first needed.
    root: PathBuf,
    room: Arc<Mutex<Option<u64>>>,
    has_wifi: Arc<Mutex<bool>>,
    /// Names of files that are not to be changed.
    locked: Shared<Vec<&'static str>>,
    db: Shared<Db>,
    secret: Shared<Option<String>>,
    /// Copies made aside, and times something came.
    told: Shared<(usize, usize)>,
    /// What the page shows.
    page: Arc<OnceLock<Shared<Status>>>,
}

impl Home for House {
    fn library(&self, work: &mut dyn FnMut(&mut Db) -> Result<(), SyncError>) -> Result<(), SyncError> {
        work(&mut self.db.lock().unwrap())
    }
    fn covers(&self) -> CoverStore {
        CoverStore::new(self.root.join("covers"))
    }
    fn revision(&self) -> u64 {
        self.db.lock().unwrap().generation()
    }
    fn back_up(&self) -> Result<(), String> {
        self.told.lock().unwrap().0 += 1;
        Ok(())
    }
    fn secret(&self) -> Option<String> {
        self.secret.lock().unwrap().clone()
    }
    fn keep_secret(&self, secret: Option<&str>) -> Result<(), String> {
        // The library may be busy here for long, and the user is back from GitHub already.
        let stage = self.page.get().unwrap().lock().unwrap().stage.clone();
        assert!(secret.is_none() || !matches!(stage, Stage::Code { .. }), "the code is still shown");
        *self.secret.lock().unwrap() = secret.map(str::to_owned);
        Ok(())
    }
    fn device(&self) -> Device {
        Device { name: self.name.into(), kind: "desktop" }
    }
    fn told(&self) {}
    fn came(&self, _: &Report) {
        self.told.lock().unwrap().1 += 1;
    }
    fn music_folder(&self, chosen: Option<&Path>) -> Option<(PathBuf, Box<dyn Folder>)> {
        let path = chosen.map_or_else(|| self.root.join("Music"), Path::to_owned);
        Some((path.clone(), Box::new(music::Drive(path, *self.room.lock().unwrap()))))
    }
    fn music_came(&self) {
        // With this file beside its music the library takes its time, as that of a phone does.
        if !self.root.join("scans later").exists() {
            music::scan(&mut self.db.lock().unwrap(), &self.root);
        }
    }
    fn delete_files(&self, files: &[PathBuf]) {
        files.iter().for_each(|file| std::fs::remove_file(file).unwrap());
    }
    fn may_carry(&self) -> bool {
        *self.has_wifi.lock().unwrap()
    }
    fn locked(&self, files: &[PathBuf]) -> Vec<PathBuf> {
        let locked = self.locked.lock().unwrap();
        files.iter().filter(|file| locked.iter().any(|name| file.ends_with(name))).cloned().collect()
    }
}

struct Pc {
    name: &'static str,
    db: Shared<Db>,
    secret: Shared<Option<String>>,
    told: Shared<(usize, usize)>,
    root: Root,
    room: Arc<Mutex<Option<u64>>>,
    has_wifi: Arc<Mutex<bool>>,
    locked: Shared<Vec<&'static str>>,
    worker: Worker,
    /// What the thread of the music asks of the other.
    orders: Receiver<Message>,
    errands: Sender<Errand>,
    carrier: Carrier,
}

/// A folder that is gone with the test.
struct Root(PathBuf);

impl std::ops::Deref for Root {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

impl Pc {
    fn new(name: &'static str, hub: &Shared<Hub>) -> Self {
        let db = Arc::new(Mutex::new(Db::open_in_memory().unwrap()));
        let root = std::env::temp_dir().join(format!("nemora-service-{}", nemora_core::ids::random()));
        Self::with(name, hub, db, Arc::default(), Root(root))
    }

    /// Nemora started on a library that is there already.
    fn with(name: &'static str, hub: &Shared<Hub>, db: Shared<Db>, secret: Shared<Option<String>>, root: Root) -> Self {
        let (told, page) = (Arc::default(), Arc::new(OnceLock::new()));
        let (room, has_wifi, locked) = (Arc::default(), Arc::new(Mutex::new(true)), Arc::default());
        let house = House {
            name,
            root: root.to_path_buf(),
            room: Arc::clone(&room),
            has_wifi: Arc::clone(&has_wifi),
            locked: Arc::clone(&locked),
            db: Arc::clone(&db),
            secret: Arc::clone(&secret),
            told: Arc::clone(&told),
            page: Arc::clone(&page),
        };
        let (asked, stored) = (Arc::clone(hub), Arc::clone(hub));
        let github = GitHub::new(move |request| asked.lock().unwrap().answer(request));
        let open: Open =
            Box::new(move |_, token| Box::new(Shelf { hub: Arc::clone(&stored), token: token.to_owned(), seen: None }));
        let ((asks, orders), (errands, sent)) = (channel(), channel());
        let mut worker = Worker::new(Arc::new(house), github, open, errands.clone());
        let pieces = Arc::clone(hub);
        let open: OpenMusic = Box::new(move |_, token| {
            Box::new(music::Shelf(Shelf { hub: Arc::clone(&pieces), token: token.to_owned(), seen: None }))
        });
        let mut carrier = Carrier::new(&worker, open, asks, sent);
        carrier.now = || CLOCK.get();
        carrier.begin_at(CLOCK.get());
        page.set(Arc::clone(&worker.status)).unwrap();
        worker.now = || CLOCK.get();
        worker.rhythm = Rhythm::new(CLOCK.get(), 0, 5_000);
        Self { name, db, secret, told, root, room, has_wifi, locked, worker, orders, errands, carrier }
    }

    fn again(self, hub: &Shared<Hub>) -> Self {
        Self::with(self.name, hub, self.db, self.secret, self.root)
    }

    fn status(&self) -> Status {
        self.worker.status.lock().unwrap().clone()
    }

    /// Lets it work by itself.
    fn run(&mut self, ms: i64) {
        for _ in 0..ms / 5_000 {
            wait(5_000);
            self.worker.step();
            self.carry();
        }
    }

    /// Both threads until neither has a word for the other.
    fn carry(&mut self) {
        loop {
            self.carrier.hear();
            self.carrier.step();
            let mut is_asked = false;
            while let Ok(message) = self.orders.try_recv() {
                assert!(matches!(message, Message::Carried));
                self.worker.carried();
                is_asked = true;
            }
            if !is_asked {
                return;
            }
        }
    }

    /// As the page asks for it.
    fn ask(&mut self, order: Order) {
        self.errands.send(Errand::Order(order.clone())).unwrap();
        self.worker.obey(order);
        self.carry();
    }

    fn join(&mut self) {
        self.worker.obey(Order::SignIn);
        self.run(5_000);
        self.worker.obey(Order::Join);
        assert_eq!((self.status().stage, self.status().problem), (Stage::On, None));
    }

    fn create(&self, playlist: &str) {
        playlists::create(&self.db.lock().unwrap(), playlist).unwrap();
    }

    fn playlists(&self) -> Vec<String> {
        let mut names: Vec<_> =
            playlists::list(&self.db.lock().unwrap()).unwrap().into_iter().map(|p| p.name).collect();
        names.sort();
        names
    }
}

fn hub() -> Shared<Hub> {
    CLOCK.set(1_800_000_000_000);
    Arc::new(Mutex::new(Hub {
        word: Some("yes"),
        repositories: vec![("listener/nemora-vault", true)],
        ..Hub::default()
    }))
}

#[test]
fn from_the_first_click_to_two_devices_that_follow_each_other() {
    let hub = hub();
    (hub.lock().unwrap().word, hub.lock().unwrap().repositories) = (None, Vec::new());
    let mut a = Pc::new("A", &hub);
    a.create("Road");
    assert_eq!(a.status().stage, Stage::Off);

    a.worker.obey(Order::SignIn);
    let page = "https://github.com/login/device".to_owned();
    assert_eq!(a.status().stage, Stage::Code { code: "WDJB-MJHT".into(), page });
    a.run(MINUTE);
    assert!(matches!(a.status().stage, Stage::Code { .. }), "it waits for the user");
    hub.lock().unwrap().word = Some("yes");
    a.run(5_000);
    assert!(matches!(a.status().stage, Stage::Choosing { repositories, .. } if repositories.is_empty()));
    assert_eq!(a.status().login.as_deref(), Some("listener"));

    // The user makes a repository and gives access to it.
    hub.lock().unwrap().repositories = vec![("listener/nemora-vault", true)];
    a.run(5_000);
    let Stage::Meeting { seen: Some(seen) } = a.status().stage else { panic!("{:?}", a.status()) };
    assert!(seen.is_empty && seen.came.is_empty() && seen.went["doc"] == 1, "{seen:?}");
    assert!(hub.lock().unwrap().states.is_empty(), "nothing goes out before a yes");
    a.worker.obey(Order::Join);
    let status = a.status();
    assert_eq!((status.stage, status.past.len(), status.synced_at), (Stage::On, 1, Some(CLOCK.get())));
    assert_eq!(a.told.lock().unwrap().0, 1, "the library was copied aside");

    let mut b = Pc::new("B", &hub);
    b.create("Home");
    b.worker.obey(Order::SignIn);
    b.run(5_000);
    let Stage::Meeting { seen: Some(seen) } = b.status().stage else { panic!("{:?}", b.status()) };
    assert_eq!((seen.devices[0].name.as_str(), seen.came["doc"], seen.went["doc"]), ("A", 1, 1));
    assert_eq!(b.playlists(), ["Home"]);
    b.worker.obey(Order::Join);
    assert_eq!(b.playlists(), ["Home", "Road"]);
    assert_eq!(b.told.lock().unwrap().1, 1);
    assert_eq!(b.status().devices.iter().map(|d| d.name.as_str()).collect::<Vec<_>>(), ["A"]);

    // By themselves from now on.
    a.run(6 * MINUTE);
    assert_eq!(a.playlists(), ["Home", "Road"]);
    a.create("Sea");
    a.run(MINUTE + 10_000);
    b.run(5 * MINUTE + 5_000);
    assert_eq!(b.playlists(), ["Home", "Road", "Sea"]);
    let states = hub.lock().unwrap().states.len();
    a.run(20 * MINUTE);
    b.run(20 * MINUTE);
    assert_eq!(hub.lock().unwrap().states.len(), states, "nothing is new, nothing is written");

    // Another start goes on where this one stopped.
    a.create("Night");
    let mut a = a.again(&hub);
    assert_eq!((a.status().stage, a.status().login.as_deref()), (Stage::On, Some("listener")));
    a.run(5_000);
    assert_eq!(hub.lock().unwrap().states.len(), states + 1);

    a.worker.obey(Order::Leave);
    assert_eq!((a.status().stage, a.status().login, a.status().repository), (Stage::Off, None, None));
    assert!(a.secret.lock().unwrap().is_none() && a.playlists().len() == 4);
}

#[test]
fn a_token_that_ends_is_exchanged_and_one_that_is_lost_asks_for_the_user() {
    let hub = hub();
    hub.lock().unwrap().holds = 8 * 3600;
    let mut a = Pc::new("A", &hub);
    a.join();
    let first = a.secret.lock().unwrap().clone();
    wait(8 * 3600 * 1000);
    a.create("Road");
    a.worker.obey(Order::Sync);
    assert_eq!((a.status().problem, hub.lock().unwrap().states.len()), (None, 2));
    assert_ne!(*a.secret.lock().unwrap(), first, "the new one is kept: the old is good for nothing");

    // Signed out on GitHub: neither the token nor its renewal is taken.
    hub.lock().unwrap().tokens.clear();
    a.worker.obey(Order::Sync);
    assert_eq!((a.status().stage, a.status().problem), (Stage::On, Some(Problem::SignIn)));
    hub.lock().unwrap().asked.clear();
    a.run(30 * MINUTE);
    assert!(hub.lock().unwrap().asked.is_empty(), "GitHub is not asked in vain");
    let mut a = a.again(&hub);
    assert_eq!(a.status().problem, Some(Problem::SignIn));
    a.create("Sea");
    a.worker.obey(Order::SignIn);
    a.run(5_000);
    assert_eq!((a.status().stage, a.status().problem), (Stage::On, None));
    assert_eq!(hub.lock().unwrap().states.len(), 3);
}

#[test]
fn what_is_open_to_all_or_holds_something_else_is_not_taken() {
    let hub = hub();
    hub.lock().unwrap().repositories = vec![("listener/site", false)];
    let mut a = Pc::new("A", &hub);
    a.worker.obey(Order::SignIn);
    a.run(5_000);
    a.worker.obey(Order::Choose("listener/site".into()));
    assert!(matches!(a.status().stage, Stage::Choosing { repositories, .. } if repositories.len() == 1));

    hub.lock().unwrap().repositories = vec![("listener/work", true)];
    hub.lock().unwrap().states = vec![BTreeMap::from([("main.rs".to_owned(), b"fn main() {}".to_vec())])];
    a.run(5_000);
    assert_eq!(a.status().problem, Some(Problem::NotOurs));
    a.run(MINUTE);
    assert!(matches!(a.status().stage, Stage::Choosing { .. }) && a.status().problem == Some(Problem::NotOurs));
    assert_eq!(hub.lock().unwrap().states.len(), 1);
    a.worker.obey(Order::Cancel);
    assert_eq!((a.status().stage, a.status().problem, a.secret.lock().unwrap().is_none()), (Stage::Off, None, true));
}

#[test]
fn a_no_and_a_code_that_ended_are_told() {
    let hub = hub();
    let mut a = Pc::new("A", &hub);
    for (word, problem) in [("access_denied", Problem::Denied), ("expired_token", Problem::TooLate)] {
        hub.lock().unwrap().word = Some(word);
        a.worker.obey(Order::SignIn);
        assert_eq!(a.status().problem, None);
        a.run(5_000);
        assert_eq!((a.status().stage, a.status().problem), (Stage::Off, Some(problem)));
    }
}

#[test]
fn without_a_network_it_tries_later_and_nothing_is_lost() {
    let hub = hub();
    let mut a = Pc::new("A", &hub);
    a.join();
    a.create("Road");
    hub.lock().unwrap().is_away = true;
    a.run(3 * MINUTE);
    assert!(matches!(a.status().problem, Some(Problem::Away(_))));
    hub.lock().unwrap().is_away = false;
    a.worker.obey(Order::Woke);
    a.run(5_000);
    assert_eq!((a.status().problem, hub.lock().unwrap().states.len()), (None, 2));

    // Without the automatic it does nothing by itself.
    a.worker.obey(Order::SetAutomatic(false));
    a.create("Sea");
    a.run(60 * MINUTE);
    assert_eq!(hub.lock().unwrap().states.len(), 2);
    a.worker.obey(Order::Look);
    assert_eq!(a.status().seen.unwrap().went["doc"], 1);
    a.worker.obey(Order::Sync);
    assert_eq!((hub.lock().unwrap().states.len(), a.status().seen), (3, None));
}

#[test]
fn what_came_is_shown_at_once_though_the_connection_broke_after_it() {
    let hub = hub();
    let (mut a, mut b) = (Pc::new("A", &hub), Pc::new("B", &hub));
    a.join();
    b.join();
    a.create("Road");
    a.worker.obey(Order::Sync);
    b.create("Sea");
    hub.lock().unwrap().is_deaf = true;
    let times = b.told.lock().unwrap().1;
    b.worker.obey(Order::Sync);
    assert!(matches!(b.status().problem, Some(Problem::Away(_))));
    assert_eq!((b.told.lock().unwrap().1, b.playlists().len()), (times + 1, 2));

    hub.lock().unwrap().is_deaf = false;
    b.worker.obey(Order::Sync);
    let latest = &b.status().past[0];
    assert_eq!((latest.came["doc"], latest.went["doc"]), (1, 1), "the journal has it once");
    assert_eq!(b.told.lock().unwrap().1, times + 1);
}

#[test]
fn a_phone_in_a_pocket_only_sends_and_one_that_is_put_down_asks_for_nothing() {
    let hub = hub();
    let (mut a, mut b) = (Pc::new("A", &hub), Pc::new("B", &hub));
    a.join();
    b.join();
    let states = || hub.lock().unwrap().states.len();
    b.worker.obey(Order::Hidden);
    a.create("Road");
    a.worker.obey(Order::Sync);
    let before = states();
    b.run(20 * MINUTE);
    assert_eq!(b.playlists(), [""; 0], "nobody looks");
    b.create("Sea");
    b.run(2 * MINUTE);
    assert_eq!((states(), b.playlists().len()), (before + 1, 2), "what goes out brings the rest along");

    // Put down: everything goes at once, and then nothing happens.
    b.create("Night");
    assert!(!b.worker.rest());
    assert_eq!(states(), before + 2);
    b.create("Home");
    b.run(60 * MINUTE);
    assert_eq!(states(), before + 2);
    // Without a network it waits for a better moment, and is not lost.
    hub.lock().unwrap().is_away = true;
    assert!(b.worker.rest());
    hub.lock().unwrap().is_away = false;
    assert!(!b.worker.rest());
    assert_eq!(states(), before + 3);

    a.create("Rain");
    a.worker.obey(Order::Sync);
    wait(MINUTE);
    b.worker.obey(Order::Woke);
    assert!(b.playlists().contains(&"Rain".to_owned()), "back at the screen it asks at once");

    // Only the user can mend this, so nothing waits for a better moment.
    hub.lock().unwrap().tokens.clear();
    b.create("Dawn");
    assert!(!b.worker.rest());
    assert_eq!(b.status().problem, Some(Problem::SignIn));
}

#[test]
fn kinds_are_told_by_the_names_the_user_knows() {
    let counts = [("song", 2), ("play", 3), ("day", 4), ("lost", 1)].map(|(kind, n)| (kind.to_owned(), n));
    assert_eq!(named(&counts.into()), [("plays", 7), ("songs", 3)]);
}

#[test]
fn the_last_sync_goes_out_before_the_application() {
    let hub = hub();
    let mut a = Pc::new("A", &hub);
    a.join();
    a.create("Road");
    let (orders, asked) = channel();
    let status = Arc::clone(&a.worker.status);
    let cloud = Cloud { orders, errands: a.errands.clone(), status };
    let (worker, carrier) = (a.worker, a.carrier);
    let threads = [std::thread::spawn(move || worker.run(&asked)), std::thread::spawn(move || carrier.run())];
    cloud.finish(Duration::from_secs(10));
    for thread in threads {
        thread.join().unwrap();
    }
    assert_eq!(hub.lock().unwrap().states.len(), 2);
}
