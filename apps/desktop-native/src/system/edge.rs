//! Microsoft Edge without a window, driven over the DevTools protocol, for the pages only a browser
//! can read (an artist's page on Spotify). New in 3.1.0.
//!
//! One Edge at a time, started when a page is wanted and closed after a while without one. It runs
//! in a job object that ends it with Nemora, crash or not, and with a profile of its own in Nemora's
//! profile, never the user's. It loads no pictures, fonts or media. Its DevTools listen on a port of
//! 127.0.0.1 that Edge picks and writes into that profile.
//!
//! Measured on 2026-12-20: Edge ready in 0.3 s, an artist's page read in 0.9 to 1.7 s, some 90 MB
//! for all of its processes.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, OpenThread, ResumeThread, THREAD_SUSPEND_RESUME,
};
use windows::core::PCWSTR;

/// The folder of Nemora's profile Edge keeps its own profile in.
const FOLDER: &str = "spotify-browser";
/// How long Edge stays without a page to read.
const IDLE: Duration = Duration::from_secs(120);
/// How long Edge has to start, and to answer a command.
const START: Duration = Duration::from_secs(20);
const ANSWER: Duration = Duration::from_secs(20);
/// The largest message read from Edge: a page's script answers in a few kilobytes.
const LARGEST: u64 = 64 << 20;
/// Pictures are not loaded (`imagesEnabled=false`), nor these.
const BLOCKED: [&str; 7] = ["*.woff", "*.woff2", "*.ttf", "*.otf", "*.mp3", "*.mp4", "*.webm"];

/// The Edge kept between pages, and when it was used last.
static KEPT: Mutex<Option<(Edge, Instant)>> = Mutex::new(None);

/// Does `work` with the Edge kept between pages, started first if there is none. An Edge that failed
/// is closed; the next page starts another.
pub fn with<T>(profile: &Path, work: impl FnOnce(&mut Edge) -> Result<T, String>) -> Result<T, String> {
    let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
    let mut edge = match kept.take() {
        Some((edge, _)) => edge,
        None => {
            let edge = Edge::start(&profile.join(FOLDER))?;
            close_when_idle();
            edge
        }
    };
    // A page left open goes on working: Edge waits for the next with an empty one.
    let done = work(&mut edge).and_then(|done| edge.go("about:blank").map(|()| done));
    if done.is_ok() {
        *kept = Some((edge, Instant::now()));
    }
    done
}

/// Closes the kept Edge once it has had nothing to do for [`IDLE`].
fn close_when_idle() {
    let watch = std::thread::Builder::new().name("nemora-edge-idle".into()).spawn(|| {
        loop {
            std::thread::sleep(Duration::from_secs(10));
            let mut kept = KEPT.lock().unwrap_or_else(PoisonError::into_inner);
            match &*kept {
                Some((_, used)) if used.elapsed() < IDLE => {}
                Some(_) => {
                    *kept = None;
                    return;
                }
                // It failed and was closed: whoever starts another watches that one.
                None => return,
            }
        }
    });
    if let Err(error) = watch {
        log::warn!("Edge's idle watch: {error}");
    }
}

/// Where Edge is: the address Windows keeps for it, else its usual folders. Chrome does as well.
fn browser() -> Option<PathBuf> {
    const KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths";
    let registered = ["msedge.exe", "chrome.exe"].into_iter().find_map(|exe| {
        [windows_registry::LOCAL_MACHINE, windows_registry::CURRENT_USER].into_iter().find_map(|root| {
            let path = root.open(format!(r"{KEY}\{exe}")).and_then(|key| key.get_string("")).ok()?;
            let path = PathBuf::from(path.trim_matches('"'));
            path.is_file().then_some(path)
        })
    });
    registered.or_else(|| {
        ["ProgramFiles(x86)", "ProgramFiles"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|folder| Path::new(&folder).join(r"Microsoft\Edge\Application\msedge.exe"))
            .find(|path| path.is_file())
    })
}

/// Edge, and the page it reads in.
pub struct Edge {
    child: Child,
    job: HANDLE,
    socket: Socket,
    /// The DevTools session of its page.
    session: String,
    next: u64,
}

