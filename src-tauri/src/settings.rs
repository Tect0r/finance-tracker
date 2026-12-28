//! Settings, export/import, backup, and danger-zone commands — Phase 8.

use crate::db::{new_id, now_iso};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::db_err;

const VALID_CATEGORY_TYPES: &[&str] =
    &["income", "expense", "internal", "review", "transfer", "ignore"];
const VALID_MATCH_TYPES: &[&str] = &["contains", "starts_with", "exact", "regex"];

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub currency: String,
    pub date_format: String,
    /// Which text to show as a transaction's description, and to feed the
    /// categorization rules: "enriched" (PayPal merchant/article when available)
    /// or "original" (the untouched bank Verwendungszweck).
    pub description_source: String,
    /// UI language: "en" or "de". Only affects displayed labels — never stored IDs.
    pub language: String,
    /// PayPal fuzzy-matching: max € difference between a PayPal amount and a
    /// bank amount still considered a candidate (see `paypal::base_score`).
    pub fuzzy_amount_tolerance: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportJsonSummary {
    pub imported: usize,
    pub skipped: usize,
}

// Portable, name-based export shapes (ids aren't meaningful across databases).
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CategoryExport {
    name: String,
    r#type: String,
    parent_name: Option<String>,
    monthly_budget: Option<f64>,
    description: Option<String>,
    active: bool,
    // Accounting flags + ordering. Optional so older exports (which lack them)
    // still import: when absent they are derived from `type`.
    #[serde(default)]
    counts_as_expense: Option<bool>,
    #[serde(default)]
    counts_as_income: Option<bool>,
    #[serde(default)]
    sort_order: Option<i64>,
    // Planning metadata (optional; derived from type when absent).
    #[serde(default)]
    cost_behavior: Option<String>,
    #[serde(default)]
    spending_role: Option<String>,
    #[serde(default)]
    is_budgetable: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RuleExport {
    pattern: String,
    match_type: String,
    category_name: String,
    priority: i64,
    active: bool,
    note: Option<String>,
}

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

fn get_setting(conn: &Connection, key: &str, default: &str) -> String {
    conn.query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
    .unwrap_or_else(|| default.to_string())
}

/// The configured PayPal fuzzy-match amount tolerance (€), used by
/// `paypal::base_score` and the fuzzy candidate filter. Defaults to 1.00.
pub fn fuzzy_amount_tolerance(conn: &Connection) -> f64 {
    get_setting(conn, "fuzzyAmountTolerance", "1.00")
        .parse()
        .unwrap_or(1.00)
}

/// SQL expression (transactions table must be aliased `t`) resolving the
/// description a transaction should display, honoring the "Description source"
/// setting: the PayPal-enriched text (merchant + Betreff/Hinweis/article) or the
/// original bank Verwendungszweck. For non-PayPal rows the enriched columns are
/// NULL, so both branches fall through to the original/raw description.
pub fn display_description_sql(conn: &Connection) -> &'static str {
    if get_setting(conn, "descriptionSource", "enriched") == "original" {
        "COALESCE(NULLIF(t.original_description, ''), t.description)"
    } else {
        "COALESCE(NULLIF(t.enriched_description, ''), NULLIF(t.merchant_name, ''), \
         NULLIF(t.paypal_article_name, ''), NULLIF(t.extracted_bank_merchant, ''), \
         NULLIF(t.original_description, ''), t.description)"
    }
}

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Result<AppSettings, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    get_settings_core(&conn)
}

fn get_settings_core(conn: &Connection) -> Result<AppSettings, String> {
    Ok(AppSettings {
        currency: get_setting(conn, "currency", "EUR"),
        date_format: get_setting(conn, "dateFormat", "DD.MM.YYYY"),
        description_source: get_setting(conn, "descriptionSource", "enriched"),
        language: get_setting(conn, "language", "en"),
        fuzzy_amount_tolerance: fuzzy_amount_tolerance(conn),
    })
}

#[tauri::command]
pub fn set_settings(state: State<AppState>, settings: AppSettings) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_settings_core(&conn, settings)
}

