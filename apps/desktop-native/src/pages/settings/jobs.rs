//! The jobs that go through the whole library in the background, and how far they got.

use std::time::Duration;

use gpui_kit::*;

use super::Saved;
use crate::css::{css, css_line, tw};
use crate::primitives::tabular;
use crate::theme::Tokens;

/// How often a running job is asked how far it got.
const PACE: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Job {
    /// The energy of every song, which Smart Shuffle's flow goes by.
    Energy,
    /// Lyrics for every song that has none.
    Lyrics,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Progress {
    pub done: i64,
    pub total: i64,
    pub is_running: bool,
    /// What stopped it.
    pub error: Option<String>,
}

impl Progress {
    pub fn of((done, total): (i64, i64)) -> Self {
        Self { done, total, ..Self::default() }
    }
}

impl Saved {
    /// Starts or stops a job, or only asks how far it got.
    fn ask_job(&self, job: Job, start: Option<bool>, cx: &App) -> Option<Task<Result<Progress, String>>> {
        let live = self.parts().live(cx)?;
        Some(match job {
            Job::Energy => {
                let asked = live.energy(start, cx);
                cx.foreground_executor().spawn(async move {
                    let now = asked.await?;
                    Ok(Progress { done: now.analysed, total: now.total, is_running: now.running, error: None })
                })
            }
            Job::Lyrics => {
                let asked = live.lyrics_library(start, cx);
                cx.foreground_executor().spawn(async move {
                    let now = asked.await?;
                    Ok(Progress { done: now.done, total: now.total, is_running: now.running, error: now.error })
                })
            }
        })
    }

    /// Starts or stops a job, whatever becomes of the page, and follows it from then on.
    pub fn run_job(&mut self, job: Job, is_start: bool, cx: &mut Context<Self>) {
        let Some(asked) = self.ask_job(job, Some(is_start), cx) else { return };
        cx.spawn(async move |saved, cx| {
            if let Err(error) = asked.await {
                log::warn!("{job:?}: {error}");
            }
            let _ = saved.update(cx, |saved, cx| saved.follow_job(job, cx));
        })
        .detach();
    }

    /// Asks how far a job got, again and again while it runs.
    pub fn follow_job(&mut self, job: Job, cx: &mut Context<Self>) {
        self.follows[job as usize] = cx.spawn(async move |saved, cx| {
            loop {
                let Ok(Some(asked)) = saved.update(cx, |saved, cx| saved.ask_job(job, None, cx)) else { return };
                let Ok(now) = asked.await else { return };
                let is_running = now.is_running;
                let told = saved.update(cx, |saved, cx| {
                    if saved.jobs[job as usize].as_ref() != Some(&now) {
                        saved.jobs[job as usize] = Some(now);
                        cx.notify();
                    }
                });
                if told.is_err() || !is_running {
                    return;
                }
                cx.background_executor().timer(PACE).await;
            }
        });
    }
}

/// Small grey words under a setting that tell of it, in line with its description.
pub fn aside(t: &Tokens) -> Div {
    tabular(div()).ml(tw(8.0)).mt(tw(1.0)).text_size(css(12.0)).line_height(css_line(16.0)).text_color(t.ink_dim)
}
