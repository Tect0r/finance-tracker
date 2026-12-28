//! Ordered, versioned schema migrations (multi-account upgrade, spec §12).
//!
//! The schema version lives in SQLite's `PRAGMA user_version`.
//!
//! * **v0** – databases created before the runner existed. All their (idempotent)
//!   structure is created by `db::run_migrations`; once that has run, the
//!   database is adopted as the **v1 baseline**.
//! * **v5** – tags, transaction/rule tags, envelope tag + account scopes.
//! * **v4** – `transfer_links` (internal transfers between own accounts).
//! * **v2** – financial accounts: extends `accounts`, adds `account_id` to
//!   `transactions` and `import_batches`, creates the default account and
//!   assigns every existing row to it.
//!
//! Every migration runs in its own transaction together with integrity checks and
//! only then records the new version, so a failure rolls back and leaves the
//! previous, working database untouched. Before an *upgrade of an existing
//! database* a consistent safety copy is written to `<data dir>/backups/` with
//! `VACUUM INTO` (WAL-safe) and validated.

use crate::db::{add_column_if_missing, new_id, now_iso};
use rusqlite::{Connection, OptionalExtension};
use std::path::{Path, PathBuf};

/// Newest schema version this build knows how to produce.
pub const LATEST_SCHEMA_VERSION: i64 = 6;

/// Settings key holding the id of the fallback ("default") financial account.
pub const DEFAULT_ACCOUNT_SETTING: &str = "defaultAccountId";

/// Name given to the account that adopts pre-upgrade transactions.
pub const LEGACY_ACCOUNT_NAME: &str = "Bisheriges Hauptkonto";
/// Name of the account created on a brand-new installation.
pub const FRESH_ACCOUNT_NAME: &str = "Hauptkonto";

pub fn schema_version(conn: &Connection) -> rusqlite::Result<i64> {
    conn.query_row("PRAGMA user_version", [], |r| r.get(0))
}

fn set_schema_version(conn: &Connection, v: i64) -> rusqlite::Result<()> {
    conn.pragma_update(None, "user_version", v)
}

fn has_table(conn: &Connection, name: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [name],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n != 0)
}

/// Directory for automatic safety copies, next to the database file.
pub fn backups_dir(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .map(|p| p.join("backups"))
        .unwrap_or_else(|| PathBuf::from("backups"))
}

/// Write a consistent, validated copy of the open database to `dest`
/// (`VACUUM INTO` handles WAL state safely). Fails if `dest` already exists.
pub fn write_validated_copy(conn: &Connection, dest: &Path) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("Cannot create backup folder: {e}"))?;
    }
    if dest.exists() {
        return Err("Backup target already exists.".to_string());
    }
    let dest_str = dest.to_string_lossy().to_string();
    conn.execute("VACUUM INTO ?1", [dest_str])
        .map_err(|e| format!("Cannot write safety backup: {e}"))?;
    // Validate the copy by opening it independently.
    let check = Connection::open(dest).map_err(|e| format!("Safety backup unreadable: {e}"))?;
    let result: String = check
        .query_row("PRAGMA integrity_check", [], |r| r.get(0))
        .map_err(|e| format!("Safety backup check failed: {e}"))?;
    if result != "ok" {
        let _ = std::fs::remove_file(dest);
        return Err("Safety backup failed its integrity check.".to_string());
    }
    Ok(())
}

/// If the database exists with data and is older than this build's schema,
/// write a validated pre-migration safety copy. Returns its path (None when the
/// database is brand new or already current).
pub fn backup_before_upgrade(conn: &Connection, db_path: &Path) -> Result<Option<PathBuf>, String> {
    let from = schema_version(conn).map_err(|e| e.to_string())?;
    if from >= LATEST_SCHEMA_VERSION {
        return Ok(None);
    }
    if !has_table(conn, "transactions").map_err(|e| e.to_string())? {
        return Ok(None); // brand-new database: nothing to protect
    }
    let stamp = chrono::Utc::now().format("%Y%m%dT%H%M%S");
    let dest = backups_dir(db_path).join(format!("pre-migration-v{from}-{stamp}.db"));
    write_validated_copy(conn, &dest)?;
    Ok(Some(dest))
}

/// Apply every pending migration in order. Called at the end of
/// `db::run_migrations`, after the idempotent legacy structure exists.
pub fn apply(conn: &Connection) -> rusqlite::Result<()> {
    let mut version = schema_version(conn)?;
    if version == 0 {
        // Adopt a pre-runner database (or a freshly created one) as baseline v1.
        set_schema_version(conn, 1)?;
        version = 1;
    }
    while version < LATEST_SCHEMA_VERSION {
        let next = version + 1;
        let tx = conn.unchecked_transaction()?;
        match next {
            2 => migrate_v2_accounts(&tx)?,
            3 => migrate_v3_recurring_account(&tx)?,
            4 => migrate_v4_transfer_links(&tx)?,
            5 => crate::tags::create_schema(&tx)?,
            6 => crate::multicat::create_schema(&tx)?,
            other => {
                return Err(rusqlite::Error::InvalidParameterName(format!(
                    "no migration defined for schema version {other}"
                )))
            }
        }
        verify_integrity(&tx)?;
        set_schema_version(&tx, next)?;
        tx.commit()?;
        version = next;
    }
    Ok(())
}

