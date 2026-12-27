# Nemora Cloud Sync: the storage, format 1

What the devices of one library put into their shared storage. The code is `src/sync/`; how the files
get there (git) is not its concern. Everything is UTF-8 text, so a person can read the storage and
its history.

## Rules

- The storage only keeps files. Every decision is made on a device, and all of them decide alike.
- A device takes in what is new, then puts one set of changes on top of what it has just seen. If the
  storage moved on meanwhile, nothing is written and the device starts again. History is one line.
- Names hold on every device: a song by its audio (`identity-v1.md`), a version by `uid`, a song not
  found yet by `<source>:<the id it had there>`. Row numbers and file paths never leave a device.
- What can be computed is not sent: roll-ups, ratings, Smart Shuffle's signals.
- A library that never synced, or whose `sync_*` tables were emptied, compares everything again and
  loses nothing.

## Files

| Path | What |
|---|---|
| `vault.json` | `nemora: "vault"`, the storage's `id`, `format`, `needs` (the oldest format a reader must know), `changes` (how many syncs have written) |
| `devices/<device>.json` | `name`, `kind`, `nemora` (its version), `last` (when it last wrote), `token` |
| `facts/<device>/<YYYY-MM>/<n>.jsonl` | What this device adds, a JSON record to a line. The first line is `{"nemora":"facts","format":1,"device":…}` |
| `facts/<device>/<YYYY-MM>.jsonl` | The same, once the month is over: its owner puts the files of that month into one |
| `docs/playlists/<id>.json`, `docs/tierlists/<id>.json` | One list each |
| `docs/settings/<name>.json` | `liked-artists`, `tournament`, `dismissed-suggestions`, `pinned-playlists` |
| `docs/ratings.json` | Ratings brought from 1.x, with the installs they came from |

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

- Lyrics the user wrote are not replaced by lyrics that were found, whichever is later.
- A removed version stays removed. Removed lyrics may be written again.
- A stamp never goes back: a change made after another gets a later `at` even if the clock is behind.
- Days counted by a device that syncs itself are dropped: its plays are in the storage.
- A file that speaks of a song nobody has described waits until somebody does.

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