fn set_settings_core(conn: &Connection, settings: AppSettings) -> Result<(), String> {
    // Clamp to a sane range: 0 disables the fuzzy amount tolerance entirely
    // (exact-amount only), 20 comfortably covers fee/rounding drift.
    let tolerance = settings.fuzzy_amount_tolerance.clamp(0.0, 20.0);
    let tolerance_str = format!("{:.2}", tolerance);
    for (k, v) in [
        ("currency", settings.currency.as_str()),
        ("dateFormat", settings.date_format.as_str()),
        ("descriptionSource", settings.description_source.as_str()),
        ("language", settings.language.as_str()),
        ("fuzzyAmountTolerance", tolerance_str.as_str()),
    ] {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![k, v],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn get_db_path(state: State<AppState>) -> Result<String, String> {
    Ok(state.db_path.to_string_lossy().to_string())
}

// ---------------------------------------------------------------------------
// Backup & export
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn backup_database(state: State<AppState>, dest: String) -> Result<(), String> {
    // Ensure pending writes are flushed to the main file before copying.
    {
        let conn = state.db.lock().map_err(|e| e.to_string())?;
        let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    }
    std::fs::copy(&state.db_path, &dest)
        .map_err(|e| format!("Could not back up the database to '{}': {}", dest, e))?;
    Ok(())
}

/// Replace the live database with a `.db` backup file. Validates the file is a
/// Finance Tracker database, swaps it in, and reopens the connection in place
/// (running migrations/seeds) so the app keeps working without a restart.
#[tauri::command]
pub fn restore_database(state: State<AppState>, src: String) -> Result<(), String> {
    // Reject anything that isn't a readable SQLite database with our schema,
    // before we touch the live file.
    {
        let check = Connection::open(&src)
            .map_err(|e| format!("Could not open '{}': {}", src, e))?;
        check
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get::<_, i64>(0))
            .map_err(|_| {
                "That file is not a Finance Tracker database backup.".to_string()
            })?;
    }

    let mut guard = state.db.lock().map_err(|e| e.to_string())?;
    // Flush pending writes, then drop the live connection (by swapping in a
    // throwaway) so the OS file lock is released before we overwrite the file.
    let _ = guard.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);");
    let placeholder = Connection::open_in_memory().map_err(db_err)?;
    drop(std::mem::replace(&mut *guard, placeholder));

    // Remove stale WAL/SHM sidecars so SQLite doesn't replay the old log onto
    // the restored file.
    for suffix in ["-wal", "-shm"] {
        let sidecar = format!("{}{}", state.db_path.display(), suffix);
        let _ = std::fs::remove_file(&sidecar);
    }

    if let Err(e) = std::fs::copy(&src, &state.db_path) {
        // Copy failed with the live connection already torn down — reopen the
        // existing file so the app isn't left on the in-memory stub.
        if let Ok(conn) = crate::db::init_db(&state.db_path) {
            *guard = conn;
        }
        return Err(format!(
            "Could not restore the database from '{}': {}",
            src, e
        ));
    }

    // Reopen the restored database (idempotent migrations + seeds) and put the
    // live connection back.
    let restored = crate::db::init_db(&state.db_path)
        .map_err(|e| format!("Restored, but could not reopen the database: {}", e))?;
    *guard = restored;
    Ok(())
}

#[tauri::command]
pub fn export_transactions_csv(state: State<AppState>, dest: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    export_transactions_csv_core(&conn, &dest)
}

