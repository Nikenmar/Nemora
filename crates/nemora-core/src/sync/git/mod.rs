//! A git repository as the storage, GitHub's or any other that speaks protocol 2 over HTTPS. No git
//! is needed on the device and there is no clone: the state of the branch comes as folders without
//! the files, then the files that are new, and one request puts a commit on top.
//!
//! The server moves the branch from the commit the device has seen to the new one, or refuses; there
//! is no state in between, so neither a dropped connection nor a second device can leave half a sync.

mod music;
mod object;
#[cfg(test)]
pub(super) mod tests;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::Duration;

use ureq::config::ConfigBuilder;
use ureq::http::Response;
use ureq::typestate::AgentScope;
use ureq::{AsSendBody, Body};

pub use music::GitMusic;
use object::{Entry, FILE, FOLDER, Kind, Object};

use super::{Change, Pushed, Result, Snapshot, Storage, SyncError, Trouble};
use crate::db::now_ms;

const BRANCH: &str = "refs/heads/main";
const NOTHING: &str = "0000000000000000000000000000000000000000";
const AGENT: &str = concat!("Nemora ", env!("CARGO_PKG_VERSION"), " (https://github.com/Nikenmar/Nemora)");
/// The most a server may answer with: years of listening are a few megabytes.
const MAX_ANSWER: u64 = 512 << 20;
/// And the most that may come out of it.
const MAX_HELD: u64 = 1 << 30;
/// GitHub itself advises far less; folders that name each other would never end.
const MAX_FILES: usize = 2_000_000;
const DEEPEST: usize = 16;
/// Contents up to this size are kept until the branch moves, so that asking again whether there is
/// anything new costs one request.
const KEPT: usize = 16 << 10;

pub struct Git {
    agent: ureq::Agent,
    /// `https://github.com/<owner>/<repository>.git`.
    url: String,
    authorization: String,
    seen: Option<Seen>,
}

/// The branch as it was last seen.
struct Seen {
    at: Snapshot,
    files: BTreeMap<String, Entry>,
    folders: HashSet<String>,
    contents: HashMap<String, Vec<u8>>,
}

impl Seen {
    fn new(commit: &str, files: BTreeMap<String, Entry>, contents: HashMap<String, Vec<u8>>) -> Self {
        let folders = object::trees_of(&files).into_iter().map(|t| t.id).collect();
        let ids = files.iter().map(|(path, entry)| (path.clone(), entry.id.clone())).collect();
        Self { at: Snapshot { revision: commit.to_owned(), files: ids }, files, folders, contents }
    }
}

impl Git {
    /// `token` is GitHub's: of the app the user signed in with.
    pub fn new(url: &str, token: &str) -> Self {
        let config = Self::config().timeout_global(Some(Duration::from_secs(240)));
        let mut git =
            Self { agent: config.build().into(), url: url.to_owned(), authorization: String::new(), seen: None };
        git.set_token(token);
        git
    }

