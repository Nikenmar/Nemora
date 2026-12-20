//! The window's keys (`app/keyboardShortcuts.tsx`, `utils/shortcutKey.ts`): what each of them asks
//! for. [`Shell`](super::Shell) does it.

use gpui_kit::{Keystroke, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Shortcut {
    PlayPause,
    Next,
    Back,
    /// By seconds.
    Seek(f64),
    /// By points of 100.
    Volume(f64),
    Mute,
    Shuffle,
    Repeat,
    Like,
    /// By this much of the usual speed.
    Speed(f64),
    UsualSpeed,
    Theme,
    Lyrics,
    /// To the next line of the lyrics, or to the one before.
    LyricsLine {
        is_next: bool,
    },
    Queue,
    Search,
    Shortcuts,
    Home,
    PageBack,
    PageForward,
    /// Everything in the list of the open page.
    SelectAll,
    /// Nothing is chosen any longer.
    Unselect,
    MiniPlayer,
    /// The mini player over the other windows, or no longer.
    OnTop,
}

/// Where the keys go before the window hears them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Focus {
    /// A text field has the focus: it keeps its own keys.
    pub is_typing: bool,
    /// A dialog is open: it keeps the plain keys.
    pub is_modal: bool,
    /// The keyboard has walked to a control: Space presses it.
    pub is_on_control: bool,
}

/// With Ctrl, the keys a text field edits with.
const EDITING: [&str; 14] =
    ["up", "down", "left", "right", "home", "end", "backspace", "delete", "a", "c", "v", "x", "y", "z"];

/// Ctrl+C, which copies the text chosen on a page.
pub fn is_copy(pressed: &Keystroke) -> bool {
    let Modifiers { control, alt, shift, platform, .. } = pressed.modifiers;
    control && !alt && !shift && !platform && pressed.key == "c"
}

pub fn shortcut(pressed: &Keystroke, focus: Focus) -> Option<Shortcut> {
    shortcut_on(pressed, focus, written)
}

/// What the key at a place writes, alone and with Shift.
type Written = [Option<char>; 2];

/// [`shortcut`] under the keyboard layout that writes this at each of [`PLACES`].
fn shortcut_on(pressed: &Keystroke, focus: Focus, written: fn(u32) -> Written) -> Option<Shortcut> {
    let modifiers = pressed.modifiers;
    let key = by_place(&pressed.key, written);
    // AltGr types letters on many layouts, and Windows tells it as Ctrl with Alt.
    if modifiers.platform || (modifiers.control && modifiers.alt) {
        return None;
    }
    if modifiers.control {
        if focus.is_typing && EDITING.contains(&key.as_str()) {
            return None;
        }
        let is_letter = key.len() == 1 && key.as_bytes()[0].is_ascii_alphabetic();
        if is_letter && modifiers.shift {
            return None;
        }
        return Some(match key.as_str() {
            "up" => Shortcut::Volume(5.0),
            "down" => Shortcut::Volume(-5.0),
            "right" => Shortcut::Next,
            "left" => Shortcut::Back,
            "a" if !focus.is_modal => Shortcut::SelectAll,
            "m" => Shortcut::Mute,
            "s" => Shortcut::Shuffle,
            "t" => Shortcut::Repeat,
            "h" => Shortcut::Like,
            "y" => Shortcut::Theme,
            "l" => Shortcut::Lyrics,
            "q" => Shortcut::Queue,
            "n" => Shortcut::MiniPlayer,
            "o" => Shortcut::OnTop,
            "k" | "f" => Shortcut::Search,
            "]" => Shortcut::Speed(0.05),
            "[" => Shortcut::Speed(-0.05),
            "\\" => Shortcut::UsualSpeed,
            "/" => Shortcut::Shortcuts,
            _ => return None,
        });
    }
    if modifiers.alt {
        return match key.as_str() {
            "home" => Some(Shortcut::Home),
            "left" => Some(Shortcut::PageBack),
            "right" => Some(Shortcut::PageForward),
            "down" => Some(Shortcut::LyricsLine { is_next: true }),
            "up" => Some(Shortcut::LyricsLine { is_next: false }),
            _ => None,
        };
    }
    if focus.is_typing || focus.is_modal {
        return None;
    }
    match (key.as_str(), modifiers.shift) {
        ("space", false) if !focus.is_on_control => Some(Shortcut::PlayPause),
        ("escape", false) => Some(Shortcut::Unselect),
        ("left", true) => Some(Shortcut::Seek(-10.0)),
        ("right", true) => Some(Shortcut::Seek(10.0)),
        _ => None,
    }
}

