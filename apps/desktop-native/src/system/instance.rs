//! One Nemora at a time, the web build's way (`tauri-plugin-single-instance` 2.5 on Windows): a
//! named mutex `<id>-sim` says one runs, and its hidden window `<id>-siw` of class `<id>-sic`
//! takes the arguments of every later start as `WM_COPYDATA`: the working folder, then each
//! argument, NUL between them. With the web build's names the two builds are one application to
//! each other: whichever starts second hands its file to the one that runs, so the two never play
//! at once, during an update included.

use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CREATESTRUCTW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    FindWindowW, GWL_STYLE, GWLP_USERDATA, GetMessageW, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindow, MSG,
    RegisterClassExW, SMTO_NORMAL, SendMessageTimeoutW, SetWindowLongPtrW, TranslateMessage, WM_CLOSE, WM_COPYDATA,
    WM_CREATE, WM_DESTROY, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    WS_OVERLAPPED, WS_POPUP, WS_VISIBLE,
};
use windows::core::PCWSTR;

/// The installed Nemora's name: the web build's `identifier`.
pub const INSTALLED: &str = "com.cmrdevs.nemora";

/// The plugin's older message: the folder and the arguments joined by `|`, NUL at the end.
const JOINED_BY_BAR: usize = 1542;
/// Its message now: the folder and the arguments joined by NUL.
const JOINED_BY_NUL: usize = 1543;
/// As long as the plugin waits for the running instance to take the arguments.
const FORWARD_TIMEOUT_MS: u32 = 5_000;
/// How long a second start waits for the first one, which may be starting itself, or ending: then it
/// still sends its last sync (`LastSync` in `player.rs`, up to 5 s) and hears nobody any more.
const LOOK_FOR: Duration = Duration::from_secs(8);

/// The arguments of a later start, as it was given them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Arguments {
    /// The folder it was started in, to read relative paths from.
    pub folder: PathBuf,
    /// Its arguments, the executable's own path first.
    pub args: Vec<String>,
}

/// What [`claim`] found.
pub enum Claim {
    /// This is the one that runs: the arguments of later starts come through the receiver for as
    /// long as the [`Instance`] lives.
    First(Instance, mpsc::Receiver<Arguments>),
    /// Another one runs and has these arguments now; this one has nothing left to do.
    Handed,
}