    fn config() -> ConfigBuilder<AgentScope> {
        ureq::Agent::config_builder()
            .http_status_as_error(false)
            .user_agent(AGENT)
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(60)))
    }

    /// The next question goes over a new connection.
    fn connect_anew(&mut self) {
        self.agent = self.agent.config().new_agent();
    }

    /// Tokens live for hours; the storage outlives them.
    pub fn set_token(&mut self, token: &str) {
        self.authorization = format!("Basic {}", base64(format!("x-access-token:{token}").as_bytes()));
    }

    fn post(&self, service: &str, body: &[u8]) -> Result<Vec<u8>> {
        read_whole(self.ask(service, body)?)
    }

    fn ask(&self, service: &str, body: impl AsSendBody) -> Result<Response<Body>> {
        let mut answer = self
            .agent
            .post(&format!("{}/{service}", self.url))
            .header("Authorization", &self.authorization)
            .header("Content-Type", &format!("application/x-{service}-request"))
            .header("Accept", &format!("application/x-{service}-result"))
            .header("Git-Protocol", "version=2")
            .send(body)
            .map_err(|e| SyncError::Storage(Trouble::Away(e.to_string())))?;
        let status = answer.status().as_u16();
        if status == 200 {
            return Ok(answer);
        }
        let bytes = answer.body_mut().with_config().limit(1 << 20).read_to_vec().unwrap_or_default();
        let text: String = String::from_utf8_lossy(&bytes).chars().filter(|c| !c.is_control()).take(200).collect();
        let says = format!("{status} {text}");
        Err(match status {
            401 => Trouble::SignIn,
            403 | 404 => Trouble::NoAccess(says),
            408 | 429 | 500.. => Trouble::Away(says),
            _ => Trouble::Odd(says),
        }
        .into())
    }

    /// The branches whose names begin so, each with the commit it is at.
    pub(super) fn refs(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let mut ask = line("command=ls-refs\n");
        ask.extend(b"0001");
        ask.extend(line(&format!("ref-prefix {prefix}\n")));
        ask.extend(b"0000");
        let answer = self.post("git-upload-pack", &ask)?;
        let mut refs = Vec::new();
        for line in lines(&answer)? {
            let text = String::from_utf8_lossy(line.unwrap_or_default());
            match text.trim_end().split_once(' ') {
                Some(("ERR", reason)) => return Err(Trouble::Odd(reason.to_owned()).into()),
                Some((id, name)) => refs.push((name.to_owned(), id.to_owned())),
                None => {}
            }
        }
        Ok(refs)
    }

    /// The commit the branch is at.
    fn head(&self) -> Result<Option<String>> {
        let refs = self.refs("refs/heads/")?;
        // Somebody's work on a branch of another name: this is not a place for Nemora.
        let is_others = refs.iter().any(|(name, _)| !name.starts_with(music::BRANCHES));
        match refs.into_iter().find(|(name, _)| name == BRANCH) {
            Some((_, id)) => Ok(Some(id)),
            None if is_others => Err(SyncError::NotOurs),
            None => Ok(None),
        }
    }

    /// Objects by their ids; for a commit also its folders, without the files in them.
    fn fetch(&self, ids: &[&str], args: &[&str]) -> Result<HashMap<String, Object>> {
        let mut ask = line("command=fetch");
        ask.extend(b"0001");
        ask.extend(line("no-progress"));
        for arg in args {
            ask.extend(line(arg));
        }
        for id in ids {
            ask.extend(line(&format!("want {id}\n")));
        }
        ask.extend(line("done\n"));
        ask.extend(b"0000");
        let answer = self.post("git-upload-pack", &ask)?;
        let odd = |reason: String| SyncError::Storage(Trouble::Odd(reason));
        let mut pack = Vec::new();
        let mut is_pack = false;
        for line in lines(&answer)?.into_iter().flatten() {
            match (is_pack, line) {
                (false, b"packfile\n") => is_pack = true,
                (false, [b'E', b'R', b'R', b' ', reason @ ..]) | (true, [3, reason @ ..]) => {
                    return Err(odd(String::from_utf8_lossy(reason).trim().to_owned()));
                }
                (true, [1, data @ ..]) => pack.extend_from_slice(data),
                _ => {}
            }
        }
        object::unpack(&pack, MAX_HELD).map_err(odd)
    }

    /// Every file of a commit, and when it was made.
    fn files_of(&self, commit: &str) -> Result<(BTreeMap<String, Entry>, i64)> {
        let odd = |reason: String| SyncError::Storage(Trouble::Odd(reason));
        let got = self.fetch(&[commit], &["deepen 1", "filter blob:none"])?;
        let lacks = |id: &str| odd(format!("{id} did not come"));
        let body = &got.get(commit).ok_or_else(|| lacks(commit))?.body;
        let root = object::tree_of(body).ok_or_else(|| lacks(commit))?;
        let mut files = BTreeMap::new();
        let mut folders = vec![(String::new(), root)];
        let mut count = 0;
        while let Some((path, id)) = folders.pop() {
            // The empty folder is never sent: everybody has it.
            let body = match got.get(&id) {
                Some(tree) => tree.body.as_slice(),
                None if id == Object::new(Kind::Tree, vec![]).id => &[],
                None => return Err(lacks(&id)),
            };
            for (name, entry) in object::read_tree(body).map_err(odd)? {
                count += 1;
                if count > MAX_FILES || path.matches('/').count() > DEEPEST {
                    return Err(odd("it has too many files".into()));
                }
                let inner = format!("{path}{name}");
                match entry.mode == FOLDER {
                    true => folders.push((format!("{inner}/"), entry.id)),
                    false => drop(files.insert(inner, entry)),
                }
            }
        }
        // Of an unknown time: as new as can be.
        Ok((files, object::time_of(body).unwrap_or(i64::MAX)))
    }

    fn seen(&mut self, at: &Snapshot) -> Result<&mut Seen> {
        let is_it = |s: &&mut Seen| s.at.revision == at.revision;
        self.seen.as_mut().filter(is_it).ok_or_else(|| Trouble::Odd("a state nobody has asked for".into()).into())
    }
}

impl Storage for Git {
    fn snapshot(&mut self) -> Result<Snapshot> {
        let Some(head) = self.head()? else {
            self.seen = Some(Seen::new("", BTreeMap::new(), HashMap::new()));
            return Ok(Snapshot::default());
        };
        if self.seen.as_ref().is_none_or(|s| s.at.revision != head) {
            self.seen = None;
            self.seen = Some(Seen::new(&head, self.files_of(&head)?.0, HashMap::new()));
        }
        Ok(self.seen.as_ref().map(|s| s.at.clone()).unwrap_or_default())
    }

