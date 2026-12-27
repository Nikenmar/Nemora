//! The library database: one SQLite file per device. Schema contract: `spec/schema-v1.md`, then
//! each numbered migration (`spec/schema-v2.md`, ...).

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params};

use crate::error::{Error, Result};
use crate::ids;

/// The schema this build creates and understands.
pub const SCHEMA_VERSION: i64 = 7;

const SCHEMA_V1: &str = include_str!("db/schema_v1.sql");
/// Forward migrations: the one at index `i` takes a file from version `i + 1` to `i + 2`.
const MIGRATIONS: &[&str] = &[
    include_str!("db/migration_v2.sql"),
    include_str!("db/migration_v3.sql"),
    include_str!("db/migration_v4.sql"),
    include_str!("db/migration_v5.sql"),
    include_str!("db/migration_v6.sql"),
    include_str!("db/migration_v7.sql"),
];

pub struct Db {
    conn: Connection,
    /// Bumped by every write that can change what a list shows; cached orders older than it are
    /// recomputed.
    generation: AtomicU64,
    /// Ordered variant ids per list (scope + sort), computed once per generation.
    orders: Mutex<HashMap<String, (u64, Arc<Vec<i64>>)>>,
}

impl Db {
    /// Opens or creates the database at `path`, migrating it to [`SCHEMA_VERSION`]. An existing file
    /// at an older version is first copied to `<its folder>/backups/` (`spec/schema-v2.md`).
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Self::init(conn, path.parent())
    }

    /// Opens an existing database for reading only, as a second process beside the running app
    /// does (`nemora-mcp`, PLAN/22): no migration, no write; a file at another schema version is
    /// refused rather than read wrong.
    pub fn open_read_only(path: &Path) -> Result<Self> {
        let conn = Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.busy_timeout(std::time::Duration::from_secs(2))?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        let (found, supported) = (version, SCHEMA_VERSION);
        if found < supported {
            return Err(Error::SchemaTooOld { found, supported });
        }
        if found > supported {
            return Err(Error::SchemaTooNew { found, supported });
        }
        Ok(Self { conn, generation: AtomicU64::new(0), orders: Mutex::new(HashMap::new()) })
    }

    /// A private database in memory, for tests and dry runs.
    pub fn open_in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?, None)
    }

    fn init(conn: Connection, folder: Option<&Path>) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        let mut db = Self { conn, generation: AtomicU64::new(0), orders: Mutex::new(HashMap::new()) };
        db.migrate(folder)?;
        Ok(db)
    }

    fn migrate(&mut self, folder: Option<&Path>) -> Result<()> {
        let version: i64 = self.conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(Error::SchemaTooNew { found: version, supported: SCHEMA_VERSION });
        }
        if version == SCHEMA_VERSION {
            return Ok(());
        }
        // A file that holds data is copied before it changes: the copy is the way back to an older
        // Nemora, which refuses the newer schema.
        if version > 0
            && let Some(folder) = folder
        {
            self.back_up_before_migrating(folder, version)?;
        }
        let tx = self.conn.transaction()?;
        if version == 0 {
            tx.execute_batch(SCHEMA_V1)?;
            tx.execute("INSERT INTO meta (key, value) VALUES ('device_id', ?1)", params![ids::random()])?;
            tx.execute("INSERT INTO meta (key, value) VALUES ('created_at', ?1)", params![now_ms().to_string()])?;
        }
        // A new file walks the same path as an old one: v1, then every migration.
        for (index, migration) in MIGRATIONS.iter().enumerate() {
            let target = index as i64 + 2;
            if version.max(1) < target {
                tx.execute_batch(migration)?;
                if version > 0 {
                    tx.execute(
                        "INSERT INTO meta (key, value) VALUES (?1, ?2)
                         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                        params![format!("migrated_v{target}_at"), now_ms().to_string()],
                    )?;
                }
            }
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(())
    }

    /// `VACUUM INTO <folder>/backups/nemora-v<version>-<date>.db`, never over an existing copy.
    fn back_up_before_migrating(&self, folder: &Path, version: i64) -> Result<()> {
        let backups = folder.join("backups");
        std::fs::create_dir_all(&backups)?;
        let day = crate::time::local_day(now_ms(), 0);
        let mut target = backups.join(format!("nemora-v{version}-{day}.db"));
        let mut n = 2;
        while target.exists() {
            target = backups.join(format!("nemora-v{version}-{day}-{n}.db"));
            n += 1;
        }
        self.backup_to(&target)
    }

    pub fn device_id(&self) -> Result<String> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = 'device_id'", [], |row| row.get(0))?)
    }

    pub fn meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self.conn.query_row("SELECT value FROM meta WHERE key = ?1", [key], |row| row.get(0)).optional()?)
    }

    /// A consistent copy of the database at `path` (which must not exist), taken while it is in use.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.conn.execute("VACUUM INTO ?1", [path.to_string_lossy().as_ref()])?;
        Ok(())
    }

    /// Everything committed so far survives a power cut. With WAL and `synchronous=NORMAL` the last
    /// commits otherwise may not, though the file stays whole.
    pub fn make_durable(&self) -> Result<()> {
        self.conn.query_row("PRAGMA wal_checkpoint(FULL)", [], |_| Ok(()))?;
        Ok(())
    }

    pub fn set_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    /// Current monotonic cache generation for this handle.
    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    /// Marks cached list orders stale. Called by every write that changes the library or plays.
    pub fn touch(&self) {
        self.generation.fetch_add(1, Ordering::AcqRel);
        self.orders.lock().unwrap_or_else(|e| e.into_inner()).clear();
    }

    /// Advances this handle's generation to at least `target`, dropping cached orders if it moved.
    pub fn sync_generation(&self, target: u64) {
        let prev = self.generation.fetch_max(target, Ordering::AcqRel);
        if target > prev {
            self.orders.lock().unwrap_or_else(|e| e.into_inner()).clear();
        }
    }

    /// SQLite's `PRAGMA data_version`, which increments whenever another connection commits.
    pub fn data_version(&self) -> Result<i64> {
        Ok(self.conn.pragma_query_value(None, "data_version", |row| row.get(0))?)
    }

    /// Runs `f` inside a read-only SQLite deferred transaction so multiple SELECTs observe one
    /// consistent WAL snapshot without blocking writers.
    pub fn with_read_snapshot<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        if !self.conn.is_autocommit() {
            return f();
        }
        self.conn.execute_batch("BEGIN DEFERRED")?;
        struct RollbackGuard<'a>(&'a Connection);
        impl Drop for RollbackGuard<'_> {
            fn drop(&mut self) {
                let _ = self.0.execute_batch("ROLLBACK");
            }
        }
        let _guard = RollbackGuard(&self.conn);
        f()
    }

    /// Runs `f` atomically inside a SQLite write transaction (`BEGIN IMMEDIATE` at the top level,
    /// or a nested `SAVEPOINT` when already inside a transaction). Rolls back cleanly on error or panic.
    pub fn with_write_tx<T>(&mut self, f: impl FnOnce(&mut Db) -> Result<T>) -> Result<T> {
        self.with_write_tx_in(f)
    }

    /// [`with_write_tx`](Self::with_write_tx) for work that fails in more ways than the library does.
    pub(crate) fn with_write_tx_in<T, E: From<Error>>(
        &mut self,
        f: impl FnOnce(&mut Db) -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        let run = |conn: &Connection, sql: &str| conn.execute_batch(sql).map_err(Error::from);
        let nested = !self.conn.is_autocommit();
        if nested {
            run(&self.conn, "SAVEPOINT nemora_write_tx")?;
        } else {
            run(&self.conn, "BEGIN IMMEDIATE")?;
        }
        let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        match outcome {
            Ok(Ok(value)) => {
                if nested {
                    run(&self.conn, "RELEASE SAVEPOINT nemora_write_tx")?;
                } else {
                    run(&self.conn, "COMMIT")?;
                }
                Ok(value)
            }
            Ok(Err(err)) => {
                if nested {
                    let _ = self
                        .conn
                        .execute_batch("ROLLBACK TO SAVEPOINT nemora_write_tx; RELEASE SAVEPOINT nemora_write_tx");
                } else {
                    let _ = self.conn.execute_batch("ROLLBACK");
                }
                Err(err)
            }
            Err(payload) => {
                if nested {
                    let _ = self
                        .conn
                        .execute_batch("ROLLBACK TO SAVEPOINT nemora_write_tx; RELEASE SAVEPOINT nemora_write_tx");
                } else {
                    let _ = self.conn.execute_batch("ROLLBACK");
                }
                std::panic::resume_unwind(payload);
            }
        }
    }

    /// The cached order for `key`, or `compute`'s result, cached for the current generation.
    pub(crate) fn cached_order(
        &self,
        key: &str,
        compute: impl FnOnce(&Connection) -> Result<Vec<i64>>,
    ) -> Result<Arc<Vec<i64>>> {
        let generation = self.generation.load(Ordering::Acquire);
        if let Some((g, ids)) = self.orders.lock().unwrap_or_else(|e| e.into_inner()).get(key)
            && *g == generation
        {
            return Ok(Arc::clone(ids));
        }
        let ids = Arc::new(compute(&self.conn)?);
        if self.generation.load(Ordering::Acquire) == generation {
            self.orders
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(key.to_owned(), (generation, Arc::clone(&ids)));
        }
        Ok(ids)
    }

    pub(crate) fn conn(&self) -> &Connection {
        &self.conn
    }

    pub(crate) fn conn_mut(&mut self) -> &mut Connection {
        &mut self.conn
    }
}

