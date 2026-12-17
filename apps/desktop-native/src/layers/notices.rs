//! `NotificationPanel/`: the notices over the page's lower right corner, the newest on top. Which of
//! them show and what the core's messages say is `nemora_app::notices`; here are their time and look.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::notices::{DEFAULT_DURATION, Message, MessageGate, MessageReader, Notice, NoticeButton, Notices};
use nemora_app::playback::Told;
use nemora_i18n::Options;

use super::shadow_float;
use crate::css::{css, css_line, tw};
use crate::motion::{self, CLEAR, Curve, PLAIN, Timing, appear, between, from_below, ms, shifted};
use crate::primitives::{Button, Size, Variant, glyph, icon};
use crate::theme::Tokens;
use crate::words::Words;

/// `disappear-to-bottom`.
const GOES: Timing = Timing::new(ms(160), Curve::Ease);

/// A notice of the player.
pub fn of_player(told: &Told, words: &Words) -> Notice {
    let error = |id: &str, text: SharedString| Notice::new(id, text).icon("error");
    let lasting = |id: &str, key: &str, millis| {
        let mut notice = Notice::new(id, words.t(key));
        notice.duration = Some(Duration::from_millis(millis));
        notice
    };
    match told {
        Told::NoSongToPlay => error("noSongToPlay", words.t("notifications.selectASongToPlay")),
        Told::CouldNotBePlayed { title } => {
            let options = Options::new().text("title", title);
            error("playbackFailed", words.with("notifications.songCouldNotBePlayed", &options))
        }
        Told::StoppedByDeletion => {
            lasting("songPausedOnDelete", "notifications.playbackPausedDueToSongDeletion", 7_500)
        }
        Told::SmartShuffleOn => lasting("tierShuffleOn", "player.tierShuffleOn", 4_000),
        Told::SmartShuffleNeedsSongs => lasting("tierShuffleEmpty", "player.tierShuffleEmpty", 5_000),
        Told::SmartShuffleNeedsTierlist => lasting("tierShuffleNoInfluence", "player.tierShuffleNoInfluence", 6_000),
    }
}

/// The notices on screen. It emits a notice's [`NoticeButton`] when it is pressed.
pub struct NoticeBoard {
    notices: Notices,
    /// Takes each notice away when its time is over.
    leaving: HashMap<String, Task<()>>,
    /// Those on their way out, since when. They keep their places until they are gone.
    going: HashMap<String, Instant>,
    reader: MessageReader,
    gate: MessageGate,
    /// The moment the gate counts its time from.
    begun: Instant,
    waking: Option<Task<()>>,
}

impl EventEmitter<NoticeButton> for NoticeBoard {}