fn export_transactions_csv_core(conn: &Connection, dest: &str) -> Result<usize, String> {
    let mut stmt = conn
        .prepare(
            "SELECT t.date, t.description, t.amount, t.type, COALESCE(c.name, ''),
                    COALESCE(a.name, t.account_name, ''), COALESCE(t.notes, ''), t.ignored,
                    COALESCE(t.account_id, ''),
                    COALESCE((SELECT group_concat(g.name, ';') FROM transaction_tags tt
                              JOIN tags g ON g.id = tt.tag_id WHERE tt.transaction_id = t.id), '')
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
                  LEFT JOIN accounts a ON a.id = t.account_id
             ORDER BY t.date",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, String>(5)?,
                r.get::<_, String>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, String>(8)?,
                r.get::<_, String>(9)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut wtr = csv::Writer::from_path(dest)
        .map_err(|e| format!("Could not write to '{}': {}", dest, e))?;
    wtr.write_record([
        "Date",
        "Description",
        "Amount",
        "Type",
        "Category",
        "Account",
        "Notes",
        "Ignored",
        "AccountId",
        "Tags",
    ])
    .map_err(db_err)?;
    let count = rows.len();
    for (date, desc, amount, ty, cat, account, notes, ignored, account_id, tags) in rows {
        let amount_str = format!("{:.2}", amount);
        wtr.write_record([
            date.as_str(),
            desc.as_str(),
            amount_str.as_str(),
            ty.as_str(),
            cat.as_str(),
            account.as_str(),
            notes.as_str(),
            if ignored != 0 { "yes" } else { "no" },
            account_id.as_str(),
            tags.as_str(),
        ])
        .map_err(db_err)?;
    }
    wtr.flush().map_err(db_err)?;
    Ok(count)
}

fn categories_json(conn: &Connection) -> Result<String, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.name, c.type, p.name, c.monthly_budget, c.description, c.active,
                    c.counts_as_expense, c.counts_as_income, c.sort_order,
                    c.cost_behavior, c.spending_role, c.is_budgetable
             FROM categories c LEFT JOIN categories p ON p.id = c.parent_id
             ORDER BY c.sort_order, c.name",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(CategoryExport {
                name: r.get(0)?,
                r#type: r.get(1)?,
                parent_name: r.get(2)?,
                monthly_budget: r.get(3)?,
                description: r.get(4)?,
                active: r.get::<_, i64>(5)? != 0,
                counts_as_expense: Some(r.get::<_, i64>(6)? != 0),
                counts_as_income: Some(r.get::<_, i64>(7)? != 0),
                sort_order: Some(r.get(8)?),
                cost_behavior: Some(r.get(9)?),
                spending_role: Some(r.get(10)?),
                is_budgetable: Some(r.get::<_, i64>(11)? != 0),
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())
}

