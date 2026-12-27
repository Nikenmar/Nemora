# Database schema v6: migration 6

Status: **adopted** (2026-12-27). Rationale: the vault plan
`PROJECTS/nemora-reborn/PLAN/upgrading/01-sync.md`, chapter "Музыка" (the music of Nemora Cloud Sync).

## Rules

- **Additive only**: two tables. Every v1-v5 query keeps its meaning. `PRAGMA user_version` goes from
  5 to 6.
- **One way.** A build that knows only v5 refuses a v6 file (`SchemaTooNew`); before migrating a file
  on disk it is copied with `VACUUM INTO` to `<profile>/backups/nemora-v5-<YYYY-MM-DD>.db`.
- `sync_music` is filled by the `file` records of `spec/sync-v1.md` and by what this device sends. A
  song may be there without a file on this device: that is the music that can be fetched.
- An **outline** names a file by its size and everything in it but the sound. Two files of one song with
  the same outline are the same file; reading it takes a millisecond instead of the whole file.
- `agreed` is what tells who has changed the tags: the file that differs from it was changed here, the
  storage's outline that differs from it was changed elsewhere. Empty: the two were never the same.
- `sync_outlines` is a cache. A row holds while the file has that size and time.
- The Android app must ship the same migration before it opens a v6 profile.

## Tables

```sql
-- device -------------------------------------------------------------------------------------
-- The music of Nemora Cloud Sync. Like the other `sync_*` tables they describe the storage, and
-- emptying them means comparing everything again.
CREATE TABLE sync_music (                    -- a song's file as the storage has it
  song_id    TEXT PRIMARY KEY REFERENCES tracks(song_id),
  path       TEXT NOT NULL,                  -- inside the music folder it came from, with '/'
  recipe     TEXT NOT NULL,                  -- JSON: size, hash and the pieces it is put together of
  size       INTEGER NOT NULL,
  outline    TEXT NOT NULL,                  -- names everything in the file but its sound
  updated_at INTEGER NOT NULL,
  updated_by TEXT NOT NULL,
  agreed     TEXT                            -- the outline when this device's file was last the same
) STRICT;
CREATE TABLE sync_outlines (                 -- what this device's files were when they were last looked at
  uri     TEXT PRIMARY KEY,
  size    INTEGER NOT NULL,
  mtime   INTEGER NOT NULL,
  outline TEXT NOT NULL
) STRICT;
```