// The job's handle is only closed, on whichever thread drops it.
unsafe impl Send for Edge {}

impl Edge {
    fn start(profile: &Path) -> Result<Self, String> {
        let exe = browser().ok_or("no Edge on this computer")?;
        std::fs::create_dir_all(profile).map_err(|error| error.to_string())?;
        // Edge writes its port here once it listens; one left by an Edge that was ended is no answer.
        let port_file = profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);
        let mut child = Command::new(&exe)
            .args([
                "--headless=new",
                "--disable-gpu",
                "--no-first-run",
                "--no-default-browser-check",
                "--mute-audio",
                "--disable-extensions",
                "--disable-sync",
                "--disable-background-networking",
                "--disable-component-update",
                "--blink-settings=imagesEnabled=false",
                "--disk-cache-size=33554432",
                "--lang=en-US",
                "--window-size=1600,1000",
                "--remote-debugging-port=0",
            ])
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags((CREATE_SUSPENDED | CREATE_NO_WINDOW).0)
            .spawn()
            .map_err(|error| format!("Edge did not start: {error}"))?;
        // In the job before it runs, so that every process it starts is in it too.
        let job = match jailed(&child) {
            Ok(job) => job,
            Err(error) => {
                let _ = child.kill();
                return Err(error);
            }
        };
        let mut edge = Self { child, job, socket: Socket::idle(), session: String::new(), next: 0 };
        edge.connect(&port_file)?;
        log::info!("Edge started for the pages of artists: {}", exe.display());
        Ok(edge)
    }

    fn connect(&mut self, port_file: &Path) -> Result<(), String> {
        let started = Instant::now();
        let (port, path) = loop {
            if let Ok(Some(status)) = self.child.try_wait() {
                return Err(format!("Edge ended at once: {status}"));
            }
            let written = std::fs::read_to_string(port_file).unwrap_or_default();
            if let [port, path, ..] = written.lines().collect::<Vec<_>>()[..]
                && let Ok(port) = port.trim().parse::<u16>()
            {
                break (port, path.trim().to_owned());
            }
            if started.elapsed() > START {
                return Err("Edge did not open its DevTools".to_owned());
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        self.socket = Socket::open(port, &path)?;
        let target = self.call("Target.createTarget", json!({ "url": "about:blank" }), false)?;
        let target = target["targetId"].as_str().ok_or("Edge made no page")?.to_owned();
        let attached = self.call("Target.attachToTarget", json!({ "targetId": target, "flatten": true }), false)?;
        self.session = attached["sessionId"].as_str().ok_or("Edge gave no session")?.to_owned();
        self.page("Network.enable", json!({}))?;
        // The scripts read the page in English.
        self.page("Network.setExtraHTTPHeaders", json!({ "headers": { "Accept-Language": "en-US,en;q=0.9" } }))?;
        self.page("Network.setBlockedURLs", json!({ "urls": BLOCKED }))?;
        Ok(())
    }

    /// Opens `url` in its page.
    pub fn go(&mut self, url: &str) -> Result<(), String> {
        let gone = self.page("Page.navigate", json!({ "url": url }))?;
        match gone["errorText"].as_str() {
            Some(error) if !error.is_empty() => Err(format!("{url}: {error}")),
            _ => Ok(()),
        }
    }

    /// What a script gives in its page.
    pub fn evaluate(&mut self, script: &str) -> Result<Value, String> {
        let done = self.page("Runtime.evaluate", json!({ "expression": script, "returnByValue": true }))?;
        if let Some(thrown) = done.get("exceptionDetails") {
            return Err(format!("the script failed: {}", thrown["exception"]["description"]));
        }
        Ok(done["result"]["value"].clone())
    }

    fn page(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.call(method, params, true)
    }

    /// Sends a command, of the browser or of its page, and waits for its answer; what else Edge
    /// tells meanwhile is let go.
    fn call(&mut self, method: &str, params: Value, of_page: bool) -> Result<Value, String> {
        self.next += 1;
        let mut command = json!({ "id": self.next, "method": method, "params": params });
        if of_page {
            command["sessionId"] = json!(self.session);
        }
        self.socket.send(&command.to_string())?;
        let asked = Instant::now();
        loop {
            let message: Value = serde_json::from_str(&self.socket.receive()?).map_err(|error| error.to_string())?;
            if message["id"].as_u64() == Some(self.next) {
                return match message.get("error") {
                    Some(error) => Err(format!("{method}: {}", error["message"])),
                    None => Ok(message["result"].clone()),
                };
            }
            if asked.elapsed() > ANSWER {
                return Err(format!("{method}: no answer"));
            }
        }
    }
}

impl Drop for Edge {
    fn drop(&mut self) {
        // Closing the job ends Edge and every process of it.
        let _ = unsafe { CloseHandle(self.job) };
        let _ = self.child.kill();
        let _ = self.child.wait();
        log::info!("Edge closed");
    }
}

/// A job that ends its processes when its handle closes, with Nemora at the latest, and the child,
/// started suspended, in it and running.
fn jailed(child: &Child) -> Result<HANDLE, String> {
    let fail = |error: windows::core::Error| format!("Edge's job: {error}");
    unsafe {
        let job = CreateJobObjectW(None, PCWSTR::null()).map_err(fail)?;
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = std::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        let set = SetInformationJobObject(job, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size);
        let assigned = set.and_then(|()| AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())));
        if let Err(error) = assigned.and_then(|()| resume(child.id())) {
            let _ = CloseHandle(job);
            return Err(fail(error));
        }
        Ok(job)
    }
}