/// The scan codes of the keys that shortcuts call by a sign, and the sign each has on a US keyboard.
const PLACES: [(u32, &str); 4] = [(0x1A, "["), (0x1B, "]"), (0x2B, "\\"), (0x35, "/")];

/// A sign's key by its place on a US keyboard, whatever the layout writes there (Ctrl+`х` is Ctrl+[
/// on a Russian one, and Ctrl with the dead `^` on a French one). A letter needs no such help:
/// Windows names its key in Latin under any layout.
fn by_place(key: &str, written: fn(u32) -> Written) -> String {
    let mut signs = key.chars();
    let (Some(sign), None) = (signs.next(), signs.next()) else { return key.to_owned() };
    if sign.is_ascii_alphanumeric() {
        return key.to_owned();
    }
    let is_it = |writes: Option<char>| writes.is_some_and(|writes| writes.to_lowercase().eq(sign.to_lowercase()));
    let place = |shift: usize| PLACES.iter().find(|(place, _)| is_it(written(*place)[shift]));
    place(0).or_else(|| place(1)).map_or(key, |(_, us)| us).to_owned()
}

#[cfg(windows)]
fn written(place: u32) -> Written {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VSC_TO_VK, MapVirtualKeyW, ToUnicode, VK_SHIFT};
    /// Leaves the dead key the user may have pressed before as it is.
    const LEAVE_AS_IS: u32 = 1 << 2;
    // SAFETY: it only reads the keyboard layout of this thread.
    let key = unsafe { MapVirtualKeyW(place, MAPVK_VSC_TO_VK) };
    [false, true].map(|has_shift| {
        let mut state = [0; 256];
        state[usize::from(VK_SHIFT.0)] = if has_shift { 0x80 } else { 0 };
        let mut text = [0; 8];
        // SAFETY: as above; the state and the text are this function's own.
        let length = unsafe { ToUnicode(key, place, Some(&state), &mut text, LEAVE_AS_IS) };
        // A dead key writes its sign too and answers with -1.
        (length != 0).then(|| char::from_u32(u32::from(text[0]))).flatten()
    })
}

