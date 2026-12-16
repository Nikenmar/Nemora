//! The window's colours as the profile asks for them (Settings, Appearance): the accent and the
//! shade of the dark frame, and the playing cover's tones over them (`accentPalette.ts`,
//! `framePalette.ts`, `coverLight.ts`). The core works the colours out (`nemora_core::color`).

use std::path::{Path, PathBuf};

use gpui_kit::{AppContext, BorrowAppContext, Context, Entity, Rgba, Task};
use nemora_app::json::Json;
use nemora_core::color::{
    self, AccentId, CoverAccent, CoverTone, DEFAULT_ACCENT, DEFAULT_FRAME_SHADE, FRAME_SHADES, FrameShadeId, Rgb, Theme,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::deck::Deck;
use crate::theme::{Appearance, Tokens};

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Choice {
    pub accent: AccentId,
    /// The accent follows the playing cover, over the chosen one.
    pub is_accent_from_cover: bool,
    /// Of the dark theme; the light one's frame is white.
    pub frame: FrameShadeId,
    /// The playing cover lights the pages and the player.
    pub is_cover_light_on: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Self {
            accent: DEFAULT_ACCENT,
            is_accent_from_cover: false,
            frame: DEFAULT_FRAME_SHADE,
            is_cover_light_on: true,
        }
    }
}

impl Choice {
    /// The choice in the view's preferences; a name the view does not know is the default.
    pub fn of(preferences: &Json) -> Self {
        fn named<T: DeserializeOwned>(preferences: &Json, key: &str) -> Option<T> {
            let name = preferences.get(key)?.as_str()?;
            serde_json::from_value(Value::String(name.to_owned())).ok()
        }
        let is_on = |key| preferences.get(key).is_some_and(Json::is_truthy);
        Self {
            accent: named(preferences, "accentColor").unwrap_or(DEFAULT_ACCENT),
            is_accent_from_cover: is_on("isAccentFromCover"),
            frame: named(preferences, "frameShade").unwrap_or(DEFAULT_FRAME_SHADE),
            is_cover_light_on: !is_on("isCoverLightDisabled"),
        }
    }

    /// The colours of a theme with this choice and the playing cover's tone.
    pub fn tokens(&self, appearance: Appearance, tone: Option<&CoverTone>) -> Tokens {
        let theme = match appearance {
            Appearance::Light => Theme::Light,
            Appearance::Dark => Theme::Dark,
        };
        let mut tokens = Tokens::for_appearance(appearance);
        if appearance == Appearance::Dark
            && let Some((_, shade)) = FRAME_SHADES.iter().find(|(id, _)| *id == self.frame)
        {
            tokens.chrome = opaque(*shade);
        }
        let of_cover = |cover: CoverAccent| color::cover_accent_tokens(cover, theme);
        let accent = match tone {
            Some(tone) if self.is_accent_from_cover => of_cover(tone.accent),
            _ => color::accent_tokens(self.accent, theme),
        };
        tokens.accent = opaque(accent.accent);
        tokens.accent_hover = opaque(accent.accent_hover);
        tokens.accent_soft = opaque(accent.accent_soft);
        tokens.echo = opaque(accent.echo);
        // "Up next" and "by" take the cover's echo whatever the accent is.
        tokens.cover_echo = tone.map_or(tokens.echo, |tone| opaque(of_cover(tone.accent).echo));
        tokens.cover_glow =
            tone.filter(|_| self.is_cover_light_on).map(|tone| [tone.primary, tone.secondary].map(opaque));
        tokens
    }
}

pub fn opaque([r, g, b]: Rgb) -> Rgba {
    let channel = |value: u8| f32::from(value) / 255.0;
    Rgba { r: channel(r), g: channel(g), b: channel(b), a: 1.0 }
}

/// Keeps [`Tokens`] in step with the choice, the theme and the playing cover.
pub struct Look {
    choice: Choice,
    appearance: Appearance,
    /// The theme goes with Windows'.
    follows_windows: bool,
    cover: Option<PathBuf>,
    tone: Option<CoverTone>,
    /// The mini player and the full screen are dark in any theme (`MiniPlayer.tsx`,
    /// `FullScreenPlayer.tsx`).
    is_over_cover: bool,
    /// Reads the latest cover; a newer one takes its place and drops it.
    reading: Option<Task<()>>,
}

impl Look {
    /// All the colours are there before the first frame, the cover's among them.
    pub fn new(follows_windows: bool, deck: &Entity<Deck>, cx: &mut Context<Self>) -> Self {
        cx.observe(deck, |look, deck, cx| look.follow(&deck, cx)).detach();
        let cover = playing_cover(deck, cx);
        let look = Self {
            choice: deck.read(cx).bar().settings.look(),
            appearance: cx.global::<Tokens>().appearance,
            follows_windows,
            tone: cover.as_deref().and_then(read_tone),
            cover,
            is_over_cover: false,
            reading: None,
        };
        look.show(cx);
        look
    }

    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// The playing cover's two tones, whatever it may light.
    pub fn tones(&self) -> Option<[Rgba; 2]> {
        self.tone.map(|tone| [tone.primary, tone.secondary].map(opaque))
    }