/// Post-migration checks; any problem aborts (and rolls back) the migration.
fn verify_integrity(conn: &Connection) -> rusqlite::Result<()> {
    let quick: String = conn.query_row("PRAGMA quick_check", [], |r| r.get(0))?;
    if quick != "ok" {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "integrity check failed after migration: {quick}"
        )));
    }
    for table in ["transactions", "import_batches", "accounts"] {
        let violations: i64 = conn
            .prepare(&format!("PRAGMA foreign_key_check({table})"))?
            .query_map([], |_| Ok(()))?
            .count() as i64;
        if violations > 0 {
            return Err(rusqlite::Error::InvalidParameterName(format!(
                "foreign-key violations in {table} after migration"
            )));
        }
    }
    Ok(())
}

/// v4: explicit transfer links between two owned transactions (Slice 4).
fn migrate_v4_transfer_links(conn: &Connection) -> rusqlite::Result<()> {
    crate::transfers::create_schema(conn)
}

/// v2: financial accounts.
/// v3: recurring series remember the account of their most recent charge so the
/// sidebar account view can filter them. Existing series are assigned to the
/// default account (they were all detected from it).
fn migrate_v3_recurring_account(conn: &Connection) -> rusqlite::Result<()> {
    add_column_if_missing(
        conn,
        "recurring_payments",
        "account_id",
        "account_id TEXT REFERENCES accounts(id)",
    )?;
    conn.execute(
        "UPDATE recurring_payments
            SET account_id = (SELECT value FROM settings WHERE key = ?1)
          WHERE account_id IS NULL",
        [DEFAULT_ACCOUNT_SETTING],
    )?;
    Ok(())
}

fn migrate_v2_accounts(conn: &Connection) -> rusqlite::Result<()> {
    // Extend the existing (manual-balance) accounts table — one source of truth.
    add_column_if_missing(conn, "accounts", "provider", "provider TEXT")?;
    add_column_if_missing(conn, "accounts", "iban_suffix", "iban_suffix TEXT")?;
    add_column_if_missing(conn, "accounts", "icon", "icon TEXT")?;
    add_column_if_missing(conn, "accounts", "color_token", "color_token TEXT")?;
    add_column_if_missing(conn, "accounts", "sort_order", "sort_order INTEGER NOT NULL DEFAULT 0")?;
    // Stable ordering for pre-existing accounts.
    conn.execute(
        "UPDATE accounts SET sort_order = (SELECT COUNT(*) FROM accounts a2
            WHERE a2.created_at < accounts.created_at OR (a2.created_at = accounts.created_at AND a2.id < accounts.id))
         WHERE sort_order = 0",
        [],
    )?;

    add_column_if_missing(conn, "transactions", "account_id", "account_id TEXT REFERENCES accounts(id)")?;
    add_column_if_missing(conn, "import_batches", "account_id", "account_id TEXT REFERENCES accounts(id)")?;

    let default_id = ensure_default_account(conn)?;

    // Assign every pre-existing row, THEN enforce non-null with triggers.
    conn.execute("UPDATE transactions SET account_id = ?1 WHERE account_id IS NULL", [&default_id])?;
    conn.execute("UPDATE import_batches SET account_id = ?1 WHERE account_id IS NULL", [&default_id])?;

    create_account_guards(conn)?;
    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_transactions_account ON transactions(account_id);
         CREATE INDEX IF NOT EXISTS idx_transactions_account_date ON transactions(account_id, date);",
    )?;
    Ok(())
}

/// SQLite cannot add a NOT NULL foreign key to an existing table, so the
/// "every transaction belongs to exactly one account" invariant is enforced by
/// triggers: inserts without an account fall back to the default account, and an
/// update can never null the account out.
pub(crate) fn create_account_guards(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(&format!(
        "CREATE TRIGGER IF NOT EXISTS trg_transactions_default_account
         AFTER INSERT ON transactions
         WHEN NEW.account_id IS NULL
         BEGIN
            UPDATE transactions SET account_id = (SELECT value FROM settings WHERE key = '{DEFAULT_ACCOUNT_SETTING}')
            WHERE id = NEW.id;
         END;
         CREATE TRIGGER IF NOT EXISTS trg_transactions_account_not_null
         BEFORE UPDATE OF account_id ON transactions
         WHEN NEW.account_id IS NULL
         BEGIN
            SELECT RAISE(ABORT, 'A transaction must belong to an account.');
         END;
         CREATE TRIGGER IF NOT EXISTS trg_import_batches_default_account
         AFTER INSERT ON import_batches
         WHEN NEW.account_id IS NULL
         BEGIN
            UPDATE import_batches SET account_id = (SELECT value FROM settings WHERE key = '{DEFAULT_ACCOUNT_SETTING}')
            WHERE id = NEW.id;
         END;"
    ))
}

