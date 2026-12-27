# Nemora Cloud Sync: the storage, format 2

What the devices of one library put into their shared storage. The code is `src/sync/`; how the files
get there (git) is not its concern. Everything is UTF-8 text, so a person can read the storage and
its history. Format 2 added the music: the `file` and `have` facts and the pieces they speak of. A
build that knows only format 1 leaves the storage alone and asks to be updated.

## Rules

- The storage only keeps files. Every decision is made on a device, and all of them decide alike.
- A device takes in what is new, then puts one set of changes on top of what it has just seen. If the
  storage moved on meanwhile, nothing is written and the device starts again. History is one line.
- Names hold on every device: a song by its audio (`identity-v1.md`), a version by `uid`, a song not
  found yet by `<source>:<the id it had there>`. Row numbers and file paths never leave a device.
- What is read is not trusted: a line whose id, time, number or path no device would write is left out
  alone, and the rest of its file is taken (`Record::is_sane` in `sync/record.rs`).
- What can be computed is not sent: roll-ups, ratings, Smart Shuffle's signals.
- A library that never synced, or whose `sync_*` tables were emptied, compares everything again and
  loses nothing.

## Files

| Path | What |
|---|---|
| `vault.json` | `nemora: "vault"`, the storage's `id`, `format`, `needs` (the oldest format a reader must know), `changes` (how many syncs have written) |
| `devices/<device>.json` | `name`, `kind`, `nemora` (its version), `last` (when it last wrote), `token` |
| `facts/<device>/<YYYY-MM>/<n>.jsonl` | What this device adds, a JSON record to a line. The first line is `{"nemora":"facts","format":2,"device":…}` |
| `facts/<device>/<YYYY-MM>.jsonl` | The same, once the month is over: its owner puts the files of that month into one |
| `docs/playlists/<id>.json`, `docs/tierlists/<id>.json` | One list each |
| `docs/settings/<name>.json` | `liked-artists`, `tournament`, `dismissed-suggestions`, `pinned-playlists` (the ids in the user's order; what a desktop has in its sidebar is its own) |
| `docs/ratings.json` | Ratings brought from 1.x, with the installs they came from |
| `pictures/<hash>.webp` | A picture the user gave a playlist, fitted into 512 × 512. `<hash>` is the BLAKE3 of the picture as it was chosen, and the playlist's `cover` |

Nemora writes to a storage that is empty or holds only a README, a licence and `.git*` files. One with
`needs` above what the build knows is left alone until Nemora is updated.

## Facts

A device writes only into its own folder. `t` tells the kind:

| `t` | Named by | When two devices differ |
|---|---|---|
| `song` | song and tag signature | Both stay |
| `lost`, `found` | source and old id | The first song found |
| `play`, `duel`, `guess` | their id | Never: each happened once |
| `day` (1.x's counters) | install and day | The fuller day, never the sum |
| `heart`, `hidden`, `lyrics`, `version` | song, or `uid` | The later `at`; of two alike the greater `by` |
| `sound` | song | The newer analysis |
| `file` | song | The later `at` |
| `have` | song and device | Each device tells of itself only |

- Lyrics the user wrote are not replaced by lyrics that were found, whichever is later.
- A removed version stays removed. Removed lyrics may be written again.
- A stamp never goes back: a change made after another gets a later `at` even if the clock is behind.
- Days counted by a device that syncs itself are dropped: its plays are in the storage.
- A file that speaks of a song nobody has described waits until somebody does.
- `have` tells whether a device has a file of the song (`by`: the device, `on`). A song nobody has is
  one that was deleted: it is not counted as missing.

## Music

The pieces are not beside the facts. Each device puts its own into a branch `music/<device>`, so that
nobody waits for anybody; what the storage has is all the branches together. A device that sends over
several connections at once has a branch for each: `music/<device>-2`, `music/<device>-3` and so on.

| Path | What |
|---|---|
| `audio/<2>/<name>.nmc` | The sound of a file, or 95 MiB of it |
| `cover/<2>/<name>.nmc` | A picture of 16 KiB or more |
| `tags/<2>/<name>.nmc` | Everything else in a file, as one piece |

`<name>` is the first 128 bits of BLAKE3 over the content, written as a song id; `<2>` its first two
characters. A piece begins with 16 bytes, `NMC`, the version 1, the kind (1 audio, 2 cover, 3 tags),
three zeros and the length of the content in eight bytes, little-endian. It never changes.

A `file` fact is written after its pieces are there:

```json
{"t":"file","song":"…","at":1798380300000,"by":"…","path":"Artist/Song.flac","size":31573291,"hash":"…",
 "parts":[["tags/…",0,8412],["cover/…",0,170233],["tags/…",8412,4096],["audio/…",0,31390550]]}
```

- `parts` are stretches of pieces: the piece, from which byte, how many. One after another they are the
  file, to the byte; `hash` is over all of it, made as the name of a piece.
- `path` is inside a music folder, with `/`. The device that takes it changes what its system does not
  allow and never leaves its folder.
- Deleted on every device, a song has a fact without all of these, with `"bin":{"path":…,"size":…,…}` in
  their place: it can come back for 30 days. `"over":true`: the user did not want to wait. Only a device
  that is known to have the song deletes its file for this; one that has changed it since, or joins later
  with a file of its own, sends it again.
- Where the sound is in a file is a guess that need not be right: a wrong one only means that more is
  sent after the tags were edited. The song id says what the sound is.
- A file that came is put together aside, compared with `hash` and with the song id, and only then gets
  its name.

Pieces are taken away by any device that has read all facts a moment before: at once those only songs
use that are gone for good; those no song speaks of a week after anything was last put into their branch,
for its device may not have told of them yet, and only while they are less than a fifth of all. A branch
something goes from begins anew with one commit without a parent, by compare-and-swap; one with nothing
left is deleted. A device that finds a piece of a `file` fact missing and has the song sends it again.

A file gets its name on a device only when it is music: the ending and the first bytes of a known format,
sound that is read to the end, little else inside, and the song it was told to be. The same is checked
before it is sent. A `file` fact with other sound than the song here never changes the file here.

A picture in `pictures/` no playlist names goes along with another push.

## Documents

A document changed on one side is taken; changed on both, it is merged with the state both had
(`sync_docs`): fields one by one, lists by what each side added and removed, tierlists song by song.
Removed here and changed there, it stays. Playlists made on two devices before they met are one if they
have one name; tierlists, if half of their songs are the same as well. A song of a playlist is the same
entry whatever `tags` stand with it; another `version` is another entry.

## A library that came back, or was copied

`token` changes with every write of a device. A device that finds a token it did not write goes on
under a new name: what it has and the storage has not is numbered anew, and a play already told under
another name is told once. The same happens when an event of the storage has another name here.

A storage that answers with fewer `changes` than it had is not believed for an hour (`Behind`); after
that it was put back on purpose, and everything is compared again.
