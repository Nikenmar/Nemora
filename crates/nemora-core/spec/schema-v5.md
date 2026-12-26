# Database schema v5: migration 5

Status: **adopted** (2026-12-26). Rationale: the vault plan
`PROJECTS/nemora-reborn/PLAN/upgrading/01-sync.md` (Nemora Cloud Sync).

## Rules

- **Additive only**: three columns, one index, three tables. Every v1-v4 query keeps its meaning.
  `PRAGMA user_version` goes from 4 to 5.
- **One way.** A build that knows only v4 refuses a v5 file (`SchemaTooNew`); before migrating a file
  on disk it is copied with `VACUUM INTO` to `<profile>/backups/nemora-v4-<YYYY-MM-DD>.db`.
- **In one transaction**, after the backup.
- `song_versions.uid` names a version on every device; `version_id` stays what the rows of this
  device point at (`play_details.version_id`, `playlist_items.variant_hint`), and is translated when a
  fact or a playlist leaves the device or comes in. `pending_tracks.pending_id` needs no such column:
  `(source, old_song_id)` is a name everywhere.
- The `sync_*` tables describe the storage, not the library. A profile that never synced has them
  empty, and emptying them loses nothing: the next sync compares everything again.
- What was removed leaves no row behind: a version or lyrics that `sync_known` has (`gone = 0`) and the
  library has not were removed here.
- The Android app must ship the same migration before it opens a v5 profile.

## Tables

```sql
-- state --------------------------------------------------------------------------------------
-- A version's name between devices: `version_id` counts on each device by itself.
ALTER TABLE song_versions ADD COLUMN uid TEXT;
ALTER TABLE song_versions ADD COLUMN updated_at INTEGER NOT NULL DEFAULT 0;
ALTER TABLE song_versions ADD COLUMN updated_by TEXT NOT NULL DEFAULT '';
UPDATE song_versions SET uid = lower(hex(randomblob(16))), updated_at = created_at,
  updated_by = (SELECT value FROM meta WHERE key = 'device_id');
CREATE UNIQUE INDEX song_versions_uid ON song_versions(uid);
-- A removed version left its number in its plays, and the next version made got that number.
UPDATE play_details SET version_id = NULL WHERE version_id IS NOT NULL AND NOT EXISTS (
  SELECT 1 FROM song_versions v JOIN play_events e USING (song_id)
  WHERE v.version_id = play_details.version_id AND e.event_id = play_details.event_id);

-- device -------------------------------------------------------------------------------------
-- What the shared storage of Nemora Cloud Sync is known to hold. Whatever is here in the library
-- and not there is sent; emptying the three tables means starting with a storage anew.
CREATE TABLE sync_known (                    -- one fact, or the newest state of one thing
  kind TEXT NOT NULL,
  key  TEXT NOT NULL,
  at   INTEGER NOT NULL DEFAULT 0,           -- the stamp of the state: when, and by which device
  by   TEXT NOT NULL DEFAULT '',
  mark TEXT NOT NULL DEFAULT '',             -- what it was, for a state without a stamp of its own
  gone INTEGER NOT NULL DEFAULT 0,           -- the state is that it was removed
  PRIMARY KEY (kind, key)
) STRICT, WITHOUT ROWID;
CREATE TABLE sync_docs (                     -- documents as the storage has them: the base of a merge
  path TEXT PRIMARY KEY,
  body TEXT NOT NULL
) STRICT;
CREATE TABLE sync_files (                    -- the storage's files already merged, by their blob
  path TEXT PRIMARY KEY,
  blob TEXT NOT NULL
) STRICT;
```