fn rules_json(conn: &Connection) -> Result<String, String> {
    let mut stmt = conn
        .prepare(
            "SELECT r.pattern, r.match_type, c.name, r.priority, r.active, r.note
             FROM categorization_rules r JOIN categories c ON c.id = r.category_id
             ORDER BY r.priority DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(RuleExport {
                pattern: r.get(0)?,
                match_type: r.get(1)?,
                category_name: r.get(2)?,
                priority: r.get(3)?,
                active: r.get::<_, i64>(4)? != 0,
                note: r.get(5)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    serde_json::to_string_pretty(&rows).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn export_categories_json(state: State<AppState>, dest: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    export_categories_json_core(&conn, &dest)
}

fn export_categories_json_core(conn: &Connection, dest: &str) -> Result<(), String> {
    let json = categories_json(conn)?;
    std::fs::write(dest, json).map_err(|e| format!("Could not write '{}': {}", dest, e))
}

#[tauri::command]
pub fn export_rules_json(state: State<AppState>, dest: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    export_rules_json_core(&conn, &dest)
}

fn export_rules_json_core(conn: &Connection, dest: &str) -> Result<(), String> {
    let json = rules_json(conn)?;
    std::fs::write(dest, json).map_err(|e| format!("Could not write '{}': {}", dest, e))
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

fn cat_id_by_name(conn: &Connection, name: &str) -> Option<String> {
    conn.query_row("SELECT id FROM categories WHERE name = ?1", [name], |r| {
        r.get(0)
    })
    .optional()
    .ok()
    .flatten()
}

fn import_categories(conn: &Connection, json: &str) -> Result<ImportJsonSummary, String> {
    let items: Vec<CategoryExport> =
        serde_json::from_str(json).map_err(|e| format!("Invalid categories JSON: {}", e))?;
    let mut imported = 0;
    let mut skipped = 0;
    let now = now_iso();

    // Pass 1: insert categories that don't already exist (by name).
    for c in &items {
        if !VALID_CATEGORY_TYPES.contains(&c.r#type.as_str()) || c.name.trim().is_empty() {
            skipped += 1;
            continue;
        }
        if cat_id_by_name(conn, &c.name).is_some() {
            skipped += 1;
            continue;
        }
        // Derive accounting flags from type when the export didn't include them
        // (older backups), so e.g. an income category still counts as income.
        let (default_expense, default_income) = match c.r#type.as_str() {
            "income" => (false, true),
            "expense" => (true, false),
            _ => (false, false),
        };
        let counts_as_expense = c.counts_as_expense.unwrap_or(default_expense);
        let counts_as_income = c.counts_as_income.unwrap_or(default_income);
        let sort_order = c.sort_order.unwrap_or(1000);
        // Planning metadata, derived from type when the export lacked it.
        let (def_behavior, def_role, def_budgetable) = match c.r#type.as_str() {
            "income" => ("income", "income", false),
            "internal" | "transfer" => ("internal", "internal", false),
            "review" | "ignore" => ("review", "review", false),
            _ => ("variable", "want", true),
        };
        let cost_behavior = c.cost_behavior.clone().unwrap_or_else(|| def_behavior.to_string());
        let spending_role = c.spending_role.clone().unwrap_or_else(|| def_role.to_string());
        let is_budgetable = c.is_budgetable.unwrap_or(def_budgetable);
        conn.execute(
            "INSERT INTO categories (id, name, type, parent_id, monthly_budget, description, active,
                counts_as_expense, counts_as_income, sort_order, cost_behavior, spending_role,
                is_budgetable, created_at, updated_at)
             VALUES (?1, ?2, ?3, NULL, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
            rusqlite::params![
                new_id(), c.name.trim(), c.r#type, c.monthly_budget, c.description, c.active as i64,
                counts_as_expense as i64, counts_as_income as i64, sort_order,
                cost_behavior, spending_role, is_budgetable as i64, now
            ],
        )
        .map_err(db_err)?;
        imported += 1;
    }

    // Pass 2: resolve parents by name (now that all are present).
    for c in &items {
        if let Some(parent) = c.parent_name.as_deref() {
            if let (Some(child_id), Some(parent_id)) =
                (cat_id_by_name(conn, &c.name), cat_id_by_name(conn, parent))
            {
                let _ = conn.execute(
                    "UPDATE categories SET parent_id = ?2 WHERE id = ?1 AND parent_id IS NULL",
                    rusqlite::params![child_id, parent_id],
                );
            }
        }
    }

    Ok(ImportJsonSummary { imported, skipped })
}

fn import_rules(conn: &Connection, json: &str) -> Result<ImportJsonSummary, String> {
    let items: Vec<RuleExport> =
        serde_json::from_str(json).map_err(|e| format!("Invalid rules JSON: {}", e))?;
    let mut imported = 0;
    let mut skipped = 0;
    let now = now_iso();

    for r in &items {
        if !VALID_MATCH_TYPES.contains(&r.match_type.as_str()) || r.pattern.trim().is_empty() {
            skipped += 1;
            continue;
        }
        match cat_id_by_name(conn, &r.category_name) {
            Some(cat_id) => {
                conn.execute(
                    "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
                    rusqlite::params![new_id(), r.pattern.trim(), r.match_type, cat_id, r.priority, r.active as i64, r.note, now],
                )
                .map_err(db_err)?;
                imported += 1;
            }
            None => skipped += 1, // target category not found in this database
        }
    }

    Ok(ImportJsonSummary { imported, skipped })
}

#[tauri::command]
pub fn import_categories_json(
    state: State<AppState>,
    path: String,
) -> Result<ImportJsonSummary, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    import_categories_json_core(&conn, &path)
}

fn import_categories_json_core(conn: &Connection, path: &str) -> Result<ImportJsonSummary, String> {
    let json = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read '{}': {}", path, e))?;
    import_categories(conn, &json)
}

#[tauri::command]
pub fn import_rules_json(
    state: State<AppState>,
    path: String,
) -> Result<ImportJsonSummary, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    import_rules_json_core(&conn, &path)
}

fn import_rules_json_core(conn: &Connection, path: &str) -> Result<ImportJsonSummary, String> {
    let json = std::fs::read_to_string(path)
        .map_err(|e| format!("Could not read '{}': {}", path, e))?;
    import_rules(conn, &json)
}

// ---------------------------------------------------------------------------
// Danger zone
// ---------------------------------------------------------------------------

fn delete_all_transactions_core(conn: &Connection) -> Result<usize, String> {
    let count: usize = conn
        .query_row("SELECT COUNT(*) FROM transactions", [], |r| {
            r.get::<_, i64>(0).map(|n| n as usize)
        })
        .map_err(db_err)?;
    conn.execute_batch("DELETE FROM transactions; DELETE FROM import_batches;")
        .map_err(db_err)?;
    Ok(count)
}

/// Delete all imported transactions and their import-batch records.
#[tauri::command]
pub fn delete_all_transactions(state: State<AppState>) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_all_transactions_core(&conn)
}

