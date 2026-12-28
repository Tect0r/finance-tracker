//! Full backup / restore (`.financebackup`) — Slice 6.
//!
//! A backup is one ZIP file:
//!   * `manifest.json` — format version, app version, schema version, creation
//!     time, per-component size + SHA-256, record counts
//!   * `finance.db`    — consistent copy made with `VACUUM INTO` (WAL-safe)
//!   * `ml_model.json` — local ML state, when one exists
//!
//! Restore replaces the current state (no merge) in this order: read + verify
//! manifest and checksums (nothing touched) -> safety backup of the current
//! state -> extract to a temp folder -> integrity check + migrate the extracted
//! copy -> swap files -> reopen. Any failure before the swap leaves the active
//! data untouched; a failure during the swap rolls the old files back.
//! Backups are unencrypted and contain no credentials (the app stores none).

use crate::db::db_err;
use crate::migrations::{backups_dir, schema_version, LATEST_SCHEMA_VERSION};
use crate::AppState;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use tauri::State;

pub const FORMAT_VERSION: i64 = 1;
const DB_NAME: &str = "finance.db";
const ML_NAME: &str = "ml_model.json";
const MANIFEST_NAME: &str = "manifest.json";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Manifest {
    pub format_version: i64,
    pub app_version: String,
    pub schema_version: i64,
    pub created_at: String,
    pub components: Vec<Component>,
    #[serde(default)]
    pub counts: BTreeMap<String, i64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreInfo {
    pub safety_backup: String,
    pub manifest: Manifest,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn sha_of_file(path: &Path) -> Result<(u64, String), String> {
    let mut f = std::fs::File::open(path).map_err(|e| format!("Cannot read file: {e}"))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("Cannot read file: {e}"))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
        total += n as u64;
    }
    Ok((total, hex(&h.finalize())))
}

fn temp_dir_in(db_path: &Path, prefix: &str) -> Result<PathBuf, String> {
    let dir = backups_dir(db_path).join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).map_err(|e| format!("Cannot create temp folder: {e}"))?;
    Ok(dir)
}

fn count(conn: &Connection, table: &str) -> i64 {
    conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap_or(0)
}

