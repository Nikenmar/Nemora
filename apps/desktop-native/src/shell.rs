//! The G1 probe: the shell (title bar, sidebar, player bar) around the Songs list, built from the
//! web view's components (`TitleBar`, `Sidebar`, `SongControlsContainer`, `SongsPage`, `SongCard`)
//! and checked against the reference's layout dump (docs/gpui/03-parity.md, section 3).
//!
//! Lengths are CSS pixels through [`css`] wherever the stylesheet has a number; a few `px` values
//! are where Chromium's flexbox lands an element and are marked as measured.

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::covers::CoverCache;
use crate::css::css;
use crate::data::{Library, NowPlaying, SongItem, clock};
use crate::fonts::SANS;
use crate::gradient::{RadialLayer, radial_over, render_image};
use crate::layers::Prompt;
use crate::layers::showcase::Showcase;
use crate::primitives::{glyph, icon, tabular, text, tracked};
use crate::strings::song_sort_label;
use crate::theme::{Appearance, Tokens};
use nemora_app::view_state::Repeat;

/// The reference window: 1600 × 900 device pixels at 100% system scale.
const MAIN_SIZE: (f32, f32) = (1394.81, 364.8);

/// The playing cover's two tones (`--cover-glow`, `--cover-glow-2`) for the reference song, as
/// the web view computed them (`other/coverTone.ts`); the probe does not derive them yet.
const COVER_TONES: [[f32; 3]; 2] = [[27.0, 44.0, 83.0], [54.0, 22.0, 75.0]];

/// `--cover-glow-strength` in `styles.css`: 45% dark, 16% light.
fn glow_strength(tokens: &Tokens) -> f32 {
    match tokens.appearance {
        Appearance::Dark => 0.45,
        Appearance::Light => 0.16,
    }
}

/// The cover light at the top of every page (`CoverGlow.tsx`), the first layer on top.
fn page_glow(strength: f32) -> [RadialLayer; 2] {
    [
        RadialLayer { radius: (0.70, 1.00), center: (0.18, -0.12), color: (COVER_TONES[0], strength), end: 0.72 },
        RadialLayer { radius: (0.45, 0.80), center: (1.00, -0.20), color: (COVER_TONES[1], strength * 0.6), end: 0.70 },
    ]
}

/// A dialog open over the shell, by its name in the stand's vocabulary (`prompt <name>`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenPrompt {
    /// `showcase`: every primitive (surface `00-primitives`).
    Showcase,
}

impl OpenPrompt {
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "showcase" => Some(Self::Showcase),
            _ => None,
        }
    }
}

pub struct Shell {
    prompt: Option<OpenPrompt>,
    library: Library,
    songs: Arc<Vec<SongItem>>,
    glow: Arc<RenderImage>,
    covers: Rc<CoverCache>,
}

impl Shell {
    pub fn with_prompt(mut self, prompt: Option<OpenPrompt>) -> Self {
        self.prompt = prompt;
        self
    }

    pub fn new(library: Library, tokens: &Tokens) -> Self {
        let base = [
            (tokens.canvas.r * 255.0).round() as u8,
            (tokens.canvas.g * 255.0).round() as u8,
            (tokens.canvas.b * 255.0).round() as u8,
        ];
        let layers = page_glow(glow_strength(tokens));
        let glow = render_image(radial_over(MAIN_SIZE.0.round() as u32, MAIN_SIZE.1.round() as u32, base, &layers));
        Self { prompt: None, songs: Arc::new(library.songs.clone()), library, glow, covers: Rc::default() }
    }
}

/// A round icon button (`Button` with `iconName` and no label).
fn icon_button(name: &'static str, box_size: f32, icon_size: f32, filled: bool, color: impl Into<Hsla>) -> Div {
    div()
        .flex_none()
        .size(css(box_size))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, icon_size, filled, color))
}

