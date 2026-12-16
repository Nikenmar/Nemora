//! The games' own voice (`nemora_audio::excerpt`), apart from the player: a thread that opens the
//! device with the first song and lets it go when nothing has played for a while.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use async_channel::Receiver;
use nemora_audio::excerpt::{Command, Event, Player};

/// Opens the voice, which reports to the function given.
pub type OpenVoice = Arc<dyn Fn(Box<dyn Fn(Event) + Send>) -> Result<Player, String> + Send + Sync>;

/// The default device.
pub fn device() -> OpenVoice {
    Arc::new(Player::open)
}

/// The device is let go after this long without a song.
const IDLE: Duration = Duration::from_secs(5);
/// The place in the song is told no more often than this.
const STEP: Duration = Duration::from_millis(16);

/// What is asked of the voice.
pub enum Order {
    Start {
        token: u64,
        path: PathBuf,
        start: f64,
        length: Option<f64>,
    },
    /// 0 to 100, and whether nothing is to be heard at all.
    Volume(f64, bool),
    Stop,
}

/// The voice. It falls silent and goes when this is dropped.
pub struct Voice(mpsc::Sender<Order>);

impl Voice {
    /// What comes of the orders is told on the channel.
    pub fn new(open: OpenVoice) -> (Self, Receiver<Event>) {
        let (orders, asked) = mpsc::channel();
        let (hand, events) = async_channel::unbounded();
        let booth = Booth { open, hand, player: None, volume: (100.0, false), state: Arc::default() };
        let spawned = std::thread::Builder::new().name("nemora-games".into()).spawn(move || booth.run(&asked));
        if let Err(error) = spawned {
            log::warn!("the games have no voice: {error}");
        }
        (Self(orders), events)
    }

    pub fn order(&self, order: Order) {
        let _ = self.0.send(order);
    }
}

/// What the voice has come to, as its own thread tells it.
#[derive(Default)]
struct State {
    is_playing: AtomicBool,
    /// It failed: the device may be gone, so the next song opens it again.
    has_failed: AtomicBool,
}

struct Booth {
    open: OpenVoice,
    hand: async_channel::Sender<Event>,
    player: Option<Player>,
    volume: (f64, bool),
    state: Arc<State>,
}

impl Booth {
    fn run(mut self, asked: &mpsc::Receiver<Order>) {
        loop {
            match asked.recv_timeout(IDLE) {
                Ok(Order::Start { token, path, start, length }) => {
                    if let Err(message) = self.start(Command::Start { token, path, start, length }) {
                        let _ = self.hand.try_send(Event::Error { token, message });
                    }
                }
                Ok(Order::Volume(percent, muted)) => {
                    self.volume = (percent, muted);
                    self.send(Command::Volume { percent, muted });
                }
                Ok(Order::Stop) => self.send(Command::Stop),
                Err(RecvTimeoutError::Timeout) if !self.state.is_playing.load(Ordering::SeqCst) => self.player = None,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    fn start(&mut self, song: Command) -> Result<(), String> {
        if self.state.has_failed.swap(false, Ordering::SeqCst) {
            self.player = None;
        }
        if self.player.is_none() {
            let player = (self.open)(self.report())?;
            player.send(Command::Volume { percent: self.volume.0, muted: self.volume.1 })?;
            self.player = Some(player);
        }
        self.state.is_playing.store(true, Ordering::SeqCst);
        self.player.as_ref().map_or(Ok(()), |player| player.send(song))
    }

    fn send(&self, command: Command) {
        if let Some(player) = &self.player
            && let Err(error) = player.send(command)
        {
            self.state.has_failed.store(true, Ordering::SeqCst);
            log::warn!("the games' voice: {error}");
        }
    }

    fn report(&self) -> Box<dyn Fn(Event) + Send> {
        let (hand, state) = (self.hand.clone(), Arc::clone(&self.state));
        let told = Mutex::new(Instant::now());
        Box::new(move |event| {
            match event {
                Event::Started { .. } => state.is_playing.store(true, Ordering::SeqCst),
                Event::Ended { .. } | Event::Stopped { .. } => state.is_playing.store(false, Ordering::SeqCst),
                Event::Error { .. } => {
                    state.is_playing.store(false, Ordering::SeqCst);
                    state.has_failed.store(true, Ordering::SeqCst);
                }
                Event::Position { .. } => {
                    let mut told = told.lock().unwrap_or_else(PoisonError::into_inner);
                    if told.elapsed() < STEP {
                        return;
                    }
                    *told = Instant::now();
                }
                Event::Seeked { .. } => {}
            }
            let _ = hand.try_send(event);
        })
    }
}
