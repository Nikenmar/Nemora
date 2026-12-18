//! Nemora started with Windows, written where the web build's `tauri-plugin-autostart` 2.7.0
//! (`auto-launch` 0.6.0) writes it, so that either build reads and changes the other's entry:
//! the value `Nemora` under the current user's `Run` key is `<exe> --autostart` (no quotes, as
//! that crate writes it), and Task Manager's switch for it under `StartupApproved\Run` is set on
//! when that key exists.

use gpui_kit::{App, Global};
use nemora_shell::shellops::{AutoLaunchBackend, toggle_auto_launch};
use windows_registry::{CURRENT_USER, Key, Type};

/// The value both builds write.
pub const NAME: &str = "Nemora";
/// What says the start was Windows'.
pub const ARGUMENT: &str = "--autostart";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
/// Task Manager's "enabled": the first byte 2, the last eight zero (`auto-launch`).
const APPROVED_ON: [u8; 12] = [2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
/// The Win32 error "the file was not found" as a registry `HRESULT`.
const NOT_FOUND: i32 = 0x8007_0002_u32 as i32;

/// The registration the settings change: there only in Nemora as installed, so that a debug build
/// or a copy of a profile never writes the user's start with Windows.
pub struct Starts(pub Registration);

impl Global for Starts {}

/// Starts Nemora with Windows or stops it, as the setting asks; nothing to do where there is no
/// [`Starts`].
pub fn register(is_on: bool, cx: &App) -> Result<(), String> {
    match cx.try_global::<Starts>() {
        Some(Starts(registration)) => toggle_auto_launch(registration, is_on),
        None => Ok(()),
    }
}

/// One registration: where its keys are and what it starts.
pub struct Registration {
    run: String,
    approved: String,
    command: String,
}

impl Registration {
    /// The registration of this executable for the current user.
    pub fn of_this_program() -> Result<Self, String> {
        let exe = std::env::current_exe().map_err(|error| format!("where Nemora is: {error}"))?;
        Ok(Self::under("", &exe.display().to_string()))
    }

    /// The same keys under `root` of the current user's hive ("" for the real ones): tests never
    /// write the real `Run` key.
    pub fn under(root: &str, exe: &str) -> Self {
        let place = |key: &str| if root.is_empty() { key.to_owned() } else { format!(r"{root}\{key}") };
        Self { run: place(RUN), approved: place(APPROVED), command: format!("{exe} {ARGUMENT}") }
    }

    /// What Windows runs, if this registration is on.
    pub fn command(&self) -> Option<String> {
        CURRENT_USER.open(&self.run).and_then(|key| key.get_string(NAME)).ok()
    }

    fn approved(&self) -> windows_registry::Result<Option<Key>> {
        match CURRENT_USER.options().read().write().open(&self.approved) {
            Ok(key) => Ok(Some(key)),
            Err(error) if error.code().0 == NOT_FOUND => Ok(None),
            Err(error) => Err(error),
        }
    }
}

impl AutoLaunchBackend for Registration {
    fn enable(&self) -> Result<(), String> {
        let written = CURRENT_USER.create(&self.run).and_then(|key| key.set_string(NAME, &self.command));
        written.map_err(|error| format!("write the start with Windows: {error}"))?;
        if let Some(key) = self.approved().map_err(|error| error.to_string())? {
            key.set_bytes(NAME, Type::Bytes, &APPROVED_ON).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    fn disable(&self) -> Result<(), String> {
        match CURRENT_USER.options().write().open(&self.run).and_then(|key| key.remove_value(NAME)) {
            Err(error) if error.code().0 != NOT_FOUND => Err(format!("remove the start with Windows: {error}")),
            _ => Ok(()),
        }
    }

    /// Registered, and not switched off in Task Manager.
    fn is_enabled(&self) -> Result<bool, String> {
        if self.command().is_none() {
            return Ok(false);
        }
        let Some(key) = self.approved().map_err(|error| error.to_string())? else { return Ok(true) };
        Ok(match key.get_value(NAME) {
            Ok(value) => value.len() < 8 || value.iter().rev().take(8).all(|byte| *byte == 0),
            Err(_) => true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{APPROVED, ARGUMENT, NAME, RUN, Registration};
    use nemora_shell::shellops::{AutoLaunchBackend, toggle_auto_launch};
    use windows_registry::{CURRENT_USER, Type};

    /// A hive of its own under the current user, removed when the test ends.
    struct Root(String);

    impl Drop for Root {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    fn root(name: &str) -> Root {
        Root(format!(r"Software\NemoraTest-{name}-{}", std::process::id()))
    }

    #[test]
    fn writes_what_the_web_build_writes() {
        let root = root("write");
        let registration = Registration::under(&root.0, r"C:\Program Files\Nemora\nemora.exe");
        assert!(!registration.is_enabled().unwrap());
        toggle_auto_launch(&registration, true).unwrap();
        let run = CURRENT_USER.open(format!(r"{}\{RUN}", root.0)).unwrap();
        assert_eq!(run.get_string(NAME).unwrap(), format!(r"C:\Program Files\Nemora\nemora.exe {ARGUMENT}"));
        toggle_auto_launch(&registration, false).unwrap();
        assert_eq!(registration.command(), None);
        // Off twice is still off.
        registration.disable().unwrap();
    }

    #[test]
    fn task_managers_switch_is_read_and_set() {
        let root = root("approved");
        let approved = CURRENT_USER.create(format!(r"{}\{APPROVED}", root.0)).unwrap();
        let registration = Registration::under(&root.0, r"C:\Nemora\nemora.exe");
        registration.enable().unwrap();
        assert!(registration.is_enabled().unwrap());
        // Switched off in Task Manager: the first byte 3 and a time in the last eight.
        approved.set_bytes(NAME, Type::Bytes, &[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]).unwrap();
        assert!(!registration.is_enabled().unwrap());
        toggle_auto_launch(&registration, true).unwrap();
        assert_eq!(&*approved.get_value(NAME).unwrap(), &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    }
}
