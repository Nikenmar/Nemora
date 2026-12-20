//! What an entity does by the clock: a step at a steady pace, and a wait for the user to be still.

use std::cell::Cell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::{App, Context, Global, Task};

/// The longest step: after a hitch what moves goes on, it does not jump.
const LONGEST: f64 = 0.25;

/// The moment every ticker counts its steps from: tickers of one pace step together, and the
/// window draws what they move in one frame instead of one frame each.
struct Beat(Instant);

impl Global for Beat {}

/// How long from `now` to the next step of a clock that steps every `pace` from `beat`.
fn until_next_step(beat: Instant, now: Instant, pace: Duration) -> Duration {
    let pace = pace.as_nanos().max(1);
    let into = now.saturating_duration_since(beat).as_nanos() % pace;
    Duration::from_nanos(u64::try_from(pace - into).unwrap_or(u64::MAX))
}

/// Steps of an entity at a steady pace, while there is something to move.
#[derive(Default)]
pub struct Ticker {
    task: Option<Task<()>>,
    last: Option<Instant>,
}

impl Ticker {
    /// Calls `tick` every `pace` while `is_on`, on the beat every ticker keeps.
    pub fn run<T: 'static>(
        &mut self,
        is_on: bool,
        pace: Duration,
        tick: fn(&mut T, &mut Context<T>),
        cx: &mut Context<T>,
    ) {
        if !is_on {
            *self = Self::default();
        } else if self.task.is_none() {
            let beat = match cx.try_global::<Beat>() {
                Some(beat) => beat.0,
                None => {
                    let now = cx.background_executor().now();
                    cx.set_global(Beat(now));
                    now
                }
            };
            self.task = Some(cx.spawn(async move |entity, cx| {
                loop {
                    let now = cx.background_executor().now();
                    cx.background_executor().timer(until_next_step(beat, now, pace)).await;
                    if entity.update(cx, tick).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// The seconds since it was last asked; 0 the first time after a rest.
    pub fn elapsed(&mut self, cx: &App) -> f64 {
        let now = cx.background_executor().now();
        self.last.replace(now).map_or(0.0, |last| (now - last).as_secs_f64().min(LONGEST))
    }
}

/// Waits until nothing has been touched for a while. One wait serves any number of touches: the
/// mouse sends hundreds a second.
#[derive(Default)]
pub struct Stillness {
    /// When it was last touched; none while nothing is waited for.
    touched: Rc<Cell<Option<Instant>>>,
    waiting: Option<Task<()>>,
}

impl Stillness {
    /// Counts from now again; `then` is called `after` the last touch.
    pub fn touch<T: 'static>(&mut self, after: Duration, then: fn(&mut T, &mut Context<T>), cx: &mut Context<T>) {
        if self.touched.replace(Some(cx.background_executor().now())).is_some() {
            return;
        }
        let touched = Rc::clone(&self.touched);
        self.waiting = Some(cx.spawn(async move |entity, cx| {
            while let Some(last) = touched.get() {
                let still = cx.background_executor().now() - last;
                if still < after {
                    cx.background_executor().timer(after - still).await;
                    continue;
                }
                touched.set(None);
                let _ = entity.update(cx, then);
            }
        }));
    }

    /// Waits no longer.
    pub fn stop(&mut self) {
        self.touched.set(None);
        self.waiting = None;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui_kit::{AppContext, Context, TestAppContext};

    use super::{Stillness, Ticker, until_next_step};

    #[derive(Default)]
    struct Counter {
        ticker: Ticker,
        stillness: Stillness,
        count: usize,
    }

    impl Counter {
        fn count(&mut self, _: &mut Context<Self>) {
            self.count += 1;
        }

        fn touch(&mut self, cx: &mut Context<Self>) {
            self.stillness.touch(Duration::from_secs(4), Self::count, cx);
        }
    }

    #[gpui_kit::test]
    fn the_user_is_still_once_after_the_last_touch(cx: &mut TestAppContext) {
        let counter = cx.new(|_| Counter::default());
        let pass = |cx: &mut TestAppContext, seconds| {
            cx.executor().advance_clock(Duration::from_secs(seconds));
            cx.run_until_parked();
            counter.read_with(cx, |counter, _| counter.count)
        };
        counter.update(cx, Counter::touch);
        assert_eq!(pass(cx, 3), 0);
        counter.update(cx, Counter::touch);
        assert_eq!(pass(cx, 3), 0);
        assert_eq!(pass(cx, 1), 1);
        assert_eq!(pass(cx, 60), 1);
        counter.update(cx, Counter::touch);
        counter.update(cx, |counter, _| counter.stillness.stop());
        assert_eq!(pass(cx, 60), 1);
        counter.update(cx, Counter::touch);
        assert_eq!(pass(cx, 4), 2);
    }

    #[test]
    fn tickers_of_one_pace_step_together() {
        let beat = std::time::Instant::now();
        let pace = Duration::from_millis(33);
        let at = |ms| beat + Duration::from_millis(ms);
        assert_eq!(until_next_step(beat, at(0), pace), pace);
        assert_eq!(until_next_step(beat, at(10), pace), Duration::from_millis(23));
        assert_eq!(until_next_step(beat, at(40), pace), Duration::from_millis(26));
        // A ticker started between two steps waits for the next one of the others.
        assert_eq!(at(40) + until_next_step(beat, at(40), pace), at(66));
    }

    #[gpui_kit::test]
    fn it_ticks_only_while_it_is_on(cx: &mut TestAppContext) {
        let counter = cx.new(|_| Counter::default());
        let run = |cx: &mut TestAppContext, is_on| {
            counter.update(cx, |counter, cx| {
                counter.ticker.run(is_on, Duration::from_millis(10), Counter::count, cx);
            });
            for _ in 0..3 {
                cx.executor().advance_clock(Duration::from_millis(10));
                cx.run_until_parked();
            }
            counter.read_with(cx, |counter, _| counter.count)
        };
        assert_eq!(run(cx, true), 3);
        assert_eq!(run(cx, true), 6);
        assert_eq!(run(cx, false), 6);
    }
}