impl Shell {
    fn title_bar(&self, t: &Tokens) -> Stateful<Div> {
        let left = div()
            .flex_none()
            .w(css(216.0))
            .h_full()
            .flex()
            .items_center()
            .pl(css(16.0))
            .gap(css(10.0))
            .child(
                img(std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../desktop/src/renderer/src/assets/images/webp/logo_light_mode.webp"))
                .flex_none()
                .size(css(22.0)),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .child(text("Nemora", 15.0, 20.0, 600.0, t.ink))
                    .child(text("v3.0.5", 10.0, 10.0, 600.0, t.ink_faint).ml(css(4.0))),
            );
        let search = div()
            .absolute()
            // Measured: where the reference's flexbox centres the search field.
            .left(px(629.0 - 205.19))
            .top(css(6.0))
            .w(px(486.39))
            .h(css(36.0))
            .rounded_full()
            .bg(t.surface_2)
            .flex()
            .items_center()
            .pl(css(14.0))
            .pr(css(8.0))
            .child(icon("search", 18.0, false, t.ink_dim))
            // Measured: Chromium centres an input's placeholder as a line of height `normal`, the
            // font's rounded ascent plus descent (12 + 4 px here), whatever `line-height` says.
            .child(
                text("Search songs, artists, albums", 13.5, 18.0, 400.0, t.ink_dim)
                    .line_height(px(16.0))
                    .ml(css(10.0))
                    .flex_1(),
            )
            .child(
                div()
                    .flex_none()
                    .h(px(18.8))
                    .px(css(6.0))
                    .rounded(css(5.0))
                    .border_1()
                    .border_color(t.line)
                    .flex()
                    .items_center()
                    .child(text("Ctrl K", 10.5, 15.75, 400.0, t.ink_faint)),
            );
        let middle = div()
            .relative()
            .flex_1()
            .h_full()
            .flex()
            .items_center()
            .pl(css(12.0))
            // Interactive parts of the title bar take the mouse from the drag area under them.
            .child(icon_button("arrow_back", 28.0, 18.0, false, t.ink_dim).id("title-back").occlude())
            .child(search.id("title-search").occlude());
        // `WindowControlsContainer`: 46 px zones as Windows draws its caption buttons. Windows
        // handles them as its own (`WindowControlArea`), so the maximize zone opens Snap Layouts.
        let control = |name: &'static str, size: f32, area: WindowControlArea, hover_fill: Rgba, hover_ink: Rgba| {
            div()
                .id(name)
                .flex_none()
                .w(css(46.0))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(t.ink_dim)
                .window_control_area(area)
                // Takes the mouse from the title bar's drag area, which GPUI would answer first.
                .occlude()
                .hover(move |s| s.bg(hover_fill).text_color(hover_ink))
                .child(glyph(name, size, false))
        };
        div()
            .id("title-bar")
            .flex_none()
            .h(css(48.0))
            .w_full()
            .flex()
            .bg(t.chrome)
            .window_control_area(WindowControlArea::Drag)
            .child(left)
            .child(middle)
            .child(
                div()
                    .flex_none()
                    .flex()
                    .h_full()
                    .pl(px(7.6))
                    .child(control("remove", 18.0, WindowControlArea::Min, t.surface_2, t.ink))
                    .child(control("crop_square", 16.0, WindowControlArea::Max, t.surface_2, t.ink))
                    .child(control("close", 18.0, WindowControlArea::Close, t.danger, t.on_accent)),
            )
    }