/// Create a full backup of the live state at `dest` (replaced if it exists).
pub fn create_backup_core(conn: &Connection, db_path: &Path, dest: &Path) -> Result<Manifest, String> {
    let tmp = temp_dir_in(db_path, "backup-tmp")?;
    let result = (|| -> Result<Manifest, String> {
        let db_copy = tmp.join(DB_NAME);
        crate::migrations::write_validated_copy(conn, &db_copy)?;
        let mut components = Vec::new();
        let (size, sha) = sha_of_file(&db_copy)?;
        components.push(Component { name: DB_NAME.into(), size, sha256: sha });

        let ml_src = crate::ml::model_path(db_path);
        let ml_copy = tmp.join(ML_NAME);
        if ml_src.exists() {
            std::fs::copy(&ml_src, &ml_copy).map_err(|e| format!("Cannot read ML state: {e}"))?;
            let (size, sha) = sha_of_file(&ml_copy)?;
            components.push(Component { name: ML_NAME.into(), size, sha256: sha });
        }

        let mut counts = BTreeMap::new();
        for (k, table) in [
            ("accounts", "accounts"),
            ("transactions", "transactions"),
            ("importBatches", "import_batches"),
            ("categories", "categories"),
            ("rules", "categorization_rules"),
            ("tags", "tags"),
            ("budgetPeriods", "budget_periods"),
            ("recurringPayments", "recurring_payments"),
        ] {
            counts.insert(k.to_string(), count(conn, table));
        }

        let manifest = Manifest {
            format_version: FORMAT_VERSION,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            schema_version: schema_version(conn).map_err(db_err)?,
            created_at: chrono::Utc::now().to_rfc3339(),
            components,
            counts,
        };

        let partial = PathBuf::from(format!("{}.partial", dest.display()));
        {
            let file = std::fs::File::create(&partial)
                .map_err(|e| format!("Cannot write backup file: {e}"))?;
            let mut zip = zip::ZipWriter::new(file);
            let opts = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            let zerr = |e: zip::result::ZipError| format!("Cannot write backup file: {e}");
            zip.start_file(MANIFEST_NAME, opts).map_err(zerr)?;
            zip.write_all(serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?.as_bytes())
                .map_err(|e| e.to_string())?;
            for c in &manifest.components {
                zip.start_file(c.name.as_str(), opts).map_err(zerr)?;
                let mut f = std::fs::File::open(tmp.join(&c.name)).map_err(|e| e.to_string())?;
                std::io::copy(&mut f, &mut zip).map_err(|e| format!("Cannot write backup file: {e}"))?;
            }
            zip.finish().map_err(zerr)?;
        }
        // The finished file must verify before it replaces anything.
        if let Err(e) = verify_archive(&partial) {
            let _ = std::fs::remove_file(&partial);
            return Err(format!("Backup verification failed: {e}"));
        }
        std::fs::rename(&partial, dest).map_err(|e| {
            let _ = std::fs::remove_file(&partial);
            format!("Cannot save backup file: {e}")
        })?;
        Ok(manifest)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn open_archive(path: &Path) -> Result<zip::ZipArchive<std::fs::File>, String> {
    let f = std::fs::File::open(path).map_err(|_| "The backup file cannot be opened.".to_string())?;
    zip::ZipArchive::new(f).map_err(|_| "This is not a valid Finance Tracker backup file.".to_string())
}

fn read_manifest(ar: &mut zip::ZipArchive<std::fs::File>) -> Result<Manifest, String> {
    let mut entry = ar
        .by_name(MANIFEST_NAME)
        .map_err(|_| "This is not a valid Finance Tracker backup file (manifest missing).".to_string())?;
    let mut text = String::new();
    entry
        .read_to_string(&mut text)
        .map_err(|_| "The backup manifest is unreadable.".to_string())?;
    let m: Manifest =
        serde_json::from_str(&text).map_err(|_| "The backup manifest is damaged.".to_string())?;
    if m.format_version > FORMAT_VERSION {
        return Err(format!(
            "This backup uses format {} which is newer than this app supports ({}). Please update the app first.",
            m.format_version, FORMAT_VERSION
        ));
    }
    if m.format_version < 1 {
        return Err("Unsupported backup format.".to_string());
    }
    if !m.components.iter().any(|c| c.name == DB_NAME) {
        return Err("The backup contains no database.".to_string());
    }
    for c in &m.components {
        if c.name != DB_NAME && c.name != ML_NAME {
            return Err("The backup contains unexpected files.".to_string());
        }
    }
    Ok(m)
}

/// Validate manifest and every component's size + SHA-256 without writing
/// anything. Returns the manifest.
pub fn verify_archive(path: &Path) -> Result<Manifest, String> {
    let mut ar = open_archive(path)?;
    let m = read_manifest(&mut ar)?;
    for c in &m.components {
        let mut entry = ar
            .by_name(&c.name)
            .map_err(|_| format!("The backup is incomplete ({} missing).", c.name))?;
        let mut h = Sha256::new();
        let mut buf = [0u8; 64 * 1024];
        let mut total = 0u64;
        loop {
            let n = entry.read(&mut buf).map_err(|_| "The backup file is damaged.".to_string())?;
            if n == 0 {
                break;
            }
            h.update(&buf[..n]);
            total += n as u64;
        }
        if total != c.size || hex(&h.finalize()) != c.sha256 {
            return Err(format!("Checksum mismatch for {} — the backup is corrupt.", c.name));
        }
    }
    Ok(m)
}

fn extract_component(path: &Path, name: &str, dest: &Path) -> Result<(), String> {
    let mut ar = open_archive(path)?;
    let mut entry = ar.by_name(name).map_err(|_| format!("{name} missing in backup."))?;
    let mut out = std::fs::File::create(dest).map_err(|e| format!("Cannot extract backup: {e}"))?;
    std::io::copy(&mut entry, &mut out).map_err(|e| format!("Cannot extract backup: {e}"))?;
    Ok(())
}

/// Open the extracted database, check it, and bring it to the current schema —
/// all in temp space.
fn prepare_extracted_db(path: &Path) -> Result<(), String> {
    {
        let c = Connection::open(path).map_err(|_| "The database in the backup is unreadable.".to_string())?;
        let ok: String = c
            .query_row("PRAGMA integrity_check", [], |r| r.get(0))
            .map_err(|_| "The database in the backup is damaged.".to_string())?;
        if ok != "ok" {
            return Err("The database in the backup failed its integrity check.".to_string());
        }
        let v = schema_version(&c).map_err(db_err)?;
        if v > LATEST_SCHEMA_VERSION {
            return Err(format!(
                "The backup's database (schema v{v}) is newer than this app supports (v{LATEST_SCHEMA_VERSION}). Please update the app first."
            ));
        }
        for table in ["transactions", "categories"] {
            let has: i64 = c
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name=?1",
                    [table],
                    |r| r.get(0),
                )
                .map_err(db_err)?;
            if has == 0 {
                return Err("The backup does not contain a Finance Tracker database.".to_string());
            }
        }
    }
    let conn = crate::db::init_db(path).map_err(|e| format!("Could not upgrade the backup data: {e}"))?;
    let fk: i64 = conn
        .prepare("PRAGMA foreign_key_check")
        .and_then(|mut s| s.query_map([], |_| Ok(())).map(|r| r.count() as i64))
        .map_err(db_err)?;
    if fk != 0 {
        return Err("The backup data has broken references.".to_string());
    }
    let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    drop(conn);
    for s in ["-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{s}", path.display()));
    }
    Ok(())
}

