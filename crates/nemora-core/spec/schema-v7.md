# Database schema v7: migration 7

Status: **adopted** (2026-12-27). Rationale: the vault plan
`PROJECTS/nemora-reborn/PLAN/upgrading/01-sync.md`, chapter "Уборка" (the bin of Nemora Cloud Sync).

## Rules

- **Additive only**: one table and one column that may be empty, and one setting where the pins were synced. `PRAGMA user_version` goes from 6 to 7.
- **One way.** A build that knows only v6 refuses a v7 file; before migrating a file on disk it is copied
  to `<profile>/backups/nemora-v6-<YYYY-MM-DD>.db`.
- `sync_bin` is filled by `file` records without `is` (`spec/sync-v1.md`) and by the user's word here.
- `is_done = 0` only where the storage knew that this device has the song: a library that joins later
  loses no files to what was deleted before it came.
- A row stays after its thirty days: it says that the song was deleted, and what its pieces were.
- The Android app must ship the same migration before it opens a v7 profile.

## Tables

```sql
-- device -------------------------------------------------------------------------------------
-- The bin of Nemora Cloud Sync: songs that were deleted on every device. A song is in `sync_music`
-- or here, never in both.
ALTER TABLE sync_music ADD COLUMN back_at INTEGER; -- when it came back to a device that had lost it to the bin
CREATE TABLE sync_bin (
  song_id    TEXT PRIMARY KEY REFERENCES tracks(song_id),
  path       TEXT NOT NULL,
  recipe     TEXT,                           -- as in sync_music; NULL: whoever deleted it did not say
  size       INTEGER NOT NULL,
  is_over    INTEGER NOT NULL,               -- 1: the bin was emptied, it cannot come back
  updated_at INTEGER NOT NULL,
  updated_by TEXT NOT NULL,
  is_done    INTEGER NOT NULL,               -- 0: this device still has files to delete for it
  was_here   INTEGER NOT NULL                -- 1: this device had a file of it, and gets it back
) STRICT;
-- The playlists pinned to the desktop's sidebar were synced as the pinned playlists of all devices,
-- and are its own from here on: a library that synced them goes on with that list.
INSERT INTO settings_shared (key, value, updated_at, updated_by)
SELECT 'playlists.pinned', json_extract(p.value, '$.pinnedPlaylists'), p.updated_at, p.updated_by
FROM settings_shared p JOIN sync_docs d ON d.path = 'docs/settings/pinned-playlists.json'
WHERE p.key = 'preferences' AND json_type(p.value, '$.pinnedPlaylists') = 'array'
  AND (json_extract(p.value, '$.pinnedPlaylists') <> json_extract(d.body, '$.value')
       OR NOT EXISTS (SELECT 1 FROM settings_shared WHERE key = 'playlists.pinned'))
ON CONFLICT (key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at, updated_by = excluded.updated_by;
```