fn reset_database_core(conn: &Connection) -> Result<(), String> {
    // Clear plan/budget/close data first: those tables reference categories, so
    // they must go before the categories themselves. Deleting budget_periods
    // cascades to its children (budgets, plan items, closes, actions).
    conn.execute_batch(
        "DELETE FROM transactions;
         DELETE FROM import_batches;
         DELETE FROM paypal_imports;
         DELETE FROM item_categories;
         DELETE FROM planned_payments;
         DELETE FROM budget_periods;
         DELETE FROM financial_goals;
         DELETE FROM upcoming_payments;
         DELETE FROM recurring_payments;
         DELETE FROM categorization_rules;
         DELETE FROM categories;",
    )
    .map_err(db_err)?;
    // Factory reset: bring back the default rules + planning metadata too. Clear
    // the budget-redesign flag too (no category budgets remain to migrate).
    conn.execute(
        "DELETE FROM settings WHERE key IN ('defaultRulesSeeded', 'planningSchemaVersion', 'budgetRedesignMigrated')",
        [],
    )
    .map_err(db_err)?;
    crate::db::seed_default_categories(conn).map_err(db_err)?;
    crate::db::seed_planning_metadata(conn).map_err(db_err)?;
    crate::db::seed_default_settings(conn).map_err(db_err)?;
    crate::db::seed_default_rules(conn).map_err(db_err)?;
    crate::migrations::ensure_default_account(conn).map_err(db_err)?;
    Ok(())
}