    fn sidebar(&self, t: &Tokens) -> Div {
        let item = |name: &'static str, label: &'static str, active: bool| {
            let (fg, icon_color) = if active { (t.on_accent, t.on_accent) } else { (t.ink, t.ink_dim) };
            div()
                .h(css(34.0))
                .w_full()
                .rounded_full()
                .when(active, |d| d.bg(t.accent))
                .flex()
                .items_center()
                .px(css(12.0))
                .gap(css(12.0))
                .child(icon(name, 20.0, active, icon_color))
                .child(text(label, 13.5, 18.0, 500.0, fg))
        };
        let header = |label: &'static str| {
            div()
                .h(css(34.0))
                .flex()
                .items_end()
                .px(css(12.0))
                .pb(css(4.0))
                .child(text(label, 11.5, 14.0, 400.0, t.ink_dim))
        };
        let group = |label: &'static str, items: Vec<Div>| {
            div()
                .flex()
                .flex_col()
                .gap(css(2.0))
                .child(header(label))
                .child(div().flex().flex_col().gap(css(2.0)).children(items))
        };
        let dock = div()
            .absolute()
            .bottom_0()
            .left_0()
            .w_full()
            .border_t(px(1.0))
            .border_color(t.line)
            .px(css(10.0))
            .py(css(8.0))
            .flex()
            .justify_around()
            .child(icon_button("graphic_eq", 36.0, 20.0, false, t.ink_dim))
            .child(icon_button("swords", 36.0, 20.0, false, t.ink_dim))
            .child(icon_button("settings", 36.0, 20.0, false, t.ink_dim));
        div()
            .relative()
            .flex_none()
            .w(css(216.0))
            .h_full()
            .bg(t.chrome)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .p(css(10.0))
                    .child(item("home", "Home", false))
                    .child(group(
                        "Library",
                        vec![
                            item("music_note", "Songs", true),
                            item("group", "Artists", false),
                            item("album", "Albums", false),
                            item("category", "Genres", false),
                            item("folder", "Folders", false),
                        ],
                    ))
                    .child(group(
                        "Yours",
                        vec![
                            item("queue_music", "Playlists", false),
                            item("leaderboard", "Tierlists", false),
                            item("monitoring", "Stats", false),
                            item("explore", "Taste map", false),
                        ],
                    )),
            )
            .child(dock)
    }

    fn songs_page(&self, t: &Tokens, scale: f32) -> Div {
        let pill = |name: &'static str, label: &'static str, bg: Rgba, fg: Rgba, filled: bool| {
            div()
                .flex_none()
                .h(css(32.0))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .pl(css(14.0))
                .pr(css(14.0))
                .gap(css(8.0))
                .child(icon(name, 18.0, filled, fg))
                .child(text(label, 13.0, 13.0, 500.0, fg))
        };
        let dropdown = |name: &'static str, label: String| {
            div()
                .flex_none()
                .h(css(32.0))
                .rounded_full()
                .bg(t.surface_2)
                .flex()
                .items_center()
                .pl(css(12.0))
                .pr(css(8.0))
                .gap(css(6.0))
                .child(icon(name, 16.0, false, t.ink_dim))
                .child(text(label, 13.0, 19.5, 500.0, t.ink))
                .child(icon("expand_more", 18.0, false, t.ink_dim))
        };
        let header = div()
            .flex()
            .flex_col()
            .gap(css(12.0))
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(css(12.0))
                    .child(tracked(text("Songs", 30.0, 34.0, 600.0, t.ink), -0.01))
                    .child(text(format!("{} songs", self.library.songs.len()), 12.0, 16.0, 400.0, t.ink_dim)),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .gap(css(8.0))
                            .child(pill("play_arrow", "Play all", t.accent, t.on_accent, true))
                            .child(pill("shuffle", "Shuffle and play", t.surface_2, t.ink, false))
                            .child(icon_button("checklist", 32.0, 18.0, false, t.ink_dim).ml(css(4.0)))
                            .child(icon_button("more_horiz", 32.0, 18.0, false, t.ink_dim)),
                    )
                    .child(
                        div()
                            .flex()
                            .gap(css(8.0))
                            .child(dropdown("filter_list", "Not Selected".to_owned()))
                            .child(dropdown("swap_vert", song_sort_label(&self.library.songs_sort))),
                    ),
            );
        let songs = self.songs.clone();
        let ink = t.ink;
        let ink_dim = t.ink_dim;
        let ink_faint = t.ink_faint;
        let surface = t.surface_2;
        let covers = self.covers.clone();
        let list = uniform_list("songs", songs.len(), move |range, _window, _cx| {
            range
                .map(|i| {
                    let cover =
                        songs[i].cover.as_deref().and_then(|path| covers.get(path, device_px(css(38.0), scale)));
                    song_row(&songs[i], cover, ink, ink_dim, ink_faint, surface)
                })
                .collect::<Vec<_>>()
        })
        .flex_1()
        .w_full();
        div().flex().flex_col().size_full().pl(css(26.0)).pr(css(16.0)).pt(css(20.0)).child(header).child(
            div()
                .relative()
                .flex_1()
                .mt(css(20.0))
                .flex()
                .flex_col()
                // Measured: the rows stop 12 CSS px plus the 9 px scrollbar short of the list.
                .pr(px(20.4))
                .child(list)
                .child(div().absolute().top(px(0.9)).right(px(0.8)).w(px(7.0)).h(px(16.0)).rounded_full().bg(t.line)),
        )
    }

    fn player(&self, t: &Tokens, scale: f32) -> Div {
        let now = self.library.now_playing.clone();
        let left =
            div().flex_none().w(css(538.0)).h_full().flex().items_center().pl(css(16.0)).gap(css(12.0)).when_some(
                now.clone(),
                |d, now: NowPlaying| {
                    d.child(
                        div()
                            .flex_none()
                            .size(css(48.0))
                            .rounded(css(6.0))
                            .shadow(vec![BoxShadow {
                                color: hsla(0.0, 0.0, 0.0, 0.35),
                                offset: point(px(0.0), css(4.0)),
                                // GPUI's blur radius is the Gaussian's sigma; CSS's is twice that.
                                blur_radius: css(14.0) / 2.0,
                                spread_radius: px(0.0),
                                inset: false,
                            }])
                            .when_some(
                                now.cover
                                    .as_deref()
                                    .and_then(|path| self.covers.get(path, device_px(css(48.0), scale))),
                                |d, cover| d.child(img(cover).size_full().rounded(css(6.0))),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(css(2.0))
                            .child(text(now.title.clone(), 14.0, 20.0, 600.0, t.ink))
                            .child(text(now.artists.clone(), 12.0, 16.0, 400.0, t.ink_dim)),
                    )
                    .child(icon_button("favorite", 32.0, 18.0, false, t.ink_dim))
                },
            );
        let small = |name: &'static str, filled: bool, color: Rgba| icon_button(name, 32.0, 18.0, filled, color);
        // A toggle (`toggleLook`, `look`): on, its icon is filled and echo-coloured.
        let toggle = |name: &'static str, on: bool| small(name, on, if on { t.echo } else { t.ink_dim });
        let playback = &self.library.playback;
        let repeat_icon = if playback.repeat == Repeat::One { "repeat_one" } else { "repeat" };
        let volume_icon = if playback.muted {
            "volume_off"
        } else if playback.volume > 50.0 {
            "volume_up"
        } else {
            "volume_down"
        };
        let volume = if playback.volume.is_finite() { (playback.volume / 100.0).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let large = |name: &'static str| icon_button(name, 36.0, 20.0, true, t.ink);
        let (position, duration) = now.as_ref().map_or((0, 0), |n| (n.position_ms, n.duration_ms));
        let progress = if duration > 0 { position as f32 / duration as f32 } else { 0.0 };
        // A range input: Chromium snaps the 4 CSS px track to whole pixels, but the played part is a
        // `::before` moved by `translate(-50%)`, so its edges are anti-aliased. GPUI snaps every
        // quad, so the played part is drawn as rows of whole pixels at the coverage measured in the
        // reference, from the track's top row down.
        let track = |fill: f32, coverage: &'static [f32]| {
            div().flex_1().h(css(24.0)).flex().items_center().child(
                div().relative().w_full().h(css(4.0)).rounded_full().bg(t.line).child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(relative(fill))
                        .rounded_full()
                        .overflow_hidden()
                        .flex()
                        .flex_col()
                        .children(coverage.iter().map(|&alpha| {
                            div().flex_none().w_full().h(px(1.0)).bg(Rgba { a: t.ink.a * alpha, ..t.ink })
                        })),
                ),
            )
        };
        let center = div()
            .absolute()
            .left(px(526.4))
            .top_0()
            .w(css(576.0))
            .h_full()
            .flex()
            .flex_col()
            .items_center()
            .pt(css(12.0))
            .gap(css(2.0))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(css(12.0))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(6.0))
                            .child(toggle("auto_fix", playback.tier_shuffling))
                            .child(toggle("shuffle", playback.shuffling))
                            .child(large("skip_previous")),
                    )
                    .child(
                        div()
                            .flex_none()
                            .size(css(36.0))
                            .rounded_full()
                            .bg(t.ink)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon("play_arrow", 24.0, true, t.canvas)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(css(6.0))
                            .child(large("skip_next"))
                            .child(toggle(repeat_icon, playback.repeat != Repeat::Off))
                            .child(small("lyrics", false, t.ink_dim)),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap(css(10.0))
                    .child(div().flex_none().w(css(40.0)).flex().justify_end().child(text(
                        clock(position),
                        11.5,
                        14.0,
                        400.0,
                        t.ink_dim,
                    )))
                    .child(track(progress, &[0.91, 1.0, 1.0, 0.236]))
                    .child(div().flex_none().w(css(40.0)).child(text(clock(duration), 11.5, 14.0, 400.0, t.ink_dim))),
            );
        let right = div()
            .absolute()
            .right(css(16.0))
            .top_0()
            .h_full()
            .flex()
            .items_center()
            .gap(css(4.0))
            .child(small("queue_music", false, t.ink_dim))
            .child(small("pip", false, t.ink_dim))
            .child(small("open_in_full", false, t.ink_dim))
            .child(small("speed", false, t.ink_dim))
            .child(toggle(volume_icon, playback.muted))
            .child(div().flex_none().w(css(120.0)).flex().child(track(volume, &[0.918, 1.0, 1.0, 1.0, 0.104])))
            .child(small("more_horiz", false, t.ink_dim));
        // `SongControlsContainer.tsx`: the cover's tone fading out by 46% of the bar.
        let glow_start = Rgba {
            r: COVER_TONES[0][0] / 255.0,
            g: COVER_TONES[0][1] / 255.0,
            b: COVER_TONES[0][2] / 255.0,
            a: glow_strength(t),
        };
        let mut glow_end = glow_start;
        glow_end.a = 0.0;
        div()
            .relative()
            .flex_none()
            .h(css(76.0))
            .w_full()
            .bg(t.chrome)
            .child(div().absolute().size_full().bg(linear_gradient(
                90.0,
                linear_color_stop(glow_start, 0.0),
                linear_color_stop(glow_end, 0.46),
            )))
            .child(left)
            .child(center)
            .child(right)
    }
}

