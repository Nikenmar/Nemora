//! Nemora in the notification area, as the web build has it (`platform/shell/tauri.ts` on
//! `tray-icon` 0.25): Nemora's icon with the tooltip "Nemora"; a left or right click opens the
//! menu "Show/Hide Nemora", a separator, "Exit"; a double click shows or hides the window. The icon
//! comes back when Explorer restarts. The icon lives on a thread of its own and tells the window
//! what was asked through a channel.

use std::ffi::c_void;
use std::thread::JoinHandle;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CREATESTRUCTW, ChangeWindowMessageFilterEx, CreatePopupMenu, CreateWindowExW, DefWindowProcW,
    DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW, GWLP_USERDATA, GetCursorPos, GetMessageW,
    GetSystemMetrics, GetWindowLongPtrW, HICON, IDI_APPLICATION, IMAGE_ICON, LR_DEFAULTCOLOR, LoadIconW, LoadImageW,
    MF_SEPARATOR, MF_STRING, MSG, MSGFLT_ALLOW, PostMessageW, PostQuitMessage, RegisterClassExW,
    RegisterWindowMessageW, SM_CXSMICON, SM_CYSMICON, SetForegroundWindow, SetWindowLongPtrW, TPM_BOTTOMALIGN,
    TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu, TranslateMessage, WM_APP, WM_CLOSE, WM_CREATE,
    WM_DESTROY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSEXW, WS_OVERLAPPED,
};
use windows::core::{PCWSTR, w};

/// What the tray asks of the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// Show a hidden window, hide a shown one.
    ShowOrHide,
    /// Quit Nemora, keeping where it stopped.
    Exit,
}

/// The tray's own message: the icon was clicked.
const CLICKED: u32 = WM_APP + 1;
/// The id of Nemora's one icon.
const ICON_ID: u32 = 1;
const SHOW_OR_HIDE: usize = 1;
const EXIT: usize = 2;