/// Wipe ALL data (transactions, rules, categories, imports) and restore the
/// default categories. Equivalent to a fresh database.
#[tauri::command]
pub fn reset_database(state: State<AppState>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    reset_database_core(&conn)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        crate::db::seed_default_settings(&conn).unwrap();
        conn
    }

    fn cat_id(conn: &Connection, name: &str) -> String {
        conn.query_row("SELECT id FROM categories WHERE name=?1", [name], |r| r.get(0))
            .unwrap()
    }

    fn set_setting(conn: &Connection, key: &str, value: &str) {
        conn.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            rusqlite::params![key, value],
        )
        .unwrap();
    }

    #[test]
    fn display_description_sql_switches_on_setting() {
        let conn = fresh_db();
        // Default (no/enriched) → the enriched COALESCE chain (merchant/article).
        let enriched = display_description_sql(&conn);
        assert!(enriched.contains("enriched_description"));
        assert!(enriched.contains("merchant_name"));

        set_setting(&conn, "descriptionSource", "original");
        let original = display_description_sql(&conn);
        assert!(original.contains("original_description"));
        assert!(!original.contains("enriched_description"));

        set_setting(&conn, "descriptionSource", "enriched");
        assert!(display_description_sql(&conn).contains("paypal_article_name"));
    }

    #[test]
    fn get_setting_falls_back_to_default_when_absent() {
        let conn = fresh_db();
        assert_eq!(get_setting(&conn, "descriptionSource", "enriched"), "enriched");
        assert_eq!(get_setting(&conn, "language", "en"), "en");
        set_setting(&conn, "language", "de");
        assert_eq!(get_setting(&conn, "language", "en"), "de");
    }

    #[test]
    fn categories_export_import_roundtrip_skips_existing() {
        let conn = fresh_db();
        let json = categories_json(&conn).unwrap();
        // Re-importing the same set into the same db skips all (names exist).
        let summary = import_categories(&conn, &json).unwrap();
        assert_eq!(summary.imported, 0);
        assert!(summary.skipped >= 26);

        // Importing one new category adds it.
        let new_json = r#"[{"name":"Travel","type":"expense","parentName":null,"monthlyBudget":null,"description":null,"active":true}]"#;
        let s2 = import_categories(&conn, new_json).unwrap();
        assert_eq!(s2.imported, 1);
        assert!(cat_id_by_name(&conn, "Travel").is_some());
    }

    #[test]
    fn category_import_derives_flags_and_accepts_internal_review() {
        let conn = fresh_db();
        // Old-style export (no flags): income must still count as income;
        // internal/review types must be accepted, not skipped.
        let json = r#"[
            {"name":"Side Gig","type":"income","parentName":null,"monthlyBudget":null,"description":null,"active":true},
            {"name":"Brokerage","type":"internal","parentName":null,"monthlyBudget":null,"description":null,"active":true},
            {"name":"To Sort","type":"review","parentName":null,"monthlyBudget":null,"description":null,"active":true}
        ]"#;
        let s = import_categories(&conn, json).unwrap();
        assert_eq!(s.imported, 3);

        let (ce, ci): (i64, i64) = conn
            .query_row(
                "SELECT counts_as_expense, counts_as_income FROM categories WHERE name='Side Gig'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((ce, ci), (0, 1));

        // Round-trip preserves an explicit override (review category that counts
        // as an expense, like One-Time Expense).
        let exported = categories_json(&conn).unwrap();
        assert!(exported.contains("countsAsExpense"));
        assert!(exported.contains("sortOrder"));
    }

    #[test]
    fn rules_export_import_roundtrip() {
        let conn = fresh_db();
        let groceries = cat_id(&conn, "Groceries");
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES (?1,'REWE','contains',?2,100,1,NULL,?3,?3)",
            rusqlite::params![new_id(), groceries, now],
        )
        .unwrap();

        let json = rules_json(&conn).unwrap();
        // Importing into a fresh db resolves the category by name.
        let conn2 = fresh_db();
        let summary = import_rules(&conn2, &json).unwrap();
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.skipped, 0);

        // A rule referencing an unknown category is skipped.
        let bad = r#"[{"pattern":"X","matchType":"contains","categoryName":"DoesNotExist","priority":100,"active":true,"note":null}]"#;
        let s2 = import_rules(&conn2, bad).unwrap();
        assert_eq!(s2.imported, 0);
        assert_eq!(s2.skipped, 1);
    }

    #[test]
    fn delete_all_transactions_clears_rows() {
        let conn = fresh_db();
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1,'2026-06-01','X',-10,'expense',NULL,NULL,NULL,?2,NULL,0,?3,?3)",
            rusqlite::params![new_id(), new_id(), now],
        )
        .unwrap();
        let deleted = delete_all_transactions_core(&conn).unwrap();
        assert_eq!(deleted, 1);
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn delete_and_reset_succeed_with_correction_history() {
        // Regression: category_corrections.transaction_id used to lack ON DELETE
        // CASCADE, so wiping transactions failed with a FOREIGN KEY error once any
        // manual correction existed. Enforce FKs (off by default in tests) to prove
        // the cascade now removes the dependent correction rows.
        let conn = fresh_db();
        conn.pragma_update(None, "foreign_keys", "ON").unwrap();
        let now = now_iso();
        let tx_id = new_id();
        let groceries = cat_id(&conn, "Groceries");
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1,'2026-06-01','X',-10,'expense',?2,NULL,NULL,?3,NULL,0,?4,?4)",
            rusqlite::params![tx_id, groceries, new_id(), now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO category_corrections (id, transaction_id, previous_category_id, new_category_id, previous_prediction_source, created_learned_rule_id, created_at)
             VALUES (?1,?2,NULL,?3,'rule',NULL,?4)",
            rusqlite::params![new_id(), tx_id, groceries, now],
        )
        .unwrap();

        // delete-all cascades the correction away.
        delete_all_transactions_core(&conn).unwrap();
        let corrections: i64 = conn
            .query_row("SELECT COUNT(*) FROM category_corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(corrections, 0, "correction rows should cascade with their transaction");

        // And a full reset works with correction history + FKs on, too.
        let tx2 = new_id();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1,'2026-06-02','Y',-5,'expense',?2,NULL,NULL,?3,NULL,0,?4,?4)",
            rusqlite::params![tx2, groceries, new_id(), now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO category_corrections (id, transaction_id, previous_category_id, new_category_id, previous_prediction_source, created_learned_rule_id, created_at)
             VALUES (?1,?2,NULL,?3,'rule',NULL,?4)",
            rusqlite::params![new_id(), tx2, groceries, now],
        )
        .unwrap();
        reset_database_core(&conn).unwrap();
        let txs: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(txs, 0);
    }

    fn temp_path(name: &str) -> std::path::PathBuf {
        let mut p = std::env::temp_dir();
        p.push(format!("ft_test_{}_{}", new_id(), name));
        p
    }

    #[test]
    fn get_and_set_settings_roundtrip() {
        let conn = fresh_db();
        // Defaults when nothing custom is stored.
        let defaults = get_settings_core(&conn).unwrap();
        assert_eq!(defaults.currency, "EUR");
        assert_eq!(defaults.language, "en");
        assert_eq!(defaults.fuzzy_amount_tolerance, 1.00);

        set_settings_core(
            &conn,
            AppSettings {
                currency: "USD".into(),
                date_format: "YYYY-MM-DD".into(),
                description_source: "original".into(),
                language: "de".into(),
                fuzzy_amount_tolerance: 2.50,
            },
        )
        .unwrap();
        let got = get_settings_core(&conn).unwrap();
        assert_eq!(got.currency, "USD");
        assert_eq!(got.date_format, "YYYY-MM-DD");
        assert_eq!(got.description_source, "original");
        assert_eq!(got.language, "de");
        assert_eq!(got.fuzzy_amount_tolerance, 2.50);

        // Out-of-range values are clamped rather than stored verbatim.
        set_settings_core(
            &conn,
            AppSettings {
                currency: "EUR".into(),
                date_format: "DD.MM.YYYY".into(),
                description_source: "enriched".into(),
                language: "en".into(),
                fuzzy_amount_tolerance: -5.0,
            },
        )
        .unwrap();
        assert_eq!(get_settings_core(&conn).unwrap().fuzzy_amount_tolerance, 0.0);
    }

    #[test]
    fn export_transactions_csv_writes_rows() {
        let conn = fresh_db();
        let groceries = cat_id(&conn, "Groceries");
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1,'2026-06-01','REWE',-12.5,'expense',?2,'Giro',NULL,?3,'lunch',0,?4,?4)",
            rusqlite::params![new_id(), groceries, new_id(), now],
        )
        .unwrap();

        let dest = temp_path("tx.csv");
        let n = export_transactions_csv_core(&conn, dest.to_str().unwrap()).unwrap();
        assert_eq!(n, 1);
        let body = std::fs::read_to_string(&dest).unwrap();
        assert!(body.contains("Date,Description,Amount"));
        assert!(body.contains("REWE"));
        assert!(body.contains("-12.50"));
        assert!(body.contains("Groceries"));
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn export_then_import_categories_via_files() {
        let conn = fresh_db();
        let dest = temp_path("cats.json");
        export_categories_json_core(&conn, dest.to_str().unwrap()).unwrap();
        assert!(dest.exists());

        // Import the exported file into a fresh db.
        let conn2 = fresh_db();
        // fresh db already has the defaults, so re-import skips them all.
        let summary = import_categories_json_core(&conn2, dest.to_str().unwrap()).unwrap();
        assert_eq!(summary.imported, 0);
        assert!(summary.skipped > 0);

        // Reading a non-existent path errors.
        assert!(import_categories_json_core(&conn2, "Z:/nope/missing.json").is_err());
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn export_then_import_rules_via_files() {
        let conn = fresh_db();
        let groceries = cat_id(&conn, "Groceries");
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES (?1,'REWE','contains',?2,100,1,NULL,?3,?3)",
            rusqlite::params![new_id(), groceries, now],
        )
        .unwrap();
        let dest = temp_path("rules.json");
        export_rules_json_core(&conn, dest.to_str().unwrap()).unwrap();

        let conn2 = fresh_db();
        let summary = import_rules_json_core(&conn2, dest.to_str().unwrap()).unwrap();
        assert_eq!(summary.imported, 1);
        assert!(import_rules_json_core(&conn2, "Z:/nope/missing.json").is_err());
        let _ = std::fs::remove_file(&dest);
    }

    #[test]
    fn reset_restores_defaults() {
        let conn = fresh_db();
        let now = now_iso();
        conn.execute("DELETE FROM categories", []).unwrap();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1,'2026-06-01','X',-10,'expense',NULL,NULL,NULL,?2,NULL,0,?3,?3)",
            rusqlite::params![new_id(), new_id(), now],
        )
        .unwrap();

        reset_database_core(&conn).unwrap();
        let cats: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))
            .unwrap();
        let txs: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(cats, 65);
        assert_eq!(txs, 0);
    }
}
