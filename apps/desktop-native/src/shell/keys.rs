//! The window's keys (`app/keyboardShortcuts.tsx`, `utils/shortcutKey.ts`): what each of them asks
//! for. [`Shell`](super::Shell) does it.

use gpui_kit::Keystroke;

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

pub fn shortcut(pressed: &Keystroke, focus: Focus) -> Option<Shortcut> {
    let modifiers = pressed.modifiers;
    let key = by_place(&pressed.key);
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

/// A sign's key by its place on a US keyboard, whatever the layout writes there (Ctrl+`х` is Ctrl+[
/// on a Russian one). A letter needs no such help: Windows names its key in Latin under any layout.
fn by_place(key: &str) -> String {
    let mut signs = key.chars();
    match (signs.next(), signs.next()) {
        (Some(sign), None) if !sign.is_ascii_alphanumeric() => {
            us_sign(sign).map_or_else(|| key.to_owned(), String::from)
        }
        _ => key.to_owned(),
    }
}

#[cfg(windows)]
fn us_sign(sign: char) -> Option<char> {
    use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW, VkKeyScanW};
    let unit = u16::try_from(u32::from(sign)).ok()?;
    // SAFETY: both only read the keyboard layout of this thread.
    let key = unsafe { VkKeyScanW(unit) };
    if key == -1 {
        return None;
    }
    // SAFETY: as above.
    let place = unsafe { MapVirtualKeyW(u32::from(key as u16 & 0xFF), MAPVK_VK_TO_VSC) };
    Some(match place {
        0x1A => '[',
        0x1B => ']',
        0x2B => '\\',
        0x35 => '/',
        _ => return None,
    })
}

#[cfg(not(windows))]
fn us_sign(_sign: char) -> Option<char> {
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn press(key: &'static str, focus: Focus) -> Option<Shortcut> {
        shortcut(&Keystroke::parse(key).unwrap(), focus)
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
