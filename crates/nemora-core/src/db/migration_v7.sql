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
