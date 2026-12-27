//! Git itself is the measure: a bare repository behind a small HTTP server that hands every request
//! to `git upload-pack` and `git receive-pack`, as GitHub's does.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

/// What goes wrong with the next request.
#[derive(Clone, Copy, PartialEq)]
pub enum Fault {
    /// Git does its work and the answer is lost.
    NoAnswer,
    Status(u16),
}

pub struct Server {
    pub url: String,
    pub folder: PathBuf,
    pub requests: Arc<AtomicU32>,
    pub faults: Arc<Mutex<Vec<Option<Fault>>>>,
}

impl Server {
    pub fn new() -> Self {
        let folder = std::env::temp_dir().join(format!("nemora-git-{}", crate::ids::random()));
        std::fs::create_dir_all(&folder).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = Self {
            url: format!("http://{}/listener/nemora-vault.git", listener.local_addr().unwrap()),
            folder: folder.clone(),
            requests: Arc::default(),
            faults: Arc::default(),
        };
        server.git(&["init", "--bare", "--initial-branch=main", "."]);
        server.git(&["config", "uploadpack.allowFilter", "true"]);
        server.git(&["config", "uploadpack.allowAnySHA1InWant", "true"]);
        let (requests, faults) = (Arc::clone(&server.requests), Arc::clone(&server.faults));
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                requests.fetch_add(1, Ordering::Relaxed);
                let fault = faults.lock().unwrap().pop().flatten();
                let folder = folder.clone();
                std::thread::spawn(move || answer(stream, &folder, fault));
            }
        });
        server
    }

    pub fn git(&self, args: &[&str]) -> String {
        let out = git(&self.folder).args(args).output().expect("git is needed for this test");
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
        String::from_utf8(out.stdout).unwrap().trim().to_owned()
    }

    pub fn open(&self) -> Git {
        Git::new(&self.url, "secret")
    }

    /// Requests since the last question.
    pub fn asked(&self) -> u32 {
        self.requests.swap(0, Ordering::Relaxed)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// The machine's own settings of git stay out of it.
fn git(folder: &Path) -> Command {
    let mut git = Command::new("git");
    git.current_dir(folder).env("GIT_CONFIG_GLOBAL", folder.join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
    for name in ["GIT_DIR", "GIT_INDEX_FILE", "GIT_WORK_TREE"] {
        git.env_remove(name);
    }
    git
}

fn answer(mut stream: TcpStream, folder: &Path, fault: Option<Fault>) -> std::io::Result<()> {
    let mut reader = BufReader::new(stream.try_clone()?);
    let (mut first, mut length, mut is_signed) = (String::new(), Some(0), false);
    reader.read_line(&mut first)?;
    loop {
        let mut header = String::new();
        reader.read_line(&mut header)?;
        let Some((name, value)) = header.trim_end().split_once(": ") else { break };
        match name.to_ascii_lowercase().as_str() {
            "content-length" => length = Some(value.parse().unwrap()),
            "transfer-encoding" => length = None,
            // x-access-token:secret
            "authorization" => is_signed = value == "Basic eC1hY2Nlc3MtdG9rZW46c2VjcmV0",
            _ => {}
        }
    }
    let mut body = vec![0; length.unwrap_or(0)];
    reader.read_exact(&mut body)?;
    while length.is_none() {
        let mut size = String::new();
        reader.read_line(&mut size)?;
        let Ok(size) = usize::from_str_radix(size.trim_end(), 16) else { return Ok(()) };
        let mut chunk = vec![0; size + 2];
        reader.read_exact(&mut chunk)?;
        if size == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..size]);
    }
    let mut status = if is_signed { 200 } else { 401 };
    if let Some(Fault::Status(other)) = fault {
        status = other;
    }
    let mut out = b"words of the server".to_vec();
    if status == 200 {
        let service = if first.contains("/git-receive-pack ") { "receive-pack" } else { "upload-pack" };
        let mut run = git(folder);
        run.args([service, "--stateless-rpc", "."]).env("GIT_PROTOCOL", "version=2");
        let mut child = run.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn()?;
        child.stdin.take().unwrap().write_all(&body)?;
        out = child.wait_with_output()?.stdout;
    }
    if fault == Some(Fault::NoAnswer) {
        return Ok(());
    }
    write!(stream, "HTTP/1.1 {status} Said\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len())?;
    stream.write_all(&out)
}

fn put(path: &str, text: &str) -> Change {
    Change { path: path.into(), content: Some(text.into()) }
}

fn is_done(pushed: Pushed) -> bool {
    matches!(pushed, Pushed::Done(_))
}

fn paths(at: &Snapshot) -> Vec<&str> {
    at.files.keys().map(String::as_str).collect()
}

#[test]
fn what_one_device_puts_another_reads_and_git_finds_it_sound() {
    let server = Server::new();
    let (mut pc, mut phone) = (server.open(), server.open());
    let empty = pc.snapshot().unwrap();
    assert_eq!(empty, Snapshot::default());

    let long = "a line that comes again and again\n".repeat(9_000);
    let first = [put("vault.json", "{}"), put("facts/a/2026-01/0001.jsonl", &long), put("docs/x.json", "{}")];
    assert!(is_done(pc.push(&empty, &first, "PC: 3 plays").unwrap()));
    // What the device now takes for the branch's state is what the server has.
    let mine = pc.snapshot().unwrap();
    let theirs = phone.snapshot().unwrap();
    assert_eq!(mine, theirs);
    assert_eq!(paths(&theirs), ["docs/x.json", "facts/a/2026-01/0001.jsonl", "vault.json"]);
    let asked: Vec<String> = ["facts/a/2026-01/0001.jsonl", "docs/x.json", "vault.json"].map(String::from).into();
    assert_eq!(phone.read(&theirs, &asked).unwrap(), [long.as_bytes(), b"{}", b"{}"]);

    // A change, a removal that empties a folder, and names that are not Latin.
    let second = [
        put("facts/a/2026-01/0002.jsonl", "дождь 雨\n"),
        Change { path: "docs/x.json".into(), content: None },
        put("docs/плейлист.json", "[1]"),
    ];
    assert!(is_done(phone.push(&theirs, &second, "Телефон: 1 plays").unwrap()));
    let after = pc.snapshot().unwrap();
    assert_eq!(after, phone.snapshot().unwrap());
    assert_eq!(pc.read(&after, &["facts/a/2026-01/0002.jsonl".into()]).unwrap(), ["дождь 雨\n".as_bytes()]);

    server.git(&["fsck", "--strict", "--full"]);
    assert_eq!(server.git(&["log", "--format=%an: %s", "main"]), "Nemora: Телефон: 1 plays\nNemora: PC: 3 plays");
    let listed = server.git(&["-c", "core.quotePath=false", "ls-tree", "-r", "--name-only", "main"]);
    assert_eq!(listed.lines().collect::<Vec<_>>(), paths(&after));
    assert_eq!(server.git(&["show", "main:docs/плейлист.json"]), "[1]");
}

#[test]
fn whoever_comes_second_is_told_so_and_the_first_stays() {
    let server = Server::new();
    let (mut pc, mut phone) = (server.open(), server.open());
    let (a, b) = (pc.snapshot().unwrap(), phone.snapshot().unwrap());
    // Both make the branch.
    assert!(is_done(pc.push(&a, &[put("one", "1")], "one").unwrap()));
    assert!(matches!(phone.push(&b, &[put("two", "2")], "two").unwrap(), Pushed::Moved));
    // Both add to it.
    let (a, b) = (pc.snapshot().unwrap(), phone.snapshot().unwrap());
    assert!(is_done(phone.push(&b, &[put("two", "2")], "two").unwrap()));
    assert!(matches!(pc.push(&a, &[put("three", "3")], "three").unwrap(), Pushed::Moved));
    let a = pc.snapshot().unwrap();
    assert!(is_done(pc.push(&a, &[put("three", "3")], "three").unwrap()));
    assert_eq!(paths(&phone.snapshot().unwrap()), ["one", "three", "two"]);
    assert_eq!(server.git(&["rev-list", "--count", "main"]), "3");
}

#[test]
fn asking_whether_there_is_anything_new_costs_one_request() {
    let server = Server::new();
    let mut pc = server.open();
    let at = pc.snapshot().unwrap();
    pc.push(&at, &[put("vault.json", "{}"), put("docs/a.json", "{}")], "one").unwrap();
    server.asked();
    for _ in 0..3 {
        let at = pc.snapshot().unwrap();
        pc.read(&at, &["vault.json".into()]).unwrap();
    }
    assert_eq!(server.asked(), 3);
    // After a start: the branch, its folders, the file.
    let mut again = server.open();
    let at = again.snapshot().unwrap();
    again.read(&at, &["vault.json".into()]).unwrap();
    assert_eq!(server.asked(), 3);
}

#[test]
fn what_the_user_keeps_there_stays_as_it_is() {
    let server = Server::new();
    let work = server.folder.join("work");
    server.git(&["clone", "-q", ".", "work"]);
    std::fs::write(work.join("LICENSE"), "MIT").unwrap();
    std::fs::write(work.join("run.sh"), "echo").unwrap();
    let run = |args: &[&str]| assert!(git(&work).args(args).output().unwrap().status.success(), "{args:?}");
    run(&["add", "."]);
    run(&["update-index", "--chmod=+x", "run.sh"]);
    run(&["-c", "user.name=I", "-c", "user.email=i@example.invalid", "commit", "-qm", "mine"]);
    run(&["push", "-q", "origin", "HEAD:main"]);
    let before = server.git(&["ls-tree", "main", "run.sh", "LICENSE"]);

    let mut pc = server.open();
    let at = pc.snapshot().unwrap();
    assert!(is_done(pc.push(&at, &[put("vault.json", "{}")], "one").unwrap()));
    assert_eq!(server.git(&["ls-tree", "main", "run.sh", "LICENSE"]), before);
    server.git(&["fsck", "--strict"]);
}

#[test]
fn files_that_are_alike_come_as_differences() {
    let server = Server::new();
    let mut pc = server.open();
    let at = pc.snapshot().unwrap();
    let text = |n: usize| {
        let lines =
            (0..400).map(|i| format!("{} line {i} of a long list\n", if i % 60 == n { n * 7919 } else { i * 31 }));
        lines.collect::<String>()
    };
    let changes: Vec<Change> = (0..40).map(|n| put(&format!("docs/{n:02}.json"), &text(n))).collect();
    assert!(is_done(pc.push(&at, &changes, "alike").unwrap()));
    server.git(&["repack", "-adfq", "--window=50"]);

    let mut phone = server.open();
    let at = phone.snapshot().unwrap();
    let all: Vec<String> = at.files.keys().cloned().collect();
    let got = phone.read(&at, &all).unwrap();
    for (n, bytes) in got.iter().enumerate() {
        assert!(*bytes == text(n).into_bytes(), "{n}");
    }

    // That there were differences: git's own pack of the same objects is a fraction of them whole.
    let mut child = git(&server.folder);
    child.args(["pack-objects", "-q", "--stdout"]).stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = child.spawn().unwrap();
    let ids: String = at.files.values().map(|id| format!("{id}\n")).collect();
    child.stdin.take().unwrap().write_all(ids.as_bytes()).unwrap();
    let pack = child.wait_with_output().unwrap().stdout;
    let objects = object::unpack(&pack, 1 << 30).unwrap();
    assert_eq!(objects.len(), 40);
    let whole = object::pack(&objects.values().collect::<Vec<_>>()).unwrap();
    assert!(pack.len() * 4 < whole.len(), "{} of {}", pack.len(), whole.len());
}

#[test]
fn work_on_another_branch_is_not_a_place_for_nemora() {
    let server = Server::new();
    let mut pc = server.open();
    let at = pc.snapshot().unwrap();
    pc.push(&at, &[put("a", "1")], "one").unwrap();
    server.git(&["branch", "-m", "main", "trunk"]);
    assert!(matches!(server.open().snapshot(), Err(SyncError::NotOurs)));
}

#[test]
fn a_refusal_says_whose_turn_it_is() {
    let server = Server::new();
    let trouble = |r: Result<Snapshot>| match r {
        Err(SyncError::Storage(t)) => t,
        other => panic!("{other:?}"),
    };
    assert_eq!(trouble(Git::new(&server.url, "wrong").snapshot()), Trouble::SignIn);
    for (status, is_expected) in [
        (404, (|t| matches!(t, Trouble::NoAccess(_))) as fn(&Trouble) -> bool),
        (403, |t| matches!(t, Trouble::NoAccess(_))),
        (429, |t| matches!(t, Trouble::Away(_))),
        (502, |t| matches!(t, Trouble::Away(_))),
        (302, |t| matches!(t, Trouble::Odd(_))),
    ] {
        server.faults.lock().unwrap().push(Some(Fault::Status(status)));
        let got = trouble(server.open().snapshot());
        assert!(is_expected(&got), "{status}: {got:?}");
    }
    assert!(matches!(trouble(Git::new("http://127.0.0.1:9/x.git", "secret").snapshot()), Trouble::Away(_)));

    // A branch the server keeps shut: not a race, or the sync would try for ever.
    server.git(&["config", "receive.maxInputSize", "10"]);
    let mut pc = server.open();
    let at = pc.snapshot().unwrap();
    let refused = pc.push(&at, &[put("a", "1")], "one");
    assert!(matches!(refused, Err(SyncError::Storage(Trouble::Refused(_)))));
}