    pub fn appearance(&self) -> Appearance {
        self.appearance
    }

    pub fn follows_windows(&self) -> bool {
        self.follows_windows
    }

    /// The theme the user chose; one that `follows_windows` is as Windows is now.
    pub fn set_appearance(&mut self, appearance: Appearance, follows_windows: bool, cx: &mut Context<Self>) {
        (self.appearance, self.follows_windows) = (appearance, follows_windows);
        self.show(cx);
        cx.notify();
    }

    /// Whether what is drawn lies over the cover, not on the theme's own ground.
    pub fn set_over_cover(&mut self, is_over_cover: bool, cx: &mut Context<Self>) {
        if self.is_over_cover != is_over_cover {
            self.is_over_cover = is_over_cover;
            self.show(cx);
        }
    }

    fn show(&self, cx: &mut Context<Self>) {
        let appearance = if self.is_over_cover { Appearance::Dark } else { self.appearance };
        let tokens = self.choice.tokens(appearance, self.tone.as_ref());
        cx.update_global(|shown: &mut Tokens, _| *shown = tokens);
        cx.refresh_windows();
    }

    /// The old colours stay until the new cover is read, so a song change never flashes the preset.
    fn follow(&mut self, deck: &Entity<Deck>, cx: &mut Context<Self>) {
        let choice = deck.read(cx).bar().settings.look();
        if choice != self.choice {
            self.choice = choice;
            self.show(cx);
        }
        let cover = playing_cover(deck, cx);
        if cover == self.cover {
            return;
        }
        self.cover.clone_from(&cover);
        self.reading = Some(cx.spawn(async move |look, cx| {
            let tone = cx.background_spawn(async move { cover.as_deref().and_then(read_tone) }).await;
            let _ = look.update(cx, |look, cx| {
                look.tone = tone;
                look.show(cx);
            });
        }));
    }
}

fn playing_cover(deck: &Entity<Deck>, cx: &Context<Look>) -> Option<PathBuf> {
    deck.read(cx).bar().song.as_ref().and_then(|song| song.cover.clone())
}

fn read_tone(cover: &Path) -> Option<CoverTone> {
    color::cover_tone_of_image(&image::open(cover).ok()?)
}

#[cfg(test)]
mod tests {
    use nemora_app::json;

    use super::*;

    fn choice(preferences: &str) -> Choice {
        Choice::of(&json::parse(preferences).unwrap())
    }

    /// The tone of a cover of one colour.
    fn tone(color: [u8; 4]) -> CoverTone {
        color::cover_tone(&color.repeat(32 * 32)).unwrap()
    }

    #[test]
    fn the_defaults_are_the_stylesheets_own() {
        for appearance in [Appearance::Light, Appearance::Dark] {
            let (shown, own) = (choice("{}").tokens(appearance, None), Tokens::for_appearance(appearance));
            assert_eq!(format!("{shown:?}"), format!("{own:?}"));
        }
        assert_eq!(choice(r#"{"accentColor":"plaid","frameShade":"plaid"}"#), Choice::default());
    }

    #[test]
    fn the_frames_shade_is_the_dark_themes_only() {
        let choice = choice(r#"{"frameShade":"lightGrey"}"#);
        assert_eq!(choice.tokens(Appearance::Dark, None).chrome, opaque([38, 39, 42]));
        assert_eq!(choice.tokens(Appearance::Light, None).chrome, Tokens::light().chrome);
    }

    #[test]
    fn a_cover_lights_the_window_and_tints_the_accent_only_when_asked() {
        let red = tone([200, 30, 30, 255]);
        let preset = choice(r#"{"accentColor":"violet"}"#);
        let plain = preset.tokens(Appearance::Dark, None);
        let lit = preset.tokens(Appearance::Dark, Some(&red));
        assert_eq!(lit.accent, plain.accent);
        assert_ne!(lit.cover_echo, lit.echo);
        assert_eq!((plain.cover_glow, plain.cover_echo), (None, plain.echo));
        assert_eq!(lit.cover_glow.unwrap()[0], opaque(red.primary));

        let follows = choice(r#"{"isAccentFromCover":true,"isCoverLightDisabled":true}"#);
        let tokens = follows.tokens(Appearance::Dark, Some(&red));
        assert_eq!((tokens.echo, tokens.cover_glow), (tokens.cover_echo, None));
    }
}
