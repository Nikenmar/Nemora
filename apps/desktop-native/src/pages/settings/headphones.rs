//! `HeadphoneCorrection.tsx`: a profile that evens out the user's headphones. It comes from the AutoEQ
//! list, which is fetched only when the user asks for it, or from a file of theirs.

use std::path::Path;

use gpui_kit::base::input::{InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use nemora_app::sound::Correction;
use nemora_app::store::read_texts;
use nemora_core::autoeq::{self, Headphone};
use nemora_i18n::Options;
use nemora_shell::Host;
use nemora_shell::correction::{Preview, correction_preview, fetch_index, kept_index};
use nemora_shell::native::Native;

use crate::css::{css, css_line, tw};
use crate::parts::Parts;
use crate::playlists::ask_file;
use crate::primitives::link::cut;
use crate::primitives::{Button, Checkbox, TextField, text};
use crate::shelf;
use crate::theme::Tokens;
use crate::words::Words;

/// What the file dialog offers.
const FILES: (&str, &str) = ("ParametricEQ / Equalizer APO", "*.txt");
/// How many headphones are shown of those that match.
const SHOWN: usize = 8;

/// The curve's own space, as the view draws it, and the size it is drawn at.
const WIDE: f64 = 480.0;
const TALL: f64 = 120.0;
const SCALE: f64 = 112.0 / TALL;
/// The greatest gain the curve shows, up and down, in decibels.
const RANGE: f64 = 12.0;

/// What is being fetched.
#[derive(Clone, PartialEq, Eq)]
enum Fetched {
    List,
    /// The profile of the headphones at this path.
    Profile(String),
}

pub struct HeadphoneCorrection {
    parts: Parts,
    correction: Correction,
    /// What the profile does to the sound.
    preview: Option<Preview>,
    /// The headphones there are profiles for, once the user has asked.
    list: Option<Vec<Headphone>>,
    query: Entity<InputState>,
    /// Those of the list that match, by their place in it.
    matches: Vec<usize>,
    fetched: Option<Fetched>,
    error: Option<SharedString>,
    _reading: Task<()>,
}

impl HeadphoneCorrection {
    pub fn new(parts: Parts, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let query = cx.new(|cx| InputState::new(window, cx));
        cx.subscribe(&query, |view, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                view.search(cx);
            }
        })
        .detach();
        cx.observe_global_in::<Words>(window, |view, window, cx| view.name_query(window, cx)).detach();
        let shelf = parts.shelf.clone();
        let mut view = Self {
            parts,
            correction: Correction::default(),
            preview: None,
            list: None,
            query,
            matches: Vec::new(),
            fetched: None,
            error: None,
            _reading: Task::ready(()),
        };
        let read = |reader: &shelf::Reader| {
            let texts = reader.db(read_texts)?;
            Ok(Correction::from_saved(texts.local.get("nemora.correction").map(String::as_str)))
        };
        view._reading = shelf::ask(&mut view, &shelf, cx, read, |view, saved, cx| {
            view.correction = saved.unwrap_or_default();
            if !view.correction.profile.is_empty() {
                match correction_preview(view.correction.profile.clone()) {
                    Ok(preview) => view.preview = Some(preview),
                    Err(error) => view.error = Some(error.into()),
                }
            }
            cx.notify();
        });
        view
    }

    fn keep(&mut self, correction: Correction, cx: &mut Context<Self>) {
        if let Some(live) = self.parts.live(cx) {
            live.set_correction(correction.clone());
            self.correction = correction;
            cx.notify();
        }
    }

    /// Puts a profile on, if it is one.
    fn apply(&mut self, profile: String, name: String, source: String, cx: &mut Context<Self>) -> Result<(), String> {
        self.preview = Some(correction_preview(profile.clone())?);
        self.keep(Correction { is_on: true, name, source, profile }, cx);
        Ok(())
    }

    fn fail(&mut self, key: &str, error: &str, cx: &mut Context<Self>) {
        self.error = Some(cx.global::<Words>().with(key, &Options::new().text("error", error)));
        cx.notify();
    }

    /// Shows the headphones there are profiles for: those of the list fetched before, unless it
    /// `refresh`es.
    fn load(&mut self, refresh: bool, window: &mut Window, cx: &mut Context<Self>) {
        (self.fetched, self.error) = (Some(Fetched::List), None);
        cx.notify();
        let store = self.parts.shelf.read(cx).store().clone();
        let kept = cx.background_spawn(async move {
            if refresh { None } else { store.read(|reader| Ok(kept_index(reader.profile()))).ok().flatten() }
        });
        cx.spawn_in(window, async move |view, cx| {
            let found = match kept.await {
                Some(kept) => Ok(kept),
                None => {
                    let ask = |host: &Native| fetch_index(&host.app().profile);
                    let Ok(asked) = view.update(cx, |view, cx| {
                        view.parts.live(cx).and_then(|live| live.ask_internet("the AutoEQ list", cx, ask))
                    }) else {
                        return;
                    };
                    match asked {
                        Some(asked) => asked.await,
                        None => Err("offline".to_owned()),
                    }
                }
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.fetched = None;
                match found {
                    Ok(list) => {
                        view.list = Some(list);
                        view.name_query(window, cx);
                        view.search(cx);
                    }
                    Err(error) => view.fail("correction.listFailed", &error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The words of the empty search field tell how many headphones there are.
    fn name_query(&self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(list) = &self.list else { return };
        let words = cx.global::<Words>().count("correction.searchPlaceholder", list.len());
        self.query.update(cx, |query, cx| query.set_placeholder(words, window, cx));
    }

    fn search(&mut self, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().to_lowercase();
        let words: Vec<&str> = query.split_whitespace().collect();
        let list = self.list.as_deref().unwrap_or_default();
        let is_match = |headphone: &Headphone| {
            let name = headphone.name.to_lowercase();
            !words.is_empty() && words.iter().all(|word| name.contains(word))
        };
        let matches = list.iter().enumerate().filter(|(_, headphone)| is_match(headphone));
        self.matches = matches.map(|(index, _)| index).take(SHOWN).collect();
        cx.notify();
    }

    /// Fetches the profile of these headphones and puts it on.
    fn pick(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(headphone) = self.list.as_ref().and_then(|list| list.get(index)).cloned() else { return };
        if self.fetched.is_some() {
            return;
        }
        (self.fetched, self.error) = (Some(Fetched::Profile(headphone.path.clone())), None);
        cx.notify();
        let ask = {
            let headphone = headphone.clone();
            move |_: &Native| autoeq::fetch_profile(&headphone)
        };
        let asked = self.parts.live(cx).and_then(|live| live.ask_internet("an AutoEQ profile", cx, ask));
        cx.spawn_in(window, async move |view, cx| {
            let found = match asked {
                Some(asked) => asked.await,
                None => Err("offline".to_owned()),
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.fetched = None;
                let source = match &headphone.rig {
                    Some(rig) => format!("{} ({rig})", headphone.source),
                    None => headphone.source.clone(),
                };
                match found.and_then(|profile| view.apply(profile, headphone.name.clone(), source, cx)) {
                    Ok(()) => {
                        view.query.update(cx, |query, cx| query.set_value("", window, cx));
                        view.search(cx);
                    }
                    Err(error) => view.fail("correction.profileFailed", &error, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for a file of the user's and puts the profile in it on.
    fn import(&mut self, cx: &mut Context<Self>) {
        self.error = None;
        cx.notify();
        let asked = ask_file(&[FILES], cx);
        cx.spawn(async move |view, cx| {
            let Some(file) = asked.await else { return };
            let read = cx.background_spawn({
                let file = file.clone();
                async move { std::fs::read_to_string(&file).map_err(|error| error.to_string()) }
            });
            let read = read.await;
            let _ = view.update(cx, |view, cx| view.take_file(&file, read, cx));
        })
        .detach();
    }

    fn take_file(&mut self, file: &Path, read: Result<String, String>, cx: &mut Context<Self>) {
        let source = cx.global::<Words>().t("correction.imported").to_string();
        if let Err(error) = read.and_then(|profile| self.apply(profile, name_of(file), source, cx)) {
            self.fail("correction.unreadable", &error, cx);
        }
    }

    /// Whose profile it is and what is in it, and its curve.
    fn profile(&self, t: &Tokens, cx: &App) -> Div {
        let words = cx.global::<Words>();
        let summary = self.preview.as_ref().map(|preview| {
            let (count, preamp) = (preview.profile.filters.len(), format!("{:.1}", preview.profile.preamp_db));
            let options = Options::new().count(count as f64).text("preamp", preamp);
            format!(" · {}", words.with("correction.summary", &options))
        });
        let skipped = self.preview.as_ref().map_or(0, |preview| preview.profile.skipped.len());
        let about =
            format!("{}{}{}", self.correction.name, words_after(&self.correction.source), summary.unwrap_or_default());
        let look = HighlightStyle {
            color: Some(t.ink.into()),
            font_weight: Some(FontWeight::MEDIUM),
            ..HighlightStyle::default()
        };
        let about = StyledText::new(about).with_highlights([(0..self.correction.name.len(), look)]);
        div()
            .ml(tw(8.0))
            .mt(tw(4.0))
            .child(small(t).child(about))
            .children(self.preview.as_ref().map(|preview| curve(&preview.curve, t)))
            .when(skipped > 0, |d| d.child(small(t).child(words.count("correction.skipped", skipped))))
    }

    /// The button that fetches the list, then the search through it.
    fn finder(&self, t: &Tokens, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let words = cx.global::<Words>().clone();
        let is_loading = self.fetched == Some(Fetched::List);
        let Some(list) = &self.list else {
            let key = if is_loading { "correction.loading" } else { "correction.loadList" };
            let load = Button::new("correction-list")
                .label(words.t(key))
                .icon("headphones")
                .disabled(is_loading)
                .on_click(cx.listener(|view, _, window, cx| view.load(false, window, cx)));
            let note = small(t).flex_1().min_w_0().child(words.t("correction.listNote"));
            return div()
                .flex()
                .items_center()
                .gap(tw(3.0))
                .child(div().flex_none().mr(tw(4.0)).child(load))
                .child(note);
        };
        let refresh = Button::new("correction-refresh")
            .label(words.t("correction.refresh"))
            .icon("refresh")
            .disabled(is_loading)
            .on_click(cx.listener(|view, _, window, cx| view.load(true, window, cx)));
        let search = div()
            .flex()
            .items_center()
            .gap(tw(2.0))
            .child(div().flex_1().min_w_0().child(TextField::new("correction-query", &self.query).of_page()))
            .child(div().flex_none().mr(tw(4.0)).child(refresh));
        let rows: Vec<_> =
            self.matches.iter().filter_map(|index| Some(self.row(*index, list.get(*index)?, t, window, cx))).collect();
        let found = (!rows.is_empty())
            .then(|| div().mt(tw(2.0)).overflow_hidden().rounded(css(8.0)).bg(t.surface_2).children(rows));
        div().child(search).children(found)
    }

    fn row(
        &self,
        index: usize,
        headphone: &Headphone,
        t: &Tokens,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let is_fetched = self.fetched == Some(Fetched::Profile(headphone.path.clone()));
        let source: SharedString = match (&headphone.rig, is_fetched) {
            (_, true) => cx.global::<Words>().t("correction.loading"),
            (Some(rig), _) => format!("{} · {rig}", headphone.source).into(),
            (None, _) => headphone.source.clone().into(),
        };
        let id = ElementId::from(SharedString::from(format!("headphones-{}", headphone.path)));
        let focus = crate::primitives::focus::focus(&id, window, cx);
        let name = format!("headphones-{}", self.matches.iter().position(|at| *at == index).unwrap_or_default());
        let lit = Rgba { a: t.line.a * 0.6, ..t.line };
        div()
            .id(id)
            .debug_selector(|| name)
            .flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap(tw(3.0))
            .px(tw(3.0))
            .py(tw(1.5))
            .cursor_pointer()
            .when(focus.visible, |d| d.bg(lit))
            .when(self.fetched.is_some(), |d| d.opacity(0.6))
            .hover(move |s| s.bg(lit))
            .track_focus(&focus.handle)
            .on_click(cx.listener(move |view, _, window, cx| view.pick(index, window, cx)))
            .child(cut(text(headphone.name.clone(), 12.0, 16.0, 400.0, t.ink)))
            .child(text(source, 12.0, 16.0, 400.0, t.ink_dim).flex_none())
    }
}

impl Render for HeadphoneCorrection {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (t, words) = (cx.global::<Tokens>().clone(), cx.global::<Words>().clone());
        let has_profile = !self.correction.profile.is_empty();
        let toggle = Checkbox::new("headphoneCorrection", self.correction.is_on && has_profile)
            .label(words.t("correction.title"))
            .disabled(!has_profile)
            .on_change(cx.listener(|view, is_on: &bool, _, cx| {
                view.keep(Correction { is_on: *is_on, ..view.correction.clone() }, cx);
            }));
        let import = Button::new("correction-import")
            .label(words.t("correction.import"))
            .icon("upload_file")
            .on_click(cx.listener(|view, _, _, cx| view.import(cx)));
        let head = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(tw(4.0))
            .child(super::placed(toggle))
            .child(div().flex_none().mr(tw(4.0)).child(import));
        let list = div()
            .ml(tw(8.0))
            .mt(tw(4.0))
            .max_w(css(576.0))
            .child(self.finder(&t, window, cx))
            .children(self.error.clone().map(|error| small(&t).mt(tw(2.0)).text_color(t.danger).child(error)))
            .child(small(&t).mt(tw(3.0)).child(words.t("correction.credit")));
        div()
            .mt(tw(8.0))
            .border_t(px(1.0))
            .border_color(t.line)
            .pt(tw(6.0))
            .child(head)
            .child(small(&t).ml(tw(8.0)).mt(tw(1.0)).max_w(css(672.0)).child(words.t("correction.description")))
            .when(has_profile, |d| d.child(self.profile(&t, cx)))
            .child(list)
    }
}

fn words_after(source: &str) -> String {
    format!(" · {source}")
}

/// The headphones a profile's file is named after.
fn name_of(file: &Path) -> String {
    let name = file.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let without = |name: &str, end: &str| {
        let at = name.len().checked_sub(end.len()).filter(|at| name.is_char_boundary(*at))?;
        name[at..].eq_ignore_ascii_case(end).then(|| name[..at].to_owned())
    };
    without(&name, " ParametricEQ.txt").or_else(|| without(&name, ".txt")).unwrap_or(name)
}

fn small(t: &Tokens) -> Div {
    div().text_size(css(12.0)).line_height(css_line(16.0)).text_color(t.ink_dim)
}

/// Where a frequency and a gain are in the curve's own space.
fn x_of(hertz: f64) -> f64 {
    (hertz / 20.0).log10() / 3.0 * WIDE
}

fn y_of(gain: f64) -> f64 {
    TALL / 2.0 - gain.clamp(-RANGE, RANGE) / RANGE * (TALL / 2.0)
}

/// The profile's curve, its preamp included: what it does to the sound.
fn curve(gains: &[[f64; 2]], t: &Tokens) -> Div {
    let points: Vec<(f64, f64)> = gains.iter().map(|[hertz, gain]| (x_of(*hertz), y_of(*gain))).collect();
    let (line, zero, echo) = (t.line, t.ink_dim, t.echo);
    let drawing = canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            let length = |of: f64| css((of * SCALE) as f32);
            let place = |(x, y): (f64, f64)| bounds.origin + point(length(x), length(y));
            let mut stroke = |points: &[(f64, f64)], width: f64, dashes: Option<[f64; 2]>, color: Rgba| {
                let mut path = PathBuilder::stroke(length(width));
                if let Some(dashes) = dashes {
                    path = path.dash_array(&dashes.map(length));
                }
                path.move_to(place(points[0]));
                points[1..].iter().for_each(|to| path.line_to(place(*to)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            for hertz in [100.0, 1000.0, 10_000.0] {
                stroke(&[(x_of(hertz), 0.0), (x_of(hertz), TALL)], 1.0, None, line);
            }
            stroke(&[(0.0, TALL / 2.0), (WIDE, TALL / 2.0)], 1.0, Some([3.0, 4.0]), zero);
            if points.len() > 1 {
                stroke(&points, 2.0, None, echo);
            }
        },
    );
    let mark = |words: &'static str, x: f64, baseline: f64| {
        text(words, 10.0 * SCALE as f32, 12.0, 400.0, t.ink_dim)
            .absolute()
            .left(css((x * SCALE) as f32))
            .top(css((baseline * SCALE) as f32 - 9.5))
    };
    let drawn = div()
        .relative()
        .flex_none()
        .w(css((WIDE * SCALE) as f32))
        .h_full()
        .child(drawing.absolute().inset_0())
        .child(mark("100", x_of(100.0) + 4.0, TALL - 4.0))
        .child(mark("1k", x_of(1000.0) + 4.0, TALL - 4.0))
        .child(mark("10k", x_of(10_000.0) + 4.0, TALL - 4.0))
        .child(mark("+12 dB", 4.0, 12.0))
        .child(mark("-12 dB", 4.0, TALL - 4.0));
    div().flex().justify_center().w_full().max_w(css(576.0)).h(css(112.0)).child(drawn)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::name_of;

    #[test]
    fn a_profile_is_named_after_its_file() {
        let of = |file: &str| name_of(Path::new(file));
        assert_eq!(of("C:/eq/Sennheiser HD 600 ParametricEQ.txt"), "Sennheiser HD 600");
        assert_eq!(of("C:/eq/My own.TXT"), "My own");
        assert_eq!(of("C:/eq/наушники parametriceq.txt"), "наушники");
    }
}