#[cfg(not(windows))]
fn written(_place: u32) -> Written {
    [None; 2]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// On a US keyboard, whatever layout the tests run under.
    fn press(key: &'static str, focus: Focus) -> Option<Shortcut> {
        shortcut_on(&Keystroke::parse(key).unwrap(), focus, ENGLISH)
    }

    /// A layout by what its keys write at [`PLACES`].
    macro_rules! layout {
        ($($place:literal: $alone:literal $shift:literal),*) => {
            |place| match place {
                $($place => [Some($alone), Some($shift)],)*
                _ => [None; 2],
            }
        };
    }
    // Read from KBDUS.DLL, KBDRU.DLL, KBDFR.DLL and KBDGR.DLL of Windows 11.
    const ENGLISH: fn(u32) -> Written = layout!(0x1A: '[' '{', 0x1B: ']' '}', 0x2B: '\\' '|', 0x35: '/' '?');
    const RUSSIAN: fn(u32) -> Written = layout!(0x1A: 'х' 'Х', 0x1B: 'ъ' 'Ъ', 0x2B: '\\' '/', 0x35: '.' ',');
    const FRENCH: fn(u32) -> Written = layout!(0x1A: '^' '¨', 0x1B: '$' '£', 0x2B: '*' 'µ', 0x35: '!' '§');
    const GERMAN: fn(u32) -> Written = layout!(0x1A: 'ü' 'Ü', 0x1B: '+' '*', 0x2B: '#' '\'', 0x35: '-' '_');

    #[test]
    fn a_sign_is_known_by_its_place_under_any_layout() {
        let signs = [Shortcut::Speed(-0.05), Shortcut::Speed(0.05), Shortcut::UsualSpeed, Shortcut::Shortcuts];
        for layout in [ENGLISH, RUSSIAN, FRENCH, GERMAN] {
            for ((place, us), asked) in PLACES.into_iter().zip(signs) {
                let [Some(alone), Some(with_shift)] = layout(place) else { panic!("no key at {us}") };
                // Windows names a key by the capital it writes, and with Shift by the sign that gives.
                for key in [alone.to_string(), alone.to_uppercase().to_string(), with_shift.to_string()] {
                    let pressed = Keystroke { modifiers: gpui_kit::Modifiers::control(), key, key_char: None };
                    let found = shortcut_on(&pressed, Focus::default(), layout);
                    // A German `*` is Shift with the key of `]`, and a French one the key of `\\`.
                    assert_eq!(found, Some(asked), "{} at {us}", pressed.key);
                }
            }
        }
        // A sign of another key keeps its own name: a German `/` is Shift with 7.
        let slash = Keystroke::parse("ctrl-/").unwrap();
        assert_eq!(shortcut_on(&slash, Focus::default(), GERMAN), Some(Shortcut::Shortcuts));
        // A Cyrillic letter that is not at such a place asks for nothing.
        let letter = Keystroke::parse("ctrl-ж").unwrap();
        assert_eq!(shortcut_on(&letter, Focus::default(), RUSSIAN), None);
    }

    /// Every key of the dialog of shortcuts but those of the mouse and of the lyrics editor.
    #[test]
    fn every_shortcut_of_the_list_is_there() {
        let all = [
            ("space", Shortcut::PlayPause),
            ("ctrl-m", Shortcut::Mute),
            ("ctrl-right", Shortcut::Next),
            ("ctrl-left", Shortcut::Back),
            ("shift-right", Shortcut::Seek(10.0)),
            ("shift-left", Shortcut::Seek(-10.0)),
            ("ctrl-up", Shortcut::Volume(5.0)),
            ("ctrl-down", Shortcut::Volume(-5.0)),
            ("ctrl-s", Shortcut::Shuffle),
            ("ctrl-t", Shortcut::Repeat),
            ("ctrl-h", Shortcut::Like),
            ("ctrl-]", Shortcut::Speed(0.05)),
            ("ctrl-[", Shortcut::Speed(-0.05)),
            ("ctrl-\\", Shortcut::UsualSpeed),
            ("alt-home", Shortcut::Home),
            ("alt-left", Shortcut::PageBack),
            ("alt-right", Shortcut::PageForward),
            ("ctrl-n", Shortcut::MiniPlayer),
            ("ctrl-l", Shortcut::Lyrics),
            ("ctrl-q", Shortcut::Queue),
            ("ctrl-f", Shortcut::Search),
            ("ctrl-k", Shortcut::Search),
            ("alt-down", Shortcut::LyricsLine { is_next: true }),
            ("alt-up", Shortcut::LyricsLine { is_next: false }),
            ("ctrl-y", Shortcut::Theme),
            ("ctrl-o", Shortcut::OnTop),
            ("ctrl-/", Shortcut::Shortcuts),
            ("ctrl-a", Shortcut::SelectAll),
            ("escape", Shortcut::Unselect),
        ];
        for (key, asked) in all {
            assert_eq!(press(key, Focus::default()), Some(asked), "{key}");
        }
    }

    #[test]
    fn keys_ask_for_what_the_view_gives_them() {
        let free = Focus::default();
        assert_eq!(press("ctrl-up", free), Some(Shortcut::Volume(5.0)));
        assert_eq!(press("ctrl-l", free), Some(Shortcut::Lyrics));
        assert_eq!(press("shift-left", free), Some(Shortcut::Seek(-10.0)));
        assert_eq!(press("alt-left", free), Some(Shortcut::PageBack));
        assert_eq!(press("space", free), Some(Shortcut::PlayPause));
        assert_eq!(press("ctrl-n", free), Some(Shortcut::MiniPlayer));
        assert_eq!(press("ctrl-a", free), Some(Shortcut::SelectAll));
        assert_eq!(press("escape", free), Some(Shortcut::Unselect));
        assert_eq!(press("l", free), None);
        assert_eq!(press("ctrl-alt-q", free), None);
        assert_eq!(press("ctrl-shift-s", free), None);
    }

    #[test]
    fn a_text_field_a_dialog_and_a_control_keep_their_own_keys() {
        let typing = Focus { is_typing: true, ..Focus::default() };
        assert_eq!(press("space", typing), None);
        assert_eq!(press("shift-left", typing), None);
        assert_eq!(press("ctrl-left", typing), None);
        assert_eq!(press("ctrl-y", typing), None);
        assert_eq!(press("ctrl-s", typing), Some(Shortcut::Shuffle));
        let modal = Focus { is_modal: true, ..Focus::default() };
        assert_eq!(press("space", modal), None);
        assert_eq!(press("escape", modal), None);
        assert_eq!(press("ctrl-a", modal), None);
        assert_eq!(press("ctrl-m", modal), Some(Shortcut::Mute));
        let control = Focus { is_on_control: true, ..Focus::default() };
        assert_eq!(press("space", control), None);
        assert_eq!(press("shift-right", control), Some(Shortcut::Seek(10.0)));
    }
}
