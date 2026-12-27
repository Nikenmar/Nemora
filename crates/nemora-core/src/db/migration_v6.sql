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