/// A length in logical pixels as whole device pixels, the size Chromium draws an image at.
fn device_px(length: Pixels, scale: f32) -> u32 {
    (f32::from(length) * scale).round() as u32
}

fn song_row(
    song: &SongItem,
    cover: Option<Arc<RenderImage>>,
    ink: Rgba,
    ink_dim: Rgba,
    ink_faint: Rgba,
    placeholder: Rgba,
) -> Div {
    let cover = div()
        .flex_none()
        .size(css(38.0))
        .rounded(css(6.0))
        .bg(placeholder)
        .overflow_hidden()
        .when_some(cover, |d, cover| d.child(img(cover).size_full()));
    let info = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(css(2.0))
        .child(text(song.title.clone(), 13.5, 18.0, 500.0, ink).h(css(18.0)).overflow_hidden().text_ellipsis())
        .child(text(song.artists.clone(), 12.0, 16.0, 400.0, ink_dim).overflow_hidden().text_ellipsis());
    div().h(css(52.0)).child(
        div()
            .h(css(50.0))
            .w_full()
            .rounded(css(8.0))
            .flex()
            .items_center()
            .px(css(10.0))
            .gap(css(14.0))
            .child(cover)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .gap(css(16.0))
                    .child(info)
                    // Measured: the album column's share of the row in the reference.
                    .child(
                        div().flex_none().w(px(404.2)).child(
                            text(song.album.clone(), 12.0, 16.0, 400.0, ink_dim).overflow_hidden().text_ellipsis(),
                        ),
                    )
                    .child(div().flex_none().w(css(44.0)).flex().justify_end().child(tabular(text(
                        song.year.clone(),
                        12.0,
                        16.0,
                        400.0,
                        ink_faint,
                    ))))
                    .child(div().flex_none().w(css(28.0)))
                    .child(div().flex_none().w(css(48.0)).flex().justify_end().child(tabular(text(
                        song.duration.clone(),
                        12.0,
                        16.0,
                        400.0,
                        ink_dim,
                    )))),
            ),
    )
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = cx.global::<Tokens>().clone();
        let scale = window.scale_factor();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(t.chrome)
            .font_family(SANS)
            .text_color(t.ink)
            .child(self.title_bar(&t))
            .child(
                div().flex_1().min_h_0().flex().child(self.sidebar(&t)).child(
                    div()
                        .relative()
                        .flex_1()
                        .h_full()
                        .bg(t.canvas)
                        .rounded_tl(css(16.0))
                        .overflow_hidden()
                        .child(
                            img(self.glow.clone())
                                .absolute()
                                .top_0()
                                .left_0()
                                .w(px(MAIN_SIZE.0))
                                .h(px(MAIN_SIZE.1))
                                .rounded_tl(css(16.0)),
                        )
                        .child(self.songs_page(&t, scale)),
                ),
            )
            .child(self.player(&t, scale))
            .when_some(self.prompt, |root, prompt| match prompt {
                OpenPrompt::Showcase => root.child(Prompt::new(Showcase::new())),
            })
    }
}