    fn read(&mut self, at: &Snapshot, paths: &[String]) -> Result<Vec<Vec<u8>>> {
        let lacks = |path: &str| SyncError::Storage(Trouble::Odd(format!("{path} did not come")));
        let seen = self.seen(at)?;
        let mut ids = Vec::new();
        for path in paths {
            ids.push(seen.files.get(path).ok_or_else(|| lacks(path))?.id.clone());
        }
        let missing: HashSet<&str> =
            ids.iter().map(String::as_str).filter(|id| !seen.contents.contains_key(*id)).collect();
        let missing: Vec<&str> = missing.into_iter().collect();
        let got = if missing.is_empty() { HashMap::new() } else { self.fetch(&missing, &[])? };
        let seen = self.seen(at)?;
        for blob in got.values().filter(|o| o.body.len() <= KEPT) {
            seen.contents.insert(blob.id.clone(), blob.body.clone());
        }
        let content = |id: &String| seen.contents.get(id).or(got.get(id).map(|o| &o.body)).cloned();
        ids.iter().zip(paths).map(|(id, path)| content(id).ok_or_else(|| lacks(path))).collect()
    }

    fn push(&mut self, onto: &Snapshot, changes: &[Change], message: &str) -> Result<Pushed> {
        let seen = self.seen(onto)?;
        let mut files = seen.files.clone();
        let mut blobs = Vec::new();
        for change in changes {
            blobs.push(change.content.as_ref().map(|bytes| Object::new(Kind::Blob, bytes.clone())));
            match blobs.last().and_then(Option::as_ref) {
                Some(blob) => files.insert(change.path.clone(), Entry { mode: FILE.into(), id: blob.id.clone() }),
                None => files.remove(&change.path),
            };
        }
        let trees = object::trees_of(&files);
        let root = trees.last().map(|t| t.id.clone()).unwrap_or_default();
        let parent = Some(onto.revision.as_str()).filter(|r| !r.is_empty());
        let commit = object::commit(&root, parent, message, now_ms());

        let mut is_in = HashSet::new();
        let new = |o: &&Object| o.kind == Kind::Blob || !seen.folders.contains(&o.id);
        let all = std::iter::once(&commit).chain(trees.iter().filter(new)).chain(blobs.iter().flatten());
        let objects: Vec<&Object> = all.filter(|o| is_in.insert(o.id.clone())).collect();
        let pack = object::pack(&objects).map_err(|e| SyncError::Storage(Trouble::Odd(e.to_string())))?;
        let old = parent.unwrap_or(NOTHING).to_owned();
        let mut ask = line(&format!("{old} {} {BRANCH}\0report-status agent=nemora", commit.id));
        ask.extend(b"0000");
        ask.extend(pack);

        let answer = self.post("git-receive-pack", &ask)?;
        let report: Vec<String> =
            lines(&answer)?.into_iter().flatten().map(|l| String::from_utf8_lossy(l).trim_end().to_owned()).collect();
        if !report.contains(&format!("ok {BRANCH}")) {
            // The words differ from server to server; what counts is whether the branch has moved.
            if self.head()?.unwrap_or(NOTHING.into()) != old {
                return Ok(Pushed::Moved);
            }
            return Err(Trouble::Refused(report.join("; ")).into());
        }
        let ids = blobs.iter().map(|b| b.as_ref().map(|b| b.id.clone())).collect();
        let contents = blobs.into_iter().flatten().filter(|b| b.body.len() <= KEPT).map(|b| (b.id, b.body)).collect();
        self.seen = Some(Seen::new(&commit.id, files, contents));
        Ok(Pushed::Done(ids))
    }

    fn seen_at(&self) -> Option<&str> {
        self.seen.as_ref().map(|s| s.at.revision.as_str())
    }
}

/// The id git gives a file of this content.
#[cfg(test)]
pub(super) fn blob_id(bytes: &[u8]) -> String {
    Object::new(Kind::Blob, bytes.to_vec()).id
}

fn read_whole(mut answer: Response<Body>) -> Result<Vec<u8>> {
    let bytes = answer.body_mut().with_config().limit(MAX_ANSWER).read_to_vec();
    bytes.map_err(|e| Trouble::Away(e.to_string()).into())
}

/// A line of git's protocol: its length in four hexadecimal digits, then itself.
fn line(text: &str) -> Vec<u8> {
    format!("{:04x}{text}", text.len() + 4).into_bytes()
}

/// The lines of an answer; `None` for the marks between its sections.
fn lines(answer: &[u8]) -> Result<Vec<Option<&[u8]>>> {
    let mut lines = Vec::new();
    let mut rest = answer;
    while !rest.is_empty() {
        let length =
            rest.get(..4).and_then(|n| std::str::from_utf8(n).ok()).and_then(|n| usize::from_str_radix(n, 16).ok());
        let line = match length {
            Some(0..=3) => {
                rest = &rest[4..];
                None
            }
            Some(n) if n <= rest.len() => {
                let line = &rest[4..n];
                rest = &rest[n..];
                Some(line)
            }
            _ => return Err(Trouble::Odd("the answer is not git's".into()).into()),
        };
        lines.push(line);
    }
    Ok(lines)
}

fn base64(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().fold(0u32, |n, b| (n << 8) | u32::from(*b)) << (8 * (3 - chunk.len()));
        for i in 0..4 {
            out.push(if i <= chunk.len() { DIGITS[(n >> (18 - 6 * i)) as usize & 63] as char } else { '=' });
        }
    }
    out
}