impl NoticeBoard {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            notices: Notices::new(),
            leaving: HashMap::new(),
            going: HashMap::new(),
            reader: MessageReader::new(),
            gate: MessageGate::new(),
            begun: cx.background_executor().now(),
            waking: None,
        }
    }

    /// The notices that stay.
    pub fn shown(&self) -> impl Iterator<Item = &Notice> {
        self.notices.shown().iter().filter(|notice| !self.going.contains_key(&notice.id))
    }

    /// Shows a notice, or changes the one with its id; its time is counted from now again.
    pub fn show(&mut self, notice: Notice, cx: &mut Context<Self>) {
        let (id, duration) = (notice.id.clone(), notice.duration.unwrap_or(DEFAULT_DURATION));
        self.notices.show(notice);
        self.going.remove(&id);
        let is_shown = |id: &String| self.notices.shown().iter().any(|notice| notice.id == *id);
        self.leaving.retain(|id, _| is_shown(id));
        self.going.retain(|id, _| is_shown(id));
        let leave = cx.spawn({
            let id = id.clone();
            async move |board, cx| {
                cx.background_executor().timer(duration).await;
                let _ = board.update(cx, |board, cx| board.remove(&id, cx));
            }
        });
        self.leaving.insert(id, leave);
        cx.notify();
    }

    /// A message of the core: each code speaks at most once in a while.
    pub fn message(&mut self, message: Message, cx: &mut Context<Self>) {
        if let Some(message) = self.gate.offer(self.now(cx), message) {
            self.read(&message, cx);
        }
        self.wake_later(cx);
    }

    pub fn remove(&mut self, id: &str, cx: &mut Context<Self>) {
        cx.notify();
        if motion::is_still(cx) {
            return self.take_away(id);
        }
        if self.shown().all(|notice| notice.id != id) {
            return;
        }
        self.going.insert(id.to_owned(), cx.background_executor().now());
        let gone = cx.spawn({
            let id = id.to_owned();
            async move |board, cx| {
                cx.background_executor().timer(GOES.lasts()).await;
                let _ = board.update(cx, |board, cx| {
                    board.take_away(&id);
                    cx.notify();
                });
            }
        });
        self.leaving.insert(id.to_owned(), gone);
    }

    fn take_away(&mut self, id: &str) {
        self.notices.remove(id);
        self.going.remove(id);
        self.leaving.remove(id);
    }

    fn clear(&mut self, cx: &mut Context<Self>) {
        self.notices = Notices::new();
        self.going.clear();
        self.leaving.clear();
        cx.notify();
    }

    fn now(&self, cx: &App) -> Duration {
        cx.background_executor().now().duration_since(self.begun)
    }

    fn read(&mut self, message: &Message, cx: &mut Context<Self>) {
        let notice = self.reader.read(cx.global::<Words>().catalog(), &message.code, message.data.as_ref());
        self.show(notice, cx);
    }

    fn wake_later(&mut self, cx: &mut Context<Self>) {
        self.waking = self.gate.wakes_at().map(|at| {
            let wait = at.saturating_sub(self.now(cx));
            cx.spawn(async move |board, cx| {
                cx.background_executor().timer(wait).await;
                let _ = board.update(cx, |board, cx| {
                    for message in board.gate.wake(board.now(cx)) {
                        board.read(&message, cx);
                    }
                    board.wake_later(cx);
                });
            })
        });
    }

    /// The notice on its way in, at its place, or on its way out.
    fn moving(&self, notice: &Notice, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = |part: &str| ElementId::from(SharedString::from(format!("{part}-{}", notice.id)));
        let going = self.going.get(&notice.id).and_then(|since| motion::share(*since, GOES, window, cx));
        let away = shifted(CLEAR, px(0.0), tw(3.0));
        let notice = group(self.notice(notice, cx)).effect(going.map_or(PLAIN, |share| between(PLAIN, away, share)));
        // It rises by two movements at once: the class all of the new has, and its own.
        let springs = shifted(PLAIN, px(0.0), css(10.0));
        appear(
            id("notice-springs"),
            springs,
            Timing::new(motion::MEDIUM, Curve::Spring),
            from_below(id("notice-in"), notice),
        )
    }

    /// `Notification.tsx`.
    fn notice(&self, notice: &Notice, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let t = cx.global::<Tokens>().clone();
        let name = SharedString::from(notice.id.clone());
        let group = SharedString::from(format!("notice-{name}"));
        let id = |part: &'static str| ElementId::from(SharedString::from(format!("{part}-{name}")));
        let remove = cx.listener({
            let name = name.clone();
            move |board, _: &ClickEvent, _, cx| board.remove(&name, cx)
        });
        let hover = t.ink;
        let close =
            div().absolute().right(tw(1.5)).top(tw(1.5)).invisible().group_hover(group.clone(), |s| s.visible()).child(
                div()
                    .id(id("notice-close"))
                    .size(tw(6.0))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(t.ink_dim)
                    .hover(move |s| s.bg(t.glass_hover).text_color(hover))
                    .child(glyph("close", 16.0, false))
                    .on_click(remove),
            );
        let color = if notice.danger { t.danger } else { t.echo };
        let says = div()
            .flex()
            .items_center()
            .gap(tw(3.0))
            .child(div().flex_none().h(tw(6.0)).flex().items_center().child(icon(
                notice.icon.unwrap_or("info"),
                18.0,
                false,
                color,
            )))
            .child(
                div()
                    .min_w_0()
                    .py(tw(0.5))
                    .text_size(css(13.5))
                    .line_height(css_line(13.5 * 1.375))
                    .child(notice.text.clone()),
            );
        let button = notice.button.map(|button| {
            let press = cx.listener({
                let name = name.clone();
                move |board, _: &ClickEvent, _, cx| {
                    board.remove(&name, cx);
                    cx.emit(button);
                }
            });
            let label = cx.global::<Words>().t(button.label());
            let button = Button::new(id("notice-button")).label(label).icon("sync").size(Size::Small).on_click(press);
            div().flex().justify_end().mt(tw(2.0)).mb(tw(0.5)).child(button)
        });
        // Work under way shows how far it is, anything else how long the notice still stays.
        let under_way = notice.progress.filter(|progress| progress.value != progress.total);
        let bar = div().absolute().left_0().bottom_0().h(css(2.0)).bg(t.echo);
        let bar = match under_way {
            Some(progress) => bar.w(relative((progress.value / progress.total) as f32)).into_any_element(),
            None => {
                let duration = notice.duration.unwrap_or(DEFAULT_DURATION);
                bar.opacity(0.3)
                    .with_animation(id("notice-time"), Animation::new(duration), |bar, over| bar.w(relative(over)))
                    .into_any_element()
            }
        };
        div()
            .id(id("notice"))
            .group(group)
            .occlude()
            .relative()
            .mt(tw(2.0))
            .flex_none()
            .flex()
            .min_h(css(44.0))
            .max_h(tw(32.0))
            .min_w(css(256.0))
            .max_w(css(448.0))
            .overflow_hidden()
            .rounded(css(10.0))
            .border(css(1.0))
            .border_color(t.glass_border)
            .bg(t.surface_3)
            .text_color(t.ink)
            .shadow(vec![shadow_float(&t)])
            .child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .justify_center()
                    .py(tw(2.5))
                    .pl(css(14.0))
                    .pr(tw(9.0))
                    .child(says)
                    .children(button),
            )
            .child(bar)
            .child(close)
    }
}