/// The mutex and the window that make this the instance that runs.
pub struct Instance {
    mutex: HANDLE,
    window: HWND,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// Where later starts come to the instance that runs. Its number is a window's, to be used from any
/// thread.
#[derive(Clone, Copy)]
pub struct Door(isize);

impl Door {
    /// Takes no more starts: the next one waits until this instance is gone and runs on its own. The
    /// window is gone on return, or a start could still be taken by nobody.
    pub fn shut(self) {
        if self.0 != 0 {
            let window = HWND(self.0 as *mut c_void);
            // SAFETY: a plain message; a window that is gone already does not get it.
            unsafe { SendMessageTimeoutW(window, WM_CLOSE, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1_000, None) };
        }
    }
}

impl Instance {
    pub fn door(&self) -> Door {
        Door(self.window.0 as isize)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        // The window belongs to the thread joined below; closing it ends that thread's loop.
        self.door().shut();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        // SAFETY: the handle CreateMutexW gave this instance, closed once.
        let _ = unsafe { windows::Win32::Foundation::CloseHandle(self.mutex) };
    }
}

/// The name a build goes by. The installed Nemora's when it opens the installed profile; a build
/// working on a copy of a profile goes by a name of that copy, so that it never hands its
/// arguments to the user's own Nemora and two copies can run side by side.
pub fn name_for(profile: Option<&Path>) -> String {
    match profile {
        None => INSTALLED.to_owned(),
        Some(profile) => {
            let path = std::path::absolute(profile).unwrap_or_else(|_| profile.to_owned());
            let text = path.to_string_lossy().to_lowercase();
            // FNV-1a: the same folder gives the same name in every build.
            let hash = text
                .bytes()
                .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
            format!("{INSTALLED}.copy-{hash:016x}")
        }
    }
}

/// Becomes the instance that runs under `name`, or hands `args` (started in `folder`) to the one
/// that already does. One that is ending is waited for.
pub fn claim(name: &str, folder: &Path, args: &[String]) -> Claim {
    let started = Instant::now();
    loop {
        if let Some(claim) = try_claim(name, folder, args) {
            return claim;
        }
        if started.elapsed() > LOOK_FOR {
            log::warn!("Nemora runs, but did not take the arguments of this start");
            return Claim::Handed;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// `None` if there is an instance and nobody to hear this start.
fn try_claim(name: &str, folder: &Path, args: &[String]) -> Option<Claim> {
    let mutex_name = wide(&format!("{name}-sim"));
    // SAFETY: a named mutex this process owns from now on; the name lives through the call.
    let mutex = unsafe { CreateMutexW(None, true, PCWSTR(mutex_name.as_ptr())) };
    // SAFETY: read right after the call that set it.
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    Some(match mutex {
        Ok(mutex) if !exists => match listen(name) {
            Ok((window, thread, arguments)) => {
                Claim::First(Instance { mutex, window, thread: Some(thread) }, arguments)
            }
            Err(error) => {
                log::warn!("later starts cannot reach this one: {error}");
                let (_, arguments) = mpsc::channel();
                Claim::First(Instance { mutex, window: HWND::default(), thread: None }, arguments)
            }
        },
        Ok(mutex) => {
            // SAFETY: our handle to the other instance's mutex, which has to go with that instance.
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(mutex) };
            hand(name, folder, args)?;
            Claim::Handed
        }
        Err(error) => {
            log::warn!("no mutex for one instance: {error}");
            let (_, arguments) = mpsc::channel();
            Claim::First(Instance { mutex: HANDLE::default(), window: HWND::default(), thread: None }, arguments)
        }
    })
}

/// Sends the arguments to the window of the instance that runs under `name`, letting it come to the
/// front. `None` if there is no such window, or none any more.
fn hand(name: &str, folder: &Path, args: &[String]) -> Option<()> {
    let (class, title) = (wide(&format!("{name}-sic")), wide(&format!("{name}-siw")));
    // SAFETY: both names live through the call.
    let window = unsafe { FindWindowW(PCWSTR(class.as_ptr()), PCWSTR(title.as_ptr())) };
    let window = window.ok().filter(|window| !window.is_invalid())?;
    let mut process = 0;
    // SAFETY: a window handle FindWindowW gave; the id is written into a local.
    unsafe { GetWindowThreadProcessId(window, Some(&raw mut process)) };
    if process != 0 {
        // Windows lets the one that runs come to the front only if this start hands it the right.
        // SAFETY: a plain call with a process id.
        let _ = unsafe { AllowSetForegroundWindow(process) };
    }
    let data = encode(folder, args);
    let copy =
        COPYDATASTRUCT { dwData: JOINED_BY_NUL, cbData: data.len() as u32, lpData: data.as_ptr() as *mut c_void };
    // SAFETY: the structure and its data live until SendMessageTimeoutW returns.
    let sent = unsafe {
        SendMessageTimeoutW(
            window,
            WM_COPYDATA,
            WPARAM(0),
            LPARAM(&raw const copy as isize),
            SMTO_NORMAL,
            FORWARD_TIMEOUT_MS,
            None,
        )
    };
    // SAFETY: a plain question about a handle.
    if sent.0 == 0 && unsafe { IsWindow(Some(window)) }.as_bool() {
        // It is there and too busy to answer: it may still take them.
        log::warn!("Nemora runs, but did not answer this start");
    } else if sent.0 == 0 {
        return None;
    }
    Some(())
}

/// The folder and the arguments as the plugin sends them: NUL between them, none at the end.
fn encode(folder: &Path, args: &[String]) -> Vec<u8> {
    let mut data = folder.to_string_lossy().into_owned();
    for arg in args {
        data.push('\0');
        data.push_str(arg);
    }
    data.into_bytes()
}

/// What the plugin's window makes of a `WM_COPYDATA`: either message, the older one cut at its NUL.
fn decode(kind: usize, bytes: &[u8]) -> Option<Arguments> {
    let (separator, bytes) = match kind {
        JOINED_BY_NUL => ('\0', bytes),
        JOINED_BY_BAR => ('|', bytes.split(|byte| *byte == 0).next().unwrap_or_default()),
        _ => return None,
    };
    let text = String::from_utf8_lossy(bytes);
    let mut parts = text.split(separator);
    let folder = PathBuf::from(parts.next().unwrap_or_default());
    Some(Arguments { folder, args: parts.map(str::to_owned).collect() })
}

/// The window later starts look for, on a thread of its own with its own messages.
fn listen(name: &str) -> Result<(HWND, std::thread::JoinHandle<()>, mpsc::Receiver<Arguments>), String> {
    let (class, title) = (format!("{name}-sic"), format!("{name}-siw"));
    let (arguments, received) = mpsc::channel::<Arguments>();
    let (made, window) = mpsc::channel::<Result<isize, String>>();
    let thread = std::thread::Builder::new()
        .name("one instance".to_owned())
        .spawn(move || {
            let (class, title) = (wide(&class), wide(&title));
            let sender = Box::into_raw(Box::new(arguments));
            // SAFETY: the class and the window live as long as this thread's loop; the sender is
            // handed to the window and taken back as it is destroyed.
            unsafe {
                let module = GetModuleHandleW(None).map(Into::into).ok();
                let class_info = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(receive),
                    hInstance: module.unwrap_or_default(),
                    lpszClassName: PCWSTR(class.as_ptr()),
                    ..Default::default()
                };
                RegisterClassExW(&raw const class_info);
                // The plugin's window: layered and see-through, never in the taskbar, and visible
                // so that it is a top-level window FindWindowW finds.
                let window = CreateWindowExW(
                    WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOOLWINDOW,
                    PCWSTR(class.as_ptr()),
                    PCWSTR(title.as_ptr()),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    module,
                    Some(sender.cast::<c_void>().cast_const()),
                );
                let window = match window {
                    Ok(window) => window,
                    Err(error) => {
                        drop(Box::from_raw(sender));
                        let _ = made.send(Err(error.to_string()));
                        return;
                    }
                };
                SetWindowLongPtrW(window, GWL_STYLE, (WS_VISIBLE.0 | WS_POPUP.0) as isize);
                let _ = made.send(Ok(window.0 as isize));
                let mut message = MSG::default();
                while GetMessageW(&raw mut message, None, 0, 0).as_bool() {
                    let _ = TranslateMessage(&raw const message);
                    DispatchMessageW(&raw const message);
                }
            }
        })
        .map_err(|error| error.to_string())?;
    let window = window.recv().map_err(|error| error.to_string())??;
    Ok((HWND(window as *mut c_void), thread, received))
}

/// The window's messages: the sender comes with `WM_CREATE` and goes with `WM_DESTROY`.
unsafe extern "system" fn receive(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes each message the data that goes with it; the sender pointer is the one
    // `listen` boxed, kept in the window's user data between WM_CREATE and WM_DESTROY.
    unsafe {
        match message {
            WM_CREATE => {
                let create = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
                LRESULT(0)
            }
            WM_COPYDATA => {
                let copy = &*(lparam.0 as *const COPYDATASTRUCT);
                let bytes = if copy.lpData.is_null() {
                    &[][..]
                } else {
                    std::slice::from_raw_parts(copy.lpData as *const u8, copy.cbData as usize)
                };
                let sender = GetWindowLongPtrW(window, GWLP_USERDATA) as *const mpsc::Sender<Arguments>;
                match (decode(copy.dwData, bytes), sender.as_ref()) {
                    (Some(arguments), Some(sender)) => {
                        let _ = sender.send(arguments);
                        LRESULT(1)
                    }
                    _ => LRESULT(1),
                }
            }
            WM_CLOSE => {
                let _ = DestroyWindow(window);
                LRESULT(0)
            }
            WM_DESTROY => {
                let sender = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut mpsc::Sender<Arguments>;
                if !sender.is_null() {
                    drop(Box::from_raw(sender));
                }
                windows::Win32::UI::WindowsAndMessaging::PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(window, message, wparam, lparam),
        }
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(test)]
mod tests {
    use super::{Arguments, Claim, INSTALLED, JOINED_BY_BAR, JOINED_BY_NUL, claim, decode, encode, name_for};
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    #[test]
    fn the_message_is_the_plugins() {
        let data = encode(Path::new(r"C:\Music"), &["nemora.exe".to_owned(), "a|b.flac".to_owned()]);
        assert_eq!(data, b"C:\\Music\0nemora.exe\0a|b.flac");
        let read = decode(JOINED_BY_NUL, &data).expect("the plugin's message");
        assert_eq!(
            read,
            Arguments { folder: PathBuf::from(r"C:\Music"), args: vec!["nemora.exe".into(), "a|b.flac".into()] }
        );
        // An older plugin: joined by bars, NUL at the end.
        let read = decode(JOINED_BY_BAR, b"C:\\Music|nemora.exe|song.mp3\0").expect("the older message");
        assert_eq!(read.args, ["nemora.exe", "song.mp3"]);
        assert_eq!(decode(7, b"anything"), None);
    }

    #[test]
    fn a_copy_of_a_profile_has_a_name_of_its_own() {
        assert_eq!(name_for(None), INSTALLED);
        let copy = name_for(Some(Path::new(r"E:\tmp\profile")));
        assert!(copy.starts_with("com.cmrdevs.nemora.copy-"), "{copy}");
        assert_eq!(copy, name_for(Some(Path::new(r"E:\TMP\Profile"))));
        assert_ne!(copy, name_for(Some(Path::new(r"E:\tmp\other"))));
    }

    #[test]
    fn a_later_start_hands_its_arguments_to_the_first() {
        let name = format!("nemora-test-{}", std::process::id());
        let Claim::First(first, arguments) = claim(&name, Path::new(r"C:\"), &[]) else {
            panic!("nothing runs under {name} yet");
        };
        let args = vec!["nemora.exe".to_owned(), r"D:\Music\song.flac".to_owned()];
        assert!(matches!(claim(&name, Path::new(r"D:\Music"), &args), Claim::Handed));
        let got = arguments.recv_timeout(Duration::from_secs(5)).expect("the first one hears the second");
        assert_eq!(got, Arguments { folder: PathBuf::from(r"D:\Music"), args });
        drop(first);
        // Gone with its instance: the next start under the name runs on its own.
        let Claim::First(again, _) = claim(&name, Path::new(r"C:\"), &[]) else { panic!("the first one is gone") };
        drop(again);
    }

    #[test]
    fn a_start_while_the_first_one_ends_waits_and_runs_on_its_own() {
        let name = format!("nemora-test-ending-{}", std::process::id());
        let Claim::First(first, _arguments) = claim(&name, Path::new(r"C:\"), &[]) else {
            panic!("nothing runs under {name} yet");
        };
        // The window is closed and the last sync goes out.
        first.door().shut();
        let next = std::thread::spawn(move || matches!(claim(&name, Path::new(r"C:\"), &[]), Claim::First(..)));
        std::thread::sleep(Duration::from_millis(300));
        assert!(!next.is_finished(), "two at once on one profile");
        drop(first);
        assert!(next.join().unwrap(), "nothing was opened");
    }
}