fn sidecar(p: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{suffix}", p.display()))
}

/// Restore `src` into the live database held by `guard`. See module docs.
pub fn restore_core(guard: &mut Connection, db_path: &Path, src: &Path) -> Result<RestoreInfo, String> {
    // 1–3: verify before touching anything.
    let manifest = verify_archive(src)?;

    // 4: safety backup of the current state.
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S");
    let safety = backups_dir(db_path).join(format!("safety-before-restore-{stamp}.financebackup"));
    std::fs::create_dir_all(backups_dir(db_path)).map_err(|e| e.to_string())?;
    create_backup_core(guard, db_path, &safety)
        .map_err(|e| format!("Safety backup failed, nothing was changed: {e}"))?;

    // 5–8: extract and prepare in temp space.
    let tmp = temp_dir_in(db_path, "restore-tmp")?;
    let outcome = (|| -> Result<(), String> {
        let new_db = tmp.join(DB_NAME);
        extract_component(src, DB_NAME, &new_db)?;
        prepare_extracted_db(&new_db)?;
        let has_ml = manifest.components.iter().any(|c| c.name == ML_NAME);
        if has_ml {
            extract_component(src, ML_NAME, &tmp.join(ML_NAME))?;
        }

        // 9: swap. Release the live connection, move old files aside, move the
        // prepared copy in, reopen. Roll back on any failure.
        let _ = guard.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
        let placeholder = Connection::open_in_memory().map_err(db_err)?;
        drop(std::mem::replace(&mut *guard, placeholder));
        for s in ["-wal", "-shm"] {
            let _ = std::fs::remove_file(sidecar(db_path, s));
        }
        let aside = tmp.join("old-finance.db");
        let had_old = db_path.exists();
        if had_old {
            std::fs::rename(db_path, &aside).map_err(|e| {
                reopen_into(guard, db_path);
                format!("Could not replace the database (nothing changed): {e}")
            })?;
        }
        let rollback = |guard: &mut Connection| {
            let _ = std::fs::remove_file(db_path);
            if had_old {
                let _ = std::fs::rename(&aside, db_path);
            }
            reopen_into(guard, db_path);
        };
        if let Err(e) = std::fs::rename(&new_db, db_path) {
            rollback(guard);
            return Err(format!("Could not install the restored database: {e}"));
        }
        match crate::db::init_db(db_path) {
            Ok(c) => *guard = c,
            Err(e) => {
                for s in ["-wal", "-shm"] {
                    let _ = std::fs::remove_file(sidecar(db_path, s));
                }
                rollback(guard);
                return Err(format!("The restored database could not be opened; previous data was kept: {e}"));
            }
        }

        // ML state follows the backup (absent in backup = none after restore).
        let ml_dst = crate::ml::model_path(db_path);
        if has_ml {
            let _ = std::fs::copy(tmp.join(ML_NAME), &ml_dst);
        } else {
            let _ = std::fs::remove_file(&ml_dst);
        }
        Ok(())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    outcome?;
    Ok(RestoreInfo { safety_backup: safety.to_string_lossy().to_string(), manifest })
}

fn reopen_into(guard: &mut Connection, db_path: &Path) {
    if let Ok(c) = crate::db::init_db(db_path) {
        *guard = c;
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn create_full_backup(state: State<AppState>, dest: String) -> Result<Manifest, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_backup_core(&conn, &state.db_path, Path::new(&dest))
}

/// Read and verify a backup without changing anything (for the confirmation
/// dialog before a restore).
#[tauri::command]
pub fn inspect_full_backup(src: String) -> Result<Manifest, String> {
    verify_archive(Path::new(&src))
}

#[tauri::command]
pub fn restore_full_backup(state: State<AppState>, src: String) -> Result<RestoreInfo, String> {
    let mut guard = state.db.lock().map_err(|e| e.to_string())?;
    let info = restore_core(&mut guard, &state.db_path, Path::new(&src))?;
    if let Ok(mut ml) = state.ml.lock() {
        *ml = crate::ml::load_cached_model(&state.db_path);
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn dir() -> Dir {
        let p = std::env::temp_dir().join(format!("ft-bk-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&p).unwrap();
        Dir(p)
    }

    fn new_live(d: &Dir) -> (Connection, PathBuf) {
        let p = d.0.join("finance.db");
        (crate::db::init_db(&p).unwrap(), p)
    }

    fn add_tx(conn: &Connection, desc: &str) -> String {
        let acct = crate::migrations::ensure_default_account(conn).unwrap();
        let id = crate::db::new_id();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, account_id, source_row_hash, ignored, needs_review, created_at, updated_at)
             VALUES (?1, '2026-06-01', ?2, -5, 'expense', ?3, ?4, 0, 0, ?5, ?5)",
            rusqlite::params![id, desc, acct, crate::db::new_id(), crate::db::now_iso()],
        )
        .unwrap();
        id
    }

    fn tx_descs(conn: &Connection) -> Vec<String> {
        let mut s = conn.prepare("SELECT description FROM transactions ORDER BY description").unwrap();
        s.query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
    }

    #[test]
    fn round_trip_restores_everything_and_makes_safety_backup() {
        let d = dir();
        let (mut conn, db_path) = new_live(&d);
        let t = add_tx(&conn, "alpha");
        crate::tags::set_transaction_tags_core(&conn, &t, &["Urlaub".to_string()]).unwrap();
        std::fs::write(crate::ml::model_path(&db_path), b"{\"v\":1}").unwrap();
        let bk = d.0.join("a.financebackup");
        let m = create_backup_core(&conn, &db_path, &bk).unwrap();
        assert_eq!(m.format_version, 1);
        assert_eq!(m.schema_version, LATEST_SCHEMA_VERSION);
        assert_eq!(m.counts["transactions"], 1);
        assert_eq!(m.counts["tags"], 1);
        assert!(m.components.iter().any(|c| c.name == ML_NAME));

        // Change state, then restore.
        add_tx(&conn, "beta");
        std::fs::write(crate::ml::model_path(&db_path), b"{\"v\":2}").unwrap();
        let info = restore_core(&mut conn, &db_path, &bk).unwrap();
        assert_eq!(tx_descs(&conn), vec!["alpha".to_string()]);
        assert_eq!(crate::tags::list_tags_core(&conn).unwrap().len(), 1);
        assert_eq!(std::fs::read(crate::ml::model_path(&db_path)).unwrap(), b"{\"v\":1}");
        // The pre-restore state (alpha + beta) is recoverable.
        let safety = PathBuf::from(&info.safety_backup);
        assert!(verify_archive(&safety).is_ok());
        assert_eq!(verify_archive(&safety).unwrap().counts["transactions"], 2);
        // The connection is live and writable afterwards.
        add_tx(&conn, "gamma");
        assert_eq!(tx_descs(&conn).len(), 2);
    }

    #[test]
    fn corrupt_future_and_foreign_files_are_rejected_without_touching_data() {
        let d = dir();
        let (mut conn, db_path) = new_live(&d);
        add_tx(&conn, "keep");
        let bk = d.0.join("a.financebackup");
        create_backup_core(&conn, &db_path, &bk).unwrap();

        // Rebuild the archive with different db bytes but the original manifest.
        let mut ar = open_archive(&bk).unwrap();
        let mut manifest = String::new();
        ar.by_name(MANIFEST_NAME).unwrap().read_to_string(&mut manifest).unwrap();
        let mut dbbytes = Vec::new();
        ar.by_name(DB_NAME).unwrap().read_to_end(&mut dbbytes).unwrap();
        let write = |path: &Path, manifest: &str, db: &[u8]| {
            let mut z = zip::ZipWriter::new(std::fs::File::create(path).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            z.start_file(MANIFEST_NAME, o).unwrap();
            z.write_all(manifest.as_bytes()).unwrap();
            z.start_file(DB_NAME, o).unwrap();
            z.write_all(db).unwrap();
            z.finish().unwrap();
        };
        let mut tampered = dbbytes.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 0xFF;
        let bad = d.0.join("bad.financebackup");
        write(&bad, &manifest, &tampered);
        let err = restore_core(&mut conn, &db_path, &bad).unwrap_err();
        assert!(err.contains("Checksum"), "{err}");

        let future = d.0.join("future.financebackup");
        write(&future, &manifest.replace("\"formatVersion\": 1", "\"formatVersion\": 99"), &dbbytes);
        let err = restore_core(&mut conn, &db_path, &future).unwrap_err();
        assert!(err.contains("newer"), "{err}");

        let junk = d.0.join("junk.financebackup");
        std::fs::write(&junk, b"not a zip").unwrap();
        assert!(restore_core(&mut conn, &db_path, &junk).is_err());
        assert!(restore_core(&mut conn, &db_path, &d.0.join("missing.financebackup")).is_err());

        // Nothing changed and no safety backup was even needed.
        assert_eq!(tx_descs(&conn), vec!["keep".to_string()]);
        assert!(!backups_dir(&db_path).exists()
            || std::fs::read_dir(backups_dir(&db_path))
                .unwrap()
                .all(|e| !e.unwrap().file_name().to_string_lossy().starts_with("safety-")));
    }

    #[test]
    fn newer_database_inside_backup_is_rejected_and_live_data_survives() {
        let d = dir();
        let (mut conn, db_path) = new_live(&d);
        add_tx(&conn, "keep");
        // A backup whose database claims a future schema version.
        let other = dir();
        let (c2, p2) = new_live(&other);
        c2.execute_batch(&format!("PRAGMA user_version = {};", LATEST_SCHEMA_VERSION + 1)).unwrap();
        let bk = d.0.join("n.financebackup");
        create_backup_core(&c2, &p2, &bk).unwrap();
        let err = restore_core(&mut conn, &db_path, &bk).unwrap_err();
        assert!(err.contains("newer"), "{err}");
        assert_eq!(tx_descs(&conn), vec!["keep".to_string()]);
        add_tx(&conn, "still-writable");
    }

    #[test]
    fn older_schema_backup_is_migrated_during_restore() {
        let d = dir();
        let (mut conn, db_path) = new_live(&d);
        let other = dir();
        let (c2, p2) = new_live(&other);
        add_tx(&c2, "old");
        // Downgrade the backup source to schema v3 (no transfers, no tags).
        c2.execute_batch(
            "DROP TABLE flexible_envelope_accounts; DROP TABLE flexible_envelope_tags;
             DROP TABLE rule_tags; DROP TABLE transaction_tags; DROP TABLE tags;
             DROP VIEW transfer_members; DROP TABLE transfer_links;
             PRAGMA user_version = 3;",
        )
        .unwrap();
        let bk = d.0.join("old.financebackup");
        let m = create_backup_core(&c2, &p2, &bk).unwrap();
        assert_eq!(m.schema_version, 3);
        restore_core(&mut conn, &db_path, &bk).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), LATEST_SCHEMA_VERSION);
        assert_eq!(tx_descs(&conn), vec!["old".to_string()]);
        assert_eq!(crate::tags::list_tags_core(&conn).unwrap().len(), 0); // tables exist again
    }

    /// Every table's row count survives a backup + restore into a different
    /// database (clean-installation scenario), with data in all main domains.
    #[test]
    fn round_trip_into_clean_install_reproduces_every_table() {
        let src_dir = dir();
        let (c1, p1) = new_live(&src_dir);
        let t1 = add_tx(&c1, "one");
        let t2 = add_tx(&c1, "two");
        crate::tags::set_transaction_tags_core(&c1, &t1, &["A".to_string(), "B".to_string()]).unwrap();
        crate::transfers::link_core(&c1, &t1, &t2).ok(); // may be refused (same account); fine
        let now = crate::db::now_iso();
        let acct2 = crate::db::new_id();
        c1.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance, created_at, updated_at)
             VALUES (?1, 'Zweit', 'savings', 'EUR', 0, 0, ?2, ?2)",
            rusqlite::params![acct2, now],
        )
        .unwrap();
        let period = crate::db::new_id();
        c1.execute(
            "INSERT INTO budget_periods (id, year, month, name, expected_income, created_at, updated_at)
             VALUES (?1, 2026, 6, 'Juni', 1000, ?2, ?2)",
            rusqlite::params![period, now],
        )
        .unwrap();
        c1.execute("INSERT OR REPLACE INTO settings (key, value) VALUES ('currency', 'CHF')", []).ok();
        std::fs::write(crate::ml::model_path(&p1), b"{\"ml\":true}").unwrap();

        let tables = |c: &Connection| -> BTreeMap<String, i64> {
            let names: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .map(|r| r.unwrap())
                .collect();
            names.into_iter().map(|n| { let k = count(c, &n); (n, k) }).collect()
        };
        let before = tables(&c1);
        let bk = src_dir.0.join("full.financebackup");
        create_backup_core(&c1, &p1, &bk).unwrap();

        // "Clean installation": a fresh app-data dir with a fresh db.
        let dst_dir = dir();
        let (mut c2, p2) = new_live(&dst_dir);
        restore_core(&mut c2, &p2, &bk).unwrap();
        assert_eq!(tables(&c2), before);
        assert_eq!(std::fs::read(crate::ml::model_path(&p2)).unwrap(), b"{\"ml\":true}");
        assert_eq!(count(&c2, "accounts"), count(&c1, "accounts"));
    }

    #[test]
    fn backup_without_ml_state_clears_ml_on_restore() {
        let d = dir();
        let (mut conn, db_path) = new_live(&d);
        let bk = d.0.join("a.financebackup");
        create_backup_core(&conn, &db_path, &bk).unwrap();
        std::fs::write(crate::ml::model_path(&db_path), b"{}").unwrap();
        restore_core(&mut conn, &db_path, &bk).unwrap();
        assert!(!crate::ml::model_path(&db_path).exists());
    }
}