impl Render for NoticeBoard {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let notices: Vec<_> =
            self.notices.shown().iter().map(|notice| self.moving(notice, window, cx).into_any_element()).collect();
        div().absolute().bottom(tw(5.0)).right(tw(6.0)).max_h_full().flex().flex_col().items_end().when(
            !notices.is_empty(),
            |board| {
                let clear = Button::new("notices-clear")
                    .label(cx.global::<Words>().t("notifications.clearAll"))
                    .icon("close")
                    .variant(Variant::Floating)
                    .size(Size::Small)
                    .on_click(cx.listener(|board, _, _, cx| board.clear(cx)));
                // It hangs over the page: the mouse does not reach what is under it.
                board.child(div().occlude().child(clear)).children(notices)
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{AppContext, Entity, TestAppContext};
    use nemora_app::notices::{Message, Notice};
    use nemora_app::playback::Told;

    use super::{NoticeBoard, of_player};
    use crate::words::Words;

    fn board(cx: &mut TestAppContext) -> Entity<NoticeBoard> {
        cx.set_global(Words::saved(Some("en")));
        cx.new(NoticeBoard::new)
    }

    fn texts(board: &Entity<NoticeBoard>, cx: &mut TestAppContext) -> Vec<String> {
        board.read_with(cx, |board, _| board.shown().map(|notice| notice.text.clone()).collect())
    }

    fn pass(cx: &mut TestAppContext, millis: u64) {
        cx.executor().advance_clock(Duration::from_millis(millis));
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn a_notice_goes_when_its_time_is_over_counted_from_its_last_change(cx: &mut TestAppContext) {
        let board = board(cx);
        board.update(cx, |board, cx| board.show(Notice::new("a", "one"), cx));
        pass(cx, 4_000);
        board.update(cx, |board, cx| board.show(Notice::new("a", "two"), cx));
        pass(cx, 4_000);
        assert_eq!(texts(&board, cx), ["two"]);
        pass(cx, 1_001);
        assert!(texts(&board, cx).is_empty());
    }

    #[gpui_kit::test]
    fn a_code_that_speaks_often_ends_with_its_last_word(cx: &mut TestAppContext) {
        let board = board(cx);
        for code in ["a", "a", "b"] {
            board.update(cx, |board, cx| board.message(Message { code: code.to_owned(), data: None }, cx));
        }
        // A code without words is told as it is.
        assert_eq!(texts(&board, cx), ["b", "a"]);
        board.update(cx, |board, cx| board.remove("a", cx));
        pass(cx, 301);
        assert_eq!(texts(&board, cx), ["a", "b"]);
    }

    #[test]
    fn the_player_says_which_song_failed() {
        let notice = of_player(&Told::CouldNotBePlayed { title: "x".to_owned() }, &Words::saved(Some("en")));
        assert!(notice.text.starts_with("`x` could not be played"), "{}", notice.text);
    }
}