/// Make sure a usable default account exists and `defaultAccountId` points at it.
/// Idempotent; called by the v2 migration, on every startup and after a reset.
/// The generated account is excluded from safe-to-spend (its balance is unknown).
pub(crate) fn ensure_default_account(conn: &Connection) -> rusqlite::Result<String> {
    let current: Option<String> = conn
        .query_row(
            "SELECT a.id FROM settings s JOIN accounts a ON a.id = s.value WHERE s.key = ?1",
            [DEFAULT_ACCOUNT_SETTING],
            |r| r.get(0),
        )
        .optional()?;
    if let Some(id) = current {
        return Ok(id);
    }
    // Reuse an existing active account if the user already has some; otherwise create one.
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM accounts WHERE is_archived = 0 ORDER BY sort_order, created_at LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()?;
    let id = match existing {
        Some(id) => id,
        None => {
            let has_tx: bool = conn.query_row(
                "SELECT EXISTS(SELECT 1 FROM transactions)",
                [],
                |r| r.get::<_, i64>(0),
            )? != 0;
            let name = if has_tx { LEGACY_ACCOUNT_NAME } else { FRESH_ACCOUNT_NAME };
            let id = new_id();
            let now = now_iso();
            conn.execute(
                "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance,
                    include_in_safe_to_spend, is_archived, sort_order, created_at, updated_at)
                 VALUES (?1, ?2, 'checking', 'EUR', 0, 0, 0, 0, 0, ?3, ?3)",
                rusqlite::params![id, name, now],
            )?;
            id
        }
    };
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
        rusqlite::params![DEFAULT_ACCOUNT_SETTING, id],
    )?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a database in the exact pre-upgrade shape: legacy structure only,
    /// user_version 0, no account columns, with transactions already present.
    fn legacy_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_legacy_structure(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        conn.pragma_update(None, "user_version", 0).unwrap();
        for i in 0..5 {
            conn.execute(
                "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name,
                    source_file, source_row_hash, ignored, created_at, updated_at)
                 VALUES (?1, '2026-05-01', 'REWE', -10, 'expense', NULL, NULL, 'f.csv', ?2, 0, 'x', 'x')",
                rusqlite::params![format!("t{i}"), format!("h{i}")],
            )
            .unwrap();
        }
        conn.execute(
            "INSERT INTO import_batches (id, file_name, imported_at, rows_total, rows_imported, rows_duplicate, rows_invalid)
             VALUES ('b1', 'f.csv', 'x', 5, 5, 0, 0)",
            [],
        )
        .unwrap();
        conn
    }

    fn tx_accounts(conn: &Connection) -> Vec<Option<String>> {
        let mut s = conn.prepare("SELECT account_id FROM transactions").unwrap();
        s.query_map([], |r| r.get(0)).unwrap().collect::<Result<_, _>>().unwrap()
    }

    #[test]
    fn upgrade_assigns_all_existing_rows_to_default_account() {
        let conn = legacy_db();
        assert_eq!(schema_version(&conn).unwrap(), 0);
        apply(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), LATEST_SCHEMA_VERSION);

        let accts: Vec<(String, String)> = conn
            .prepare("SELECT id, name FROM accounts")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(accts.len(), 1);
        assert_eq!(accts[0].1, LEGACY_ACCOUNT_NAME);
        let ids = tx_accounts(&conn);
        assert_eq!(ids.len(), 5, "no transaction lost");
        assert!(ids.iter().all(|a| a.as_deref() == Some(accts[0].0.as_str())));
        let batch_acct: String = conn
            .query_row("SELECT account_id FROM import_batches", [], |r| r.get(0))
            .unwrap();
        assert_eq!(batch_acct, accts[0].0);
    }

    #[test]
    fn migration_is_idempotent_and_keeps_user_edits() {
        let conn = legacy_db();
        apply(&conn).unwrap();
        conn.execute("UPDATE accounts SET name = 'Girokonto'", []).unwrap();
        apply(&conn).unwrap();
        ensure_default_account(&conn).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        let name: String = conn.query_row("SELECT name FROM accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(name, "Girokonto");
    }

    #[test]
    fn existing_balance_accounts_are_kept_and_one_becomes_default() {
        let conn = legacy_db();
        // Pre-upgrade there was no sort_order column: simulate balance accounts.
        conn.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance,
                include_in_safe_to_spend, is_archived, created_at, updated_at)
             VALUES ('a1', 'Giro', 'checking', 'EUR', 0, 500, 1, 0, '2026-01-01', '2026-01-01')",
            [],
        )
        .unwrap();
        apply(&conn).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "no extra account when the user already has one");
        assert!(tx_accounts(&conn).iter().all(|a| a.as_deref() == Some("a1")));
    }

    #[test]
    fn inserts_without_account_get_default_and_null_update_is_rejected() {
        let conn = legacy_db();
        apply(&conn).unwrap();
        let default: String = conn
            .query_row("SELECT value FROM settings WHERE key = ?1", [DEFAULT_ACCOUNT_SETTING], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, source_row_hash, ignored, created_at, updated_at)
             VALUES ('new', '2026-06-01', 'X', -1, 'expense', 'hnew', 0, 'x', 'x')",
            [],
        )
        .unwrap();
        let acct: Option<String> = conn
            .query_row("SELECT account_id FROM transactions WHERE id = 'new'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(acct.as_deref(), Some(default.as_str()));
        assert!(conn.execute("UPDATE transactions SET account_id = NULL WHERE id = 'new'", []).is_err());
    }

    #[test]
    fn account_with_transactions_cannot_be_hard_deleted() {
        let conn = legacy_db();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        apply(&conn).unwrap();
        assert!(conn.execute("DELETE FROM accounts", []).is_err());
    }

    #[test]
    fn fresh_database_gets_empty_default_account() {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), LATEST_SCHEMA_VERSION);
        let name: String = conn.query_row("SELECT name FROM accounts", [], |r| r.get(0)).unwrap();
        assert_eq!(name, FRESH_ACCOUNT_NAME);
    }

    #[test]
    fn failed_migration_rolls_back_and_keeps_old_version() {
        let conn = legacy_db();
        // Sabotage: a dangling account reference makes the FK check fail inside the migration.
        conn.pragma_update(None, "foreign_keys", "OFF").unwrap();
        add_column_if_missing(&conn, "transactions", "account_id", "account_id TEXT REFERENCES accounts(id)").unwrap();
        conn.execute("UPDATE transactions SET account_id = 'ghost' WHERE id = 't0'", []).unwrap();
        assert!(apply(&conn).is_err());
        assert_eq!(schema_version(&conn).unwrap(), 1, "version not advanced");
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 5, "data intact");
        let has_prov: bool = conn
            .prepare("PRAGMA table_info(accounts)")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(1))
            .unwrap()
            .any(|c| c.unwrap() == "provider");
        assert!(!has_prov, "schema changes rolled back");
    }

    #[test]
    fn pre_upgrade_backup_is_written_validated_and_skipped_when_current() {
        let dir = std::env::temp_dir().join(format!("ft-mig-{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("finance.db");
        let conn = Connection::open(&db_path).unwrap();
        crate::db::run_legacy_structure(&conn).unwrap();
        conn.pragma_update(None, "user_version", 0).unwrap();
        let backup = backup_before_upgrade(&conn, &db_path).unwrap().expect("backup written");
        assert!(backup.exists());
        assert!(backup.starts_with(dir.join("backups")));
        apply(&conn).unwrap();
        assert!(backup_before_upgrade(&conn, &db_path).unwrap().is_none(), "no backup when current");
        drop(conn);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrade_across_skipped_versions_from_unversioned_db() {
        // v0 → latest in one go (the "skipped versions" case).
        let conn = legacy_db();
        apply(&conn).unwrap();
        assert_eq!(schema_version(&conn).unwrap(), LATEST_SCHEMA_VERSION);
    }

    /// Manual check against a COPY of a real database:
    /// `FT_REAL_DB_COPY=<path> cargo test real_db_copy -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn real_db_copy_upgrades_cleanly() {
        let path = std::env::var("FT_REAL_DB_COPY").expect("set FT_REAL_DB_COPY");
        let path = std::path::PathBuf::from(path);
        let count = |c: &Connection| -> i64 {
            c.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap()
        };
        let before = count(&Connection::open(&path).unwrap());
        let conn = crate::db::init_db(&path).unwrap();
        assert_eq!(count(&conn), before, "no transaction lost");
        let unassigned: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions WHERE account_id IS NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(unassigned, 0);
        let (n, name): (i64, String) = conn
            .query_row("SELECT COUNT(*), MIN(name) FROM accounts", [], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap();
        println!("tx={before} accounts={n} first={name} version={}", schema_version(&conn).unwrap());
        let backups = std::fs::read_dir(backups_dir(&path)).unwrap().count();
        println!("pre-migration backups: {backups}");
        assert!(backups >= 1);
        // second start must be a no-op
        drop(conn);
        let again = crate::db::init_db(&path).unwrap();
        assert_eq!(count(&again), before);
    }
}
