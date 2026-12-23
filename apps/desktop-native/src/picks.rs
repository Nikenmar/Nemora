//! What Nemora picks for the user: the mix of the day and the smart lists, the same for every page
//! that shows them (`other/forYou.ts`).

use gpui_kit::{Context, Entity};
use nemora_app::for_you::ForYou;
use nemora_core::smartlists::{List, Mix, SmartList};

use crate::data;
use crate::deck::Deck;
use crate::shelf::{Changed, Shelf};

/// The name the view calls a list by, as its words are called too.
pub fn name_of(list: List) -> &'static str {
    match list {
        List::Rediscover => "rediscover",
        List::OnRepeat => "onRepeat",
        List::CaughtYou => "caughtYou",
        List::ThisHour => "thisHour",
        List::Energetic => "energetic",
        List::Calm => "calm",
        List::NeverHeard => "neverHeard",
    }
}

/// Whoever shows them observes this entity.
pub struct Picks {
    deck: Entity<Deck>,
    kept: ForYou,
    /// The day whose mix is shown; one of the day before is not, while this one is made.
    today: String,
    /// The mix and the lists of a profile that is only read.
    saved: Option<Mix>,
    saved_lists: Vec<SmartList>,
    is_making: bool,
    /// The mix, and the lists, were read, or could not be.
    is_mix_read: bool,
    are_lists_read: bool,
}

impl Picks {
    pub fn new(deck: &Entity<Deck>, shelf: &Entity<Shelf>, cx: &mut Context<Self>) -> Self {
        cx.subscribe(shelf, |picks, _, Changed(batch), _| {
            if batch.songs_structural || batch.song_listening || batch.song_likes || batch.blacklist {
                picks.kept.songs_changed();
            }
        })
        .detach();
        Self {
            deck: deck.clone(),
            kept: ForYou::default(),
            today: String::new(),
            saved: None,
            saved_lists: Vec::new(),
            is_making: false,
            is_mix_read: false,
            are_lists_read: false,
        }
    }

    pub fn mix(&self) -> Option<&Mix> {
        self.kept.mix().filter(|mix| mix.day == self.today).or(self.saved.as_ref())
    }

    pub fn list(&self, name: &str) -> Option<&SmartList> {
        self.lists().find(|(there, _)| *there == name).map(|(_, list)| list)
    }

    /// The lists there are, with their names.
    pub fn lists(&self) -> impl Iterator<Item = (&'static str, &SmartList)> {
        self.kept.lists().unwrap_or(&self.saved_lists).iter().map(|list| (name_of(list.id), list))
    }

    /// Whether another mix is being made for the user.
    pub fn is_making(&self) -> bool {
        self.is_making
    }

    /// Whether it is known by now what there is under this name.
    pub fn is_read(&self, name: &str) -> bool {
        if name == "mix" { self.is_mix_read } else { self.are_lists_read }
    }

    /// The mix of today is to be shown.
    pub fn load_mix(&mut self, cx: &mut Context<Self>) {
        let deck = self.deck.read(cx);
        let Some(live) = deck.live() else {
            if !self.is_mix_read {
                self.saved = data::kept_mix(deck.profile());
                self.is_mix_read = true;
                cx.notify();
            }
            return;
        };
        self.today = nemora_shell::clock::local_day();
        let Some(question) = self.kept.load_mix(&self.today, deck.bar().weighs) else { return };
        let asked = live.mix_of_day(&question, cx);
        cx.spawn(async move |picks, cx| {
            let mix = asked.await.inspect_err(|error| log::warn!("the mix of the day: {error}")).ok();
            let _ = picks.update(cx, |picks, cx| {
                picks.kept.mix_read(question, mix);
                picks.is_mix_read = true;
                cx.notify();
            });
        })
        .detach();
    }

    /// The user wants another mix for today.
    pub fn new_mix(&mut self, cx: &mut Context<Self>) {
        let deck = self.deck.read(cx);
        let Some(live) = deck.live().filter(|_| !self.is_making) else { return };
        self.today = nemora_shell::clock::local_day();
        let question = self.kept.new_mix(&self.today, deck.bar().weighs);
        let asked = live.mix_of_day(&question, cx);
        self.is_making = true;
        cx.notify();
        cx.spawn(async move |picks, cx| {
            let mix = asked.await.inspect_err(|error| log::warn!("another mix of the day: {error}")).ok();
            let _ = picks.update(cx, |picks, cx| {
                picks.kept.mix_read(question, mix);
                (picks.is_making, picks.is_mix_read) = (false, true);
                cx.notify();
            });
        })
        .detach();
    }

    /// The smart lists are to be shown.
    pub fn load_lists(&mut self, cx: &mut Context<Self>) {
        let deck = self.deck.read(cx);
        let Some(live) = deck.live() else {
            if !self.are_lists_read {
                self.saved_lists = data::smart_lists(deck.profile()).unwrap_or_default();
                self.are_lists_read = true;
                cx.notify();
            }
            return;
        };
        let Some(question) = self.kept.load_lists(deck.bar().weighs) else { return };
        let asked = live.smart_lists(&question, cx);
        cx.spawn(async move |picks, cx| {
            let lists = asked.await.inspect_err(|error| log::warn!("the smart lists: {error}")).ok();
            let _ = picks.update(cx, |picks, cx| {
                picks.kept.lists_read(question, lists);
                picks.are_lists_read = true;
                cx.notify();
            });
        })
        .detach();
    }
}