/// Lets the threads of a process started suspended run: it has only its first.
unsafe fn resume(process: u32) -> windows::core::Result<()> {
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0)?;
        let mut entry = THREADENTRY32 { dwSize: std::mem::size_of::<THREADENTRY32>() as u32, ..Default::default() };
        let mut found = Thread32First(snapshot, &mut entry);
        while found.is_ok() {
            if entry.th32OwnerProcessID == process
                && let Ok(thread) = OpenThread(THREAD_SUSPEND_RESUME, false, entry.th32ThreadID)
            {
                ResumeThread(thread);
                let _ = CloseHandle(thread);
            }
            found = Thread32Next(snapshot, &mut entry);
        }
        CloseHandle(snapshot)
    }
}

/// A WebSocket to Edge's DevTools, as little of one as they need: text messages, unmasked from Edge
/// and masked to it, and pings answered.
struct Socket {
    reader: Option<BufReader<TcpStream>>,
    writer: Option<TcpStream>,
    masks: u64,
}

impl Socket {
    fn idle() -> Self {
        Self { reader: None, writer: None, masks: 0 }
    }

    fn open(port: u16, path: &str) -> Result<Self, String> {
        let fail = |error: std::io::Error| format!("Edge's DevTools: {error}");
        let stream = TcpStream::connect(("127.0.0.1", port)).map_err(fail)?;
        stream.set_read_timeout(Some(ANSWER)).map_err(fail)?;
        stream.set_nodelay(true).map_err(fail)?;
        let mut writer = stream.try_clone().map_err(fail)?;
        // The key is the example of RFC 6455: nothing between the two ends to be fooled by it.
        let greeting = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
             Sec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
        );
        writer.write_all(greeting.as_bytes()).map_err(fail)?;
        let mut reader = BufReader::new(stream);
        let mut status = String::new();
        reader.read_line(&mut status).map_err(fail)?;
        if !status.starts_with("HTTP/1.1 101") {
            return Err(format!("Edge's DevTools answered {}", status.trim()));
        }
        loop {
            let mut line = String::new();
            if reader.read_line(&mut line).map_err(fail)? == 0 || line == "\r\n" {
                break;
            }
        }
        Ok(Self { reader: Some(reader), writer: Some(writer), masks: 0 })
    }

    fn send(&mut self, text: &str) -> Result<(), String> {
        self.frame(0x1, text.as_bytes())
    }

    fn frame(&mut self, opcode: u8, payload: &[u8]) -> Result<(), String> {
        let mut frame = vec![0x80 | opcode];
        match payload.len() {
            length @ 0..126 => frame.push(0x80 | length as u8),
            length @ 126..=0xFFFF => {
                frame.push(0x80 | 126);
                frame.extend((length as u16).to_be_bytes());
            }
            length => {
                frame.push(0x80 | 127);
                frame.extend((length as u64).to_be_bytes());
            }
        }
        self.masks += 1;
        let mask = std::hash::BuildHasher::hash_one(&std::collections::hash_map::RandomState::new(), self.masks);
        let mask = (mask as u32).to_be_bytes();
        frame.extend(mask);
        frame.extend(payload.iter().enumerate().map(|(at, byte)| byte ^ mask[at % 4]));
        let writer = self.writer.as_mut().ok_or("Edge's DevTools are not open")?;
        writer.write_all(&frame).map_err(|error| format!("Edge's DevTools: {error}"))
    }

    /// The next text message.
    fn receive(&mut self) -> Result<String, String> {
        let fail = |error: std::io::Error| format!("Edge's DevTools: {error}");
        let mut message = Vec::new();
        loop {
            let reader = self.reader.as_mut().ok_or("Edge's DevTools are not open")?;
            let mut head = [0u8; 2];
            reader.read_exact(&mut head).map_err(fail)?;
            let (is_last, opcode) = (head[0] & 0x80 != 0, head[0] & 0x0F);
            let length = match head[1] & 0x7F {
                126 => {
                    let mut length = [0u8; 2];
                    reader.read_exact(&mut length).map_err(fail)?;
                    u64::from(u16::from_be_bytes(length))
                }
                127 => {
                    let mut length = [0u8; 8];
                    reader.read_exact(&mut length).map_err(fail)?;
                    u64::from_be_bytes(length)
                }
                length => u64::from(length),
            };
            if message.len() as u64 + length > LARGEST {
                return Err("Edge's DevTools sent too much".to_owned());
            }
            let mut mask = [0u8; 4];
            if head[1] & 0x80 != 0 {
                reader.read_exact(&mut mask).map_err(fail)?;
            }
            let mut payload = vec![0u8; length as usize];
            reader.read_exact(&mut payload).map_err(fail)?;
            payload.iter_mut().enumerate().for_each(|(at, byte)| *byte ^= mask[at % 4]);
            match opcode {
                0x8 => return Err("Edge closed its DevTools".to_owned()),
                0x9 => self.frame(0xA, &payload)?,
                0xA => {}
                _ => {
                    message.extend(payload);
                    if is_last {
                        return String::from_utf8(message).map_err(|error| error.to_string());
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use super::*;

    #[test]
    fn the_socket_reads_parts_and_pings_and_masks_what_it_sends() {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let devtools = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut asked = String::new();
            while !asked.ends_with("\r\n\r\n") {
                reader.read_line(&mut asked).unwrap();
            }
            assert!(asked.starts_with("GET /devtools/browser/ash HTTP/1.1\r\n"), "{asked}");
            stream.write_all(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n\r\n").unwrap();
            // A ping between the two halves of a message, then a long one.
            stream.write_all(&[0x01, 3, b'a', b'b', b'c', 0x89, 2, b'h', b'i', 0x80, 2, b'd', b'e']).unwrap();
            stream.write_all(&[0x81, 126, 1, 44]).unwrap();
            stream.write_all(&[b'x'; 300]).unwrap();
            let mut frame = |length: usize| {
                let mut head = vec![0u8; length];
                reader.read_exact(&mut head).unwrap();
                head
            };
            let unmasked = |mask: &[u8], payload: Vec<u8>| -> Vec<u8> {
                payload.iter().enumerate().map(|(at, byte)| byte ^ mask[at % 4]).collect()
            };
            let pong = frame(6);
            assert_eq!(pong[..2], [0x8A, 0x82]);
            assert_eq!(unmasked(&pong[2..], frame(2)), b"hi");
            let said = frame(8);
            assert_eq!(said[..4], [0x81, 0xFE, 0, 200]);
            assert_eq!(unmasked(&said[4..], frame(200)), [b'y'; 200]);
        });
        let mut socket = Socket::open(port, "/devtools/browser/ash").unwrap();
        assert_eq!(socket.receive().unwrap(), "abcde");
        assert_eq!(socket.receive().unwrap(), "x".repeat(300));
        socket.send(&"y".repeat(200)).unwrap();
        devtools.join().unwrap();
        assert!(socket.receive().is_err());
    }
}