pub(crate) fn now_ms() -> i64 {
    crate::time::now_ms()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_file_matches_the_spec() {
        let spec = include_str!("../spec/schema-v1.md");
        let start = spec.find("```sql\n").expect("the spec has an SQL block") + "```sql\n".len();
        let end = start + spec[start..].find("```").expect("the SQL block ends");
        assert_eq!(&spec[start..end], SCHEMA_V1, "src/db/schema_v1.sql drifted from spec/schema-v1.md");
    }

    #[test]
    fn a_new_database_gets_the_schema_and_a_device_id() {
        let db = Db::open_in_memory().unwrap();
        let version: i64 = db.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert!(ids::decode(&db.device_id().unwrap()).is_some());
    }

    #[test]
    fn reopening_keeps_the_device_id() {
        let dir = std::env::temp_dir().join(format!("nemora-db-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nemora.db");
        let first = Db::open(&path).unwrap().device_id().unwrap();
        let second = Db::open(&path).unwrap().device_id().unwrap();
        assert_eq!(first, second);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_read_only_open_reads_and_never_writes() {
        let dir = std::env::temp_dir().join(format!("nemora-db-ro-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nemora.db");
        let id = Db::open(&path).unwrap().device_id().unwrap();
        let ro = Db::open_read_only(&path).unwrap();
        assert_eq!(ro.device_id().unwrap(), id);
        assert!(ro.conn().execute("INSERT INTO meta (key, value) VALUES ('x', 'y')", []).is_err(), "read only");
        drop(ro);
        assert!(Db::open_read_only(&dir.join("missing.db")).is_err(), "never created");
        assert!(!dir.join("missing.db").exists());
        for other in [SCHEMA_VERSION - 1, SCHEMA_VERSION + 1] {
            Connection::open(&path).unwrap().pragma_update(None, "user_version", other).unwrap();
            let refused = Db::open_read_only(&path).err().unwrap();
            assert_eq!(matches!(refused, Error::SchemaTooOld { .. }), other < SCHEMA_VERSION, "{refused}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_newer_schema_is_refused() {
        let conn = Connection::open_in_memory().unwrap();
        conn.pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        assert!(matches!(Db::init(conn, None), Err(Error::SchemaTooNew { .. })));
    }

    #[test]
    fn migration_v2_matches_its_spec() {
        let spec = include_str!("../spec/schema-v2.md");
        let start = spec.find("```sql\n").expect("the spec has an SQL block") + "```sql\n".len();
        let end = start + spec[start..].find("```").expect("the SQL block ends");
        assert_eq!(&spec[start..end], MIGRATIONS[0], "src/db/migration_v2.sql drifted from spec/schema-v2.md");
    }

    #[test]
    fn migration_v3_matches_its_spec() {
        let spec = include_str!("../spec/schema-v3.md");
        let start = spec.find("```sql\n").expect("the spec has an SQL block") + "```sql\n".len();
        let end = start + spec[start..].find("```").expect("the SQL block ends");
        assert_eq!(&spec[start..end], MIGRATIONS[1], "src/db/migration_v3.sql drifted from spec/schema-v3.md");
    }

    #[test]
    fn migration_v4_matches_its_spec() {
        let spec = include_str!("../spec/schema-v4.md");
        let start = spec
            .find(
                "```sql
",
            )
            .expect("the spec has an SQL block")
            + "```sql
"
            .len();
        let end = start + spec[start..].find("```").expect("the SQL block ends");
        assert_eq!(&spec[start..end], MIGRATIONS[2], "src/db/migration_v4.sql drifted from spec/schema-v4.md");
    }

    #[test]
    fn migration_v5_matches_its_spec() {
        let spec = include_str!("../spec/schema-v5.md").replace("\r\n", "\n");
        let start = spec.find("```sql\n").expect("the spec has an SQL block") + "```sql\n".len();
        let end = start + spec[start..].find("```").expect("the SQL block ends");
        let sql = MIGRATIONS[3].replace("\r\n", "\n");
        assert_eq!(spec[start..end], sql, "src/db/migration_v5.sql drifted from spec/schema-v5.md");
    }

    /// A copy of a real profile (`NEMORA_REAL_DB`, migrated in place: never the profile itself)
    /// reaches this schema with every row of every table it had.
    #[test]
    #[ignore]
    fn real_profile_migrates_keeping_every_row() {
        let Ok(path) = std::env::var("NEMORA_REAL_DB") else { return };
        let count = |conn: &Connection| -> Vec<(String, i64)> {
            let names: Vec<String> = conn
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND sql NOT LIKE 'CREATE VIRTUAL%' AND name NOT LIKE '%fts%' ORDER BY name")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap();
            names
                .into_iter()
                .map(|n| {
                    let c = conn.query_row(&format!("SELECT count(*) FROM \"{n}\""), [], |r| r.get(0)).unwrap();
                    (n, c)
                })
                .collect()
        };
        let before = {
            let conn = Connection::open(&path).unwrap();
            let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
            println!("from v{version}");
            count(&conn)
        };
        let db = Db::open(Path::new(&path)).unwrap();
        let after: HashMap<String, i64> = count(db.conn()).into_iter().collect();
        for (table, rows) in &before {
            // `meta` gains a `migrated_v<N>_at` row per migration.
            if table == "meta" {
                assert!(after[table] >= *rows);
            } else {
                assert_eq!(after.get(table), Some(rows), "{table}");
            }
        }
        println!("REAL migration: {} tables kept, rows {}", before.len(), before.iter().map(|t| t.1).sum::<i64>());
    }

    fn tables(db: &Db) -> Vec<String> {
        let mut stmt = db.conn().prepare("SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name").unwrap();
        stmt.query_map([], |r| r.get(0)).unwrap().collect::<rusqlite::Result<_>>().unwrap()
    }

    fn v1_file(conn: &Connection) {
        conn.execute_batch(SCHEMA_V1).unwrap();
        conn.execute("INSERT INTO meta (key, value) VALUES ('device_id', 'DEV')", []).unwrap();
        conn.pragma_update(None, "user_version", 1).unwrap();
    }

    #[test]
    fn a_v1_file_is_backed_up_then_migrated_with_its_rows() {
        let dir = std::env::temp_dir().join(format!("nemora-migrate-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("nemora.db");
        // A v1 file with a row, as 2.x and 3.0 leave it.
        {
            let conn = Connection::open(&path).unwrap();
            v1_file(&conn);
            conn.execute("INSERT INTO tracks VALUES ('s', 'flac', 44100, 16, 2, 1000, NULL, 0, 0)", []).unwrap();
        }
        let db = Db::open(&path).unwrap();
        let version: i64 = db.conn().pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(db.device_id().unwrap(), "DEV");
        let tracks: i64 = db.conn().query_row("SELECT count(*) FROM tracks", [], |r| r.get(0)).unwrap();
        assert_eq!(tracks, 1);
        assert!(db.meta("migrated_v2_at").unwrap().is_some());
        assert!(db.meta("migrated_v3_at").unwrap().is_some());
        for table in ["play_details", "guessr_rounds", "song_signals", "track_features"] {
            assert!(tables(&db).iter().any(|t| t == table), "{table}");
        }
        drop(db);
        // The copy is the v1 file as it was.
        let backups: Vec<_> = std::fs::read_dir(dir.join("backups")).unwrap().flatten().collect();
        assert_eq!(backups.len(), 1);
        let copy = Connection::open(backups[0].path()).unwrap();
        let copy_version: i64 = copy.pragma_query_value(None, "user_version", |r| r.get(0)).unwrap();
        assert_eq!(copy_version, 1);
        drop(copy);
        // Opening again changes nothing and copies nothing.
        Db::open(&path).unwrap();
        assert_eq!(std::fs::read_dir(dir.join("backups")).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn versions_of_a_v4_file_get_names_and_plays_forget_the_removed_ones() {
        let conn = Connection::open_in_memory().unwrap();
        v1_file(&conn);
        for migration in &MIGRATIONS[..3] {
            conn.execute_batch(migration).unwrap();
        }
        conn.pragma_update(None, "user_version", 4).unwrap();
        // Version 1 of song `s` was removed and its number went to one of `t`; version 2 is as made.
        conn.execute_batch(
            "INSERT INTO tracks VALUES ('s', 'flac', 1, 16, 2, 1, NULL, 0, 0), ('t', 'flac', 1, 16, 2, 1, NULL, 0, 0);
             INSERT INTO song_versions (version_id, song_id, name, created_at) VALUES (1, 't', 'Fast', 50), (2, 's', 'Slowed', 60);
             INSERT INTO play_events VALUES ('DEV:1', 'DEV', 1, 's', 1, 2, 0, 1, 1, 1, 'finished', NULL, NULL, NULL),
               ('DEV:2', 'DEV', 2, 's', 3, 4, 0, 1, 1, 1, 'finished', NULL, NULL, NULL);
             INSERT INTO play_details (event_id, start_reason, version_id) VALUES ('DEV:1', 'auto', 1), ('DEV:2', 'auto', 2);",
        )
        .unwrap();
        let db = Db::init(conn, None).unwrap();
        let named: i64 = db
            .conn()
            .query_row(
                "SELECT count(DISTINCT uid) FROM song_versions WHERE length(uid) = 32 AND updated_at = created_at AND updated_by = 'DEV'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(named, 2);
        let mut stmt = db.conn().prepare("SELECT version_id FROM play_details ORDER BY event_id").unwrap();
        let of: Vec<Option<i64>> = stmt.query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(of, [None, Some(2)]);
    }

    /// The sidebar of a desktop was synced as the pins of every device: the pins it had from there stay
    /// pinned, the phone's own newer ones are not lost, and what was never synced stays in the sidebar.
    #[test]
    fn pins_that_were_synced_with_the_sidebar_stay_pinned() {
        // The sidebar, the pins of all devices here, and as the storage has them.
        let after = |sidebar: Option<&str>, own: Option<&str>, stored: Option<&str>| {
            let conn = Connection::open_in_memory().unwrap();
            conn.execute_batch(SCHEMA_V1).unwrap();
            for sql in &MIGRATIONS[..5] {
                conn.execute_batch(sql).unwrap();
            }
            let put = |key: &str, value: String| {
                conn.execute("INSERT INTO settings_shared VALUES (?1, ?2, 5, 'a')", [key, &value]).unwrap();
            };
            if let Some(ids) = sidebar {
                put("preferences", format!(r#"{{"pinnedPlaylists":{ids},"isBarHidden":false}}"#));
            }
            if let Some(ids) = own {
                put("playlists.pinned", ids.to_owned());
            }
            if let Some(ids) = stored {
                let body = format!(r#"{{"at":1,"by":"b","value":{ids}}}"#);
                conn.execute("INSERT INTO sync_docs VALUES ('docs/settings/pinned-playlists.json', ?1)", [body])
                    .unwrap();
            }
            conn.execute_batch(MIGRATIONS[5]).unwrap();
            let sql = "SELECT value FROM settings_shared WHERE key = 'playlists.pinned'";
            conn.query_row(sql, [], |row| row.get::<_, String>(0)).optional().unwrap()
        };
        let (old, new) = (r#"["x"]"#, r#"["x","y"]"#);
        let kept = |ids: &str| Some(ids.to_owned());
        assert_eq!(after(Some(old), None, Some(old)), kept(old), "it was the desktop's list alone");
        assert_eq!(after(Some(new), Some(old), Some(old)), kept(new), "pinned since the last sync");
        assert_eq!(after(Some(old), Some(new), Some(old)), kept(new), "the phone's own is the newer");
        assert_eq!(after(None, Some(new), Some(old)), kept(new), "a phone");
        assert_eq!(after(Some(old), None, None), None, "never synced");
    }

    #[test]
    fn a_new_file_walks_the_same_path_as_a_migrated_one() {
        let fresh = Db::open_in_memory().unwrap();
        let conn = Connection::open_in_memory().unwrap();
        v1_file(&conn);
        let migrated = Db::init(conn, None).unwrap();
        assert_eq!(tables(&fresh), tables(&migrated));
        assert!(fresh.meta("migrated_v2_at").unwrap().is_none());
    }
}
