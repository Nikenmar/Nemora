//! The versions in a song's context menu (`other/versionMenu.tsx`, 3.0.5): Make version and Switch
//! version with the presets and the panel's sound; on a version's own row, Rename, Change sound, Save
//! as file and Remove. Here are its items, with the act of each; the window draws them.

use nemora_i18n::{Catalog, Options};

use crate::player::ReverbSize;
use crate::sound::{Preset, REVERB_CHIP, Sound, SoundBoard, own_name, version_tag};

/// The bits of a saved file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FileFormat {
    Wav24,
    Float,
}

impl FileFormat {
    pub const ALL: [Self; 2] = [Self::Wav24, Self::Float];

    /// As the core names it.
    pub fn name(self) -> &'static str {
        match self {
            Self::Wav24 => "wav24",
            Self::Float => "float",
        }
    }
}

/// What an item does.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// The song gets a version, a row of its own.
    Make {
        name: String,
        sound: Sound,
    },
    /// The song itself plays with the sound; with none, as it is in its file.
    Switch(Option<Sound>),
    /// Asks for a name for the version.
    Rename(i64),
    /// Opens the sound panel, which changes the version that plays.
    ChangeSound,
    /// Asks where and renders the version there, under its tag.
    Save {
        name: String,
        format: FileFormat,
    },
    Remove(i64),
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Entry { label: String, icon: Option<&'static str>, is_disabled: bool, act: Act },
    Menu { label: String, icon: &'static str, items: Vec<Item> },
    Line,
}

/// The version a row's id names (`<song>:v<id>`), if it is one.
pub fn version_id(view_id: &str) -> Option<i64> {
    let (_, id) = view_id.rsplit_once(":v")?;
    id.bytes().all(|byte| byte.is_ascii_digit()).then(|| id.parse().ok())?
}

fn entry(label: String, act: Act) -> Item {
    Item::Entry { label, icon: None, is_disabled: false, act }
}

fn preset_sound(semitones: f64, reverb: f64) -> Sound {
    Sound { semitones, keep_pitch: false, reverb, size: ReverbSize::Hall }
}

/// The items for the row `view_id`. `version` is the version's name and sound when the row is one,
/// `playing` the row in the player.
pub fn items(
    view_id: &str,
    version: Option<(&str, &Sound)>,
    playing: &str,
    sounds: &SoundBoard,
    texts: &Catalog,
) -> Vec<Item> {
    let say = |key: &str| texts.t(key, &Options::new());
    let named = |key: &str, name: &str| texts.t(key, &Options::new().text("name", name));
    if let Some(id) = version_id(view_id) {
        let icon = |icon, label, act| Item::Entry { label, icon: Some(icon), is_disabled: false, act };
        let is_playing = playing == view_id;
        let name = version.map(|(name, sound)| version_tag(name, sound)).unwrap_or_default();
        let save = FileFormat::ALL.map(|format| {
            entry(say(&format!("versions.format.{}", format.name())), Act::Save { name: name.clone(), format })
        });
        return vec![
            icon("edit", say("versions.rename"), Act::Rename(id)),
            Item::Entry {
                label: say(if is_playing { "versions.changeSound" } else { "versions.changeSoundPlayFirst" }),
                icon: Some("speed"),
                is_disabled: !is_playing,
                act: Act::ChangeSound,
            },
            Item::Menu { label: say("versions.saveFile"), icon: "save", items: save.into() },
            icon("delete", say("versions.remove"), Act::Remove(id)),
        ];
    }

    let presets = || Preset::ALL.into_iter().filter(|preset| *preset != Preset::Original);
    let with_reverb = preset_sound(Preset::Slowed.semitones(), REVERB_CHIP);
    let current = *sounds.panel();
    let current_name = current.tag();
    let from_current = |act| Item::Entry {
        label: match &current_name {
            Some(name) => named("versions.fromCurrent", name),
            None => say("versions.fromCurrentNone"),
        },
        icon: None,
        is_disabled: current_name.is_none(),
        act,
    };

    let mut make: Vec<Item> = presets()
        .map(|preset| {
            let sound = preset_sound(preset.semitones(), 0.0);
            entry(say(preset.label()), Act::Make { name: own_name(&sound), sound })
        })
        .collect();
    make.extend([
        entry(
            format!("{} + Reverb", say(Preset::Slowed.label())),
            Act::Make { name: "Slowed + Reverb".to_owned(), sound: with_reverb },
        ),
        Item::Line,
        from_current(Act::Make { name: current_name.clone().unwrap_or_default(), sound: current }),
    ]);

    let mut switch: Vec<Item> = presets()
        .map(|preset| entry(say(preset.label()), Act::Switch(Some(preset_sound(preset.semitones(), 0.0)))))
        .collect();
    switch.extend([
        entry("Slowed + Reverb".to_owned(), Act::Switch(Some(with_reverb))),
        Item::Line,
        from_current(Act::Switch(Some(current))),
    ]);
    let own = sounds.own_of(view_id);
    if own.is_some() {
        switch.push(Item::Entry {
            label: say("versions.backToOriginal"),
            icon: Some("undo"),
            is_disabled: false,
            act: Act::Switch(None),
        });
    }
    let switch_label = own.map_or_else(|| say("versions.switch"), |own| named("versions.switchedTo", &own_name(own)));
    vec![
        Item::Menu { label: say("versions.make"), icon: "library_add", items: make },
        Item::Menu { label: switch_label, icon: "swap_horiz", items: switch },
    ]
}