/// The icon in the notification area; dropped, it goes away.
pub struct Tray {
    window: HWND,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: the window belongs to the thread joined below; closing it ends that thread's loop.
        let _ = unsafe { PostMessageW(Some(self.window), WM_CLOSE, WPARAM(0), LPARAM(0)) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// What the tray's window keeps between its messages.
struct State {
    asks: async_channel::Sender<Ask>,
    icon: HICON,
    /// The message Explorer sends every top-level window when the taskbar is made anew.
    taskbar_made: u32,
    shows_icon: bool,
}

/// Puts Nemora's icon in the notification area; what is asked of it comes on `asks`. Without
/// `shows_icon` only the tray's window is made, for a check run that must not reach the user's
/// notification area and sends the window the clicks itself.
pub fn start(asks: async_channel::Sender<Ask>, shows_icon: bool) -> Result<Tray, String> {
    let (made, window) = std::sync::mpsc::channel::<Result<isize, String>>();
    let thread = std::thread::Builder::new()
        .name("tray".to_owned())
        .spawn(move || {
            // SAFETY: the class and the window live as long as this thread's loop; the state is
            // handed to the window and taken back as it is destroyed.
            unsafe {
                let module = GetModuleHandleW(None).map(Into::into).ok();
                let class = w!("Nemora.Tray");
                let class_info = WNDCLASSEXW {
                    cbSize: size_of::<WNDCLASSEXW>() as u32,
                    lpfnWndProc: Some(receive),
                    hInstance: module.unwrap_or_default(),
                    lpszClassName: class,
                    ..Default::default()
                };
                RegisterClassExW(&raw const class_info);
                // Nemora's icon at the size of the notification area, from the executable (build.rs).
                let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
                let icon = LoadImageW(
                    module,
                    PCWSTR(std::ptr::without_provenance(1)),
                    IMAGE_ICON,
                    width,
                    height,
                    LR_DEFAULTCOLOR,
                )
                .map(|handle| HICON(handle.0))
                .or_else(|_| LoadIconW(None, IDI_APPLICATION))
                .unwrap_or_default();
                let taskbar_made = RegisterWindowMessageW(w!("TaskbarCreated"));
                let state = Box::into_raw(Box::new(State { asks, icon, taskbar_made, shows_icon }));
                // A top-level window that is never shown: Explorer's broadcast reaches it, which a
                // message-only window would not get.
                let window = CreateWindowExW(
                    Default::default(),
                    class,
                    w!("Nemora tray"),
                    WS_OVERLAPPED,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    module,
                    Some(state.cast::<c_void>().cast_const()),
                );
                let window = match window {
                    Ok(window) => window,
                    Err(error) => {
                        drop(Box::from_raw(state));
                        let _ = made.send(Err(error.to_string()));
                        return;
                    }
                };
                // Explorer's broadcast reaches an elevated Nemora too.
                let _ = ChangeWindowMessageFilterEx(window, taskbar_made, MSGFLT_ALLOW, None);
                // Explorer may not be up yet (a start with Windows): the icon then comes with its
                // broadcast.
                if shows_icon {
                    show_icon(window, icon);
                }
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
    Ok(Tray { window: HWND(window as *mut c_void), thread: Some(thread) })
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: window, uID: ICON_ID, ..Default::default() }
}

/// Adds the icon; false if the notification area is not there yet.
fn show_icon(window: HWND, icon: HICON) -> bool {
    let mut data = icon_data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    data.uCallbackMessage = CLICKED;
    data.hIcon = icon;
    for (place, unit) in data.szTip.iter_mut().zip("Nemora".encode_utf16()) {
        *place = unit;
    }
    // SAFETY: the data is complete for NIM_ADD and lives through the call.
    unsafe { Shell_NotifyIconW(NIM_ADD, &raw const data) }.as_bool()
}

/// The menu at the cursor, as the web build's: what was chosen in it, if anything.
fn menu(window: HWND) -> Option<Ask> {
    // SAFETY: a menu made, shown and destroyed here, owned by the tray's own window.
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        let _ = AppendMenuW(menu, MF_STRING, SHOW_OR_HIDE, w!("Show/Hide Nemora"));
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, EXIT, w!("Exit"));
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&raw mut cursor);
        // The window comes forward so that a click elsewhere closes the menu.
        let _ = SetForegroundWindow(window);
        let flags = TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RETURNCMD | TPM_NONOTIFY;
        let chosen = TrackPopupMenu(menu, flags, cursor.x, cursor.y, None, window, None).0 as usize;
        // As the shell asks after a menu of the notification area.
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match chosen {
            SHOW_OR_HIDE => Some(Ask::ShowOrHide),
            EXIT => Some(Ask::Exit),
            _ => None,
        }
    }
}

/// The window's messages: the state comes with `WM_CREATE` and goes with `WM_DESTROY`.
unsafe extern "system" fn receive(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Windows passes each message the data that goes with it; the state pointer is the one
    // `start` boxed, kept in the window's user data between WM_CREATE and WM_DESTROY.
    unsafe {
        let state = GetWindowLongPtrW(window, GWLP_USERDATA) as *const State;
        match message {
            WM_CREATE => {
                let create = &*(lparam.0 as *const CREATESTRUCTW);
                SetWindowLongPtrW(window, GWLP_USERDATA, create.lpCreateParams as isize);
                LRESULT(0)
            }
            CLICKED => {
                let asked = match lparam.0 as u32 {
                    WM_LBUTTONUP | WM_RBUTTONUP => menu(window),
                    WM_LBUTTONDBLCLK => Some(Ask::ShowOrHide),
                    _ => None,
                };
                if let (Some(ask), Some(state)) = (asked, state.as_ref()) {
                    let _ = state.asks.try_send(ask);
                }
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(window);
                LRESULT(0)
            }
            WM_DESTROY => {
                let data = icon_data(window);
                let _ = Shell_NotifyIconW(NIM_DELETE, &raw const data);
                let state = SetWindowLongPtrW(window, GWLP_USERDATA, 0) as *mut State;
                if !state.is_null() {
                    let state = Box::from_raw(state);
                    let _ = DestroyIcon(state.icon);
                }
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => match state.as_ref() {
                Some(state) if message == state.taskbar_made && state.shows_icon => {
                    show_icon(window, state.icon);
                    LRESULT(0)
                }
                _ => DefWindowProcW(window, message, wparam, lparam),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Ask, CLICKED, start};
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_LBUTTONDBLCLK, WM_MOUSEMOVE};

    #[test]
    fn a_double_click_shows_or_hides_the_window() {
        let (asks, asked) = async_channel::unbounded();
        let tray = start(asks, false).unwrap();
        // SAFETY: the tray's own window, sent what Explorer sends it.
        unsafe {
            SendMessageW(tray.window, CLICKED, Some(WPARAM(0)), Some(LPARAM(WM_MOUSEMOVE as isize)));
            SendMessageW(tray.window, CLICKED, Some(WPARAM(0)), Some(LPARAM(WM_LBUTTONDBLCLK as isize)));
        }
        assert_eq!(asked.try_recv(), Ok(Ask::ShowOrHide));
        assert!(asked.try_recv().is_err());
        drop(tray);
        assert!(asked.is_closed());
    }
}
