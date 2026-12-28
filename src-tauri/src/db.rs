//! SQLite setup: connection, schema migrations, and default data seeding.
//!
//! Base tables are created in `run_migrations`; Part II (Phase 10) layers
//! additive column/table migrations on top via `run_additive_migrations`,
//! so existing databases upgrade in place without losing data.

use chrono::Utc;
use rusqlite::Connection;
use std::path::Path;
use uuid::Uuid;

/// Current ISO-8601 / RFC3339 timestamp string used for created_at / updated_at.
pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

/// Generate a new transaction/category/rule id.
pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

/// Format any error as the user-facing "Database error: …" string returned by
/// commands. Single definition shared by every module (was duplicated per file).
pub fn db_err<E: std::fmt::Display>(e: E) -> String {
    format!("Database error: {}", e)
}

/// Open (creating if needed) the SQLite database at `path`, enable foreign
/// keys, run migrations, and seed default data on first run.
pub fn init_db(path: &Path) -> rusqlite::Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // Upgrading an existing database: write a validated safety copy FIRST.
    if let Err(msg) = crate::migrations::backup_before_upgrade(&conn, path) {
        return Err(rusqlite::Error::InvalidParameterName(format!(
            "Pre-migration backup failed, database left untouched: {msg}"
        )));
    }
    run_migrations(&conn)?;
    crate::migrations::ensure_default_account(&conn)?;
    seed_default_categories(&conn)?;
    seed_planning_metadata(&conn)?;
    seed_default_settings(&conn)?;
    seed_default_rules(&conn)?;
    reassign_parent_category_transactions(&conn)?;
    migrate_category_budgets_to_envelopes(&conn)?;
    Ok(conn)
}

/// One-time migration (budget redesign §21): turn each existing per-category
/// budget into a flexible envelope linked to that category, preserving the
/// planned amount. Gated by the `budgetRedesignMigrated` setting so it runs
/// once; never deletes the old `category_budgets` rows, so nothing is lost.
pub(crate) fn migrate_category_budgets_to_envelopes(conn: &Connection) -> rusqlite::Result<()> {
    let done: i64 = conn.query_row(
        "SELECT COUNT(*) FROM settings WHERE key = 'budgetRedesignMigrated'",
        [],
        |r| r.get(0),
    )?;
    if done > 0 {
        return Ok(());
    }

    let now = now_iso();
    // Each category budget → one envelope (named after the category) + a link.
    let mut stmt = conn.prepare(
        "SELECT cb.budget_period_id, cb.category_id, cb.amount,
                COALESCE(c.name, cb.category_id), COALESCE(c.sort_order, 0)
         FROM category_budgets cb
         LEFT JOIN categories c ON c.id = cb.category_id",
    )?;
    let rows: Vec<(String, String, f64, String, i64)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for (period_id, category_id, amount, name, sort_order) in rows {
        let envelope_id = new_id();
        conn.execute(
            "INSERT INTO flexible_envelopes
                (id, budget_period_id, name, planned_amount, sort_order, is_buffer, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 0, NULL, ?6, ?6)",
            rusqlite::params![envelope_id, period_id, name, amount, sort_order, now],
        )?;
        conn.execute(
            "INSERT OR IGNORE INTO flexible_envelope_categories
                (id, flexible_envelope_id, category_id, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![new_id(), envelope_id, category_id, now],
        )?;
    }

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('budgetRedesignMigrated', '1')",
        [],
    )?;
    Ok(())
}

/// True if `id` is a parent category (some other category has it as parent).
/// Parent categories are organizational only — they can't be assigned to a
/// transaction.
pub(crate) fn category_has_children(conn: &Connection, id: &str) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM categories WHERE parent_id = ?1)",
        [id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n != 0)
}

/// Move any transaction currently assigned to a *parent* category to `unknown`
/// and flag it for review. Parent categories are not assignable, so this keeps
/// the invariant whenever categories or imports change. Idempotent.
pub(crate) fn reassign_parent_category_transactions(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE transactions
         SET category_id = 'unknown', predicted_category_id = NULL, prediction_source = 'unknown',
             prediction_confidence = 0, needs_review = 1, is_user_confirmed = 0, updated_at = ?1
         WHERE category_id IN (SELECT DISTINCT parent_id FROM categories WHERE parent_id IS NOT NULL)",
        [now_iso()],
    )?;
    Ok(())
}

/// Create tables if they do not yet exist.
pub(crate) fn run_migrations(conn: &Connection) -> rusqlite::Result<()> {
    crate::scope::register(conn)?;
    run_legacy_structure(conn)?;
    crate::migrations::apply(conn)
}

/// The idempotent pre-versioning structure (base tables + additive columns).
/// Databases that only ever ran this are adopted as schema v1 by `migrations::apply`.
pub(crate) fn run_legacy_structure(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS categories (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE,
            type TEXT NOT NULL,
            parent_id TEXT,
            monthly_budget REAL,
            description TEXT,
            active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (parent_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS categorization_rules (
            id TEXT PRIMARY KEY,
            pattern TEXT NOT NULL,
            match_type TEXT NOT NULL,
            category_id TEXT NOT NULL,
            priority INTEGER NOT NULL DEFAULT 100,
            active INTEGER NOT NULL DEFAULT 1,
            note TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS transactions (
            id TEXT PRIMARY KEY,
            date TEXT NOT NULL,
            description TEXT NOT NULL,
            amount REAL NOT NULL,
            type TEXT NOT NULL,
            category_id TEXT,
            account_name TEXT,
            source_file TEXT,
            source_row_hash TEXT NOT NULL UNIQUE,
            notes TEXT,
            ignored INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        CREATE INDEX IF NOT EXISTS idx_transactions_date ON transactions(date);
        CREATE INDEX IF NOT EXISTS idx_transactions_category ON transactions(category_id);

        CREATE TABLE IF NOT EXISTS import_batches (
            id TEXT PRIMARY KEY,
            file_name TEXT NOT NULL,
            imported_at TEXT NOT NULL,
            rows_total INTEGER NOT NULL,
            rows_imported INTEGER NOT NULL,
            rows_duplicate INTEGER NOT NULL,
            rows_invalid INTEGER NOT NULL
        );

        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- Part II (Phase 10): correction history and ML training-run log.
        CREATE TABLE IF NOT EXISTS category_corrections (
            id TEXT PRIMARY KEY,
            transaction_id TEXT NOT NULL,
            previous_category_id TEXT,
            new_category_id TEXT NOT NULL,
            previous_prediction_source TEXT,
            created_learned_rule_id TEXT,
            created_at TEXT NOT NULL,
            FOREIGN KEY (transaction_id) REFERENCES transactions(id) ON DELETE CASCADE,
            FOREIGN KEY (new_category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS ml_model_runs (
            id TEXT PRIMARY KEY,
            trained_at TEXT NOT NULL,
            training_example_count INTEGER NOT NULL,
            category_count INTEGER NOT NULL,
            validation_accuracy REAL,
            model_path TEXT,
            notes TEXT
        );

        -- Planning upgrade (Phase 2): monthly budget periods + per-category budgets.
        CREATE TABLE IF NOT EXISTS budget_periods (
            id TEXT PRIMARY KEY,
            year INTEGER NOT NULL,
            month INTEGER NOT NULL,
            name TEXT NOT NULL,
            expected_income REAL NOT NULL DEFAULT 0,
            planned_savings REAL NOT NULL DEFAULT 0,
            next_income_date TEXT,
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(year, month)
        );

        -- Planning Phase 6: accounts (manual balances) for safe-to-spend.
        CREATE TABLE IF NOT EXISTS accounts (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            type TEXT NOT NULL,
            currency TEXT NOT NULL DEFAULT 'EUR',
            opening_balance REAL NOT NULL DEFAULT 0,
            current_balance REAL NOT NULL DEFAULT 0,
            include_in_safe_to_spend INTEGER NOT NULL DEFAULT 1,
            is_archived INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS category_budgets (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL,
            category_id TEXT NOT NULL,
            amount REAL NOT NULL,
            rollover_enabled INTEGER NOT NULL DEFAULT 0,
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE(budget_period_id, category_id),
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        -- Planning Phase 5: recurring payments (detected/confirmed) + upcoming obligations.
        CREATE TABLE IF NOT EXISTS recurring_payments (
            id TEXT PRIMARY KEY,
            merchant_name TEXT NOT NULL,
            normalized_description TEXT NOT NULL UNIQUE,
            category_id TEXT,
            average_amount REAL NOT NULL,
            frequency TEXT NOT NULL,
            next_expected_date TEXT,
            status TEXT NOT NULL DEFAULT 'candidate',
            include_in_planning INTEGER NOT NULL DEFAULT 1,
            first_seen_date TEXT,
            last_seen_date TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS upcoming_payments (
            id TEXT PRIMARY KEY,
            recurring_payment_id TEXT,
            name TEXT NOT NULL,
            category_id TEXT,
            expected_amount REAL NOT NULL,
            expected_date TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'planned',
            account_id TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (recurring_payment_id) REFERENCES recurring_payments(id) ON DELETE CASCADE,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        -- Planning Phase 8: monthly close snapshots + next-month actions.
        CREATE TABLE IF NOT EXISTS monthly_closes (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL UNIQUE,
            income_total REAL NOT NULL,
            expense_total REAL NOT NULL,
            fixed_cost_total REAL NOT NULL,
            variable_spending_total REAL NOT NULL,
            savings_rate REAL,
            leftover_amount REAL,
            review_transaction_count INTEGER NOT NULL,
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS planning_actions (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL,
            title TEXT NOT NULL,
            status TEXT NOT NULL DEFAULT 'open',
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE
        );

        -- Budget redesign: top-down monthly plan items hanging off a
        -- budget_period (= the "monthly plan"). Fixed commitments and planned
        -- savings are subtracted from expected income to derive flexible money;
        -- flexible envelopes are soft targets within the flexible money.
        CREATE TABLE IF NOT EXISTS fixed_commitments (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL,
            name TEXT NOT NULL,
            linked_category_id TEXT,
            planned_amount REAL NOT NULL,
            due_day INTEGER,
            frequency TEXT NOT NULL DEFAULT 'monthly',
            is_active INTEGER NOT NULL DEFAULT 1,
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE,
            FOREIGN KEY (linked_category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS savings_allocations (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL,
            name TEXT NOT NULL,
            linked_goal_id TEXT,
            linked_category_id TEXT,
            planned_amount REAL NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE,
            FOREIGN KEY (linked_goal_id) REFERENCES financial_goals(id),
            FOREIGN KEY (linked_category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS flexible_envelopes (
            id TEXT PRIMARY KEY,
            budget_period_id TEXT NOT NULL,
            name TEXT NOT NULL,
            planned_amount REAL NOT NULL,
            sort_order INTEGER NOT NULL DEFAULT 0,
            is_buffer INTEGER NOT NULL DEFAULT 0,
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (budget_period_id) REFERENCES budget_periods(id) ON DELETE CASCADE
        );

        CREATE TABLE IF NOT EXISTS flexible_envelope_categories (
            id TEXT PRIMARY KEY,
            flexible_envelope_id TEXT NOT NULL,
            category_id TEXT NOT NULL,
            created_at TEXT NOT NULL,
            UNIQUE(flexible_envelope_id, category_id),
            FOREIGN KEY (flexible_envelope_id) REFERENCES flexible_envelopes(id) ON DELETE CASCADE,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        -- Planning Phase 7: savings / investment / debt / emergency-fund goals.
        CREATE TABLE IF NOT EXISTS financial_goals (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            goal_type TEXT NOT NULL,
            target_amount REAL NOT NULL,
            current_amount REAL NOT NULL DEFAULT 0,
            monthly_contribution REAL NOT NULL DEFAULT 0,
            linked_category_id TEXT,
            target_date TEXT,
            is_active INTEGER NOT NULL DEFAULT 1,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (linked_category_id) REFERENCES categories(id)
        );

        -- Planned (irregular) payments upgrade: known future expenses that
        -- aren't normal monthly costs (yearly insurance, car tax, etc.). Not
        -- tied to a budget_period — recurrence is computed from due_date.
        CREATE TABLE IF NOT EXISTS planned_payments (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            category_id TEXT,
            planned_amount REAL NOT NULL,
            due_date TEXT NOT NULL,
            frequency TEXT NOT NULL DEFAULT 'once',
            payment_type TEXT NOT NULL DEFAULT 'irregular',
            include_in_planning INTEGER NOT NULL DEFAULT 1,
            status TEXT NOT NULL DEFAULT 'planned',
            notes TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (category_id) REFERENCES categories(id)
        );

        CREATE TABLE IF NOT EXISTS planned_payment_matches (
            id TEXT PRIMARY KEY,
            planned_payment_id TEXT NOT NULL,
            transaction_id TEXT NOT NULL,
            match_confidence REAL NOT NULL DEFAULT 1.0,
            match_source TEXT NOT NULL DEFAULT 'manual',
            created_at TEXT NOT NULL,
            UNIQUE(planned_payment_id, transaction_id),
            FOREIGN KEY (planned_payment_id) REFERENCES planned_payments(id) ON DELETE CASCADE,
            FOREIGN KEY (transaction_id) REFERENCES transactions(id) ON DELETE CASCADE
        );

        -- PayPal CSV enrichment: a session and its parsed rows. PayPal rows are
        -- matched to existing PAYPAL bank transactions to enrich them, never to
        -- create new spending transactions.
        CREATE TABLE IF NOT EXISTS paypal_imports (
            id TEXT PRIMARY KEY,
            filename TEXT NOT NULL,
            imported_at TEXT NOT NULL,
            row_count INTEGER NOT NULL DEFAULT 0,
            matched_count INTEGER NOT NULL DEFAULT 0,
            candidate_count INTEGER NOT NULL DEFAULT 0,
            unmatched_count INTEGER NOT NULL DEFAULT 0,
            ambiguous_count INTEGER NOT NULL DEFAULT 0,
            notes TEXT
        );

        CREATE TABLE IF NOT EXISTS paypal_import_rows (
            id TEXT PRIMARY KEY,
            import_id TEXT NOT NULL,
            paypal_transaction_id TEXT,
            paypal_date TEXT NOT NULL,
            paypal_name TEXT,
            paypal_type TEXT,
            paypal_status TEXT,
            paypal_currency TEXT,
            paypal_gross_amount REAL NOT NULL,
            paypal_fee_amount REAL,
            paypal_net_amount REAL,
            paypal_description TEXT,
            paypal_raw_row_json TEXT NOT NULL,
            matched_transaction_id TEXT,
            match_status TEXT NOT NULL DEFAULT 'unmatched',
            match_confidence REAL NOT NULL DEFAULT 0.0,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            FOREIGN KEY (import_id) REFERENCES paypal_imports(id) ON DELETE CASCADE
        );
        "#,
    )?;
    run_additive_migrations(conn)?;
    Ok(())
}

/// Return true if `column` exists on `table`.
fn column_exists(conn: &Connection, table: &str, column: &str) -> rusqlite::Result<bool> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let found = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<Vec<String>>>()?
        .iter()
        .any(|name| name == column);
    Ok(found)
}

/// Add a column only if it is not already present (idempotent upgrade).
/// `definition` is the full column spec, e.g. `"merchant_name TEXT"`.
pub(crate) fn add_column_if_missing(
    conn: &Connection,
    table: &str,
    column: &str,
    definition: &str,
) -> rusqlite::Result<()> {
    if !column_exists(conn, table, column)? {
        conn.execute_batch(&format!("ALTER TABLE {table} ADD COLUMN {definition};"))?;
    }
    Ok(())
}

/// Phase 10 additive migrations: extend existing tables with the hybrid-
/// categorization fields (section 32.3 / 34) without recreating them. Maps the
/// update's model onto Part I's columns: `category_id` stays as the assigned
/// category, `type` stays as the direction, `source_row_hash` stays as the hash.
fn run_additive_migrations(conn: &Connection) -> rusqlite::Result<()> {
    // transactions: prediction metadata + review/confirmation flags.
    add_column_if_missing(conn, "transactions", "normalized_description", "normalized_description TEXT")?;
    add_column_if_missing(conn, "transactions", "merchant_name", "merchant_name TEXT")?;
    add_column_if_missing(conn, "transactions", "predicted_category_id", "predicted_category_id TEXT")?;
    add_column_if_missing(conn, "transactions", "prediction_source", "prediction_source TEXT NOT NULL DEFAULT 'unknown'")?;
    add_column_if_missing(conn, "transactions", "prediction_confidence", "prediction_confidence REAL NOT NULL DEFAULT 0.0")?;
    add_column_if_missing(conn, "transactions", "needs_review", "needs_review INTEGER NOT NULL DEFAULT 1")?;
    add_column_if_missing(conn, "transactions", "is_user_confirmed", "is_user_confirmed INTEGER NOT NULL DEFAULT 0")?;

    // PayPal CSV enrichment fields. `original_description` keeps the untouched
    // bank text; `enriched_description`/`merchant_name` improve categorization.
    add_column_if_missing(conn, "transactions", "original_description", "original_description TEXT")?;
    add_column_if_missing(conn, "transactions", "enriched_description", "enriched_description TEXT")?;
    add_column_if_missing(conn, "transactions", "external_source", "external_source TEXT")?;
    add_column_if_missing(conn, "transactions", "external_transaction_id", "external_transaction_id TEXT")?;
    add_column_if_missing(conn, "transactions", "enrichment_status", "enrichment_status TEXT NOT NULL DEFAULT 'none'")?;
    add_column_if_missing(conn, "transactions", "enrichment_confidence", "enrichment_confidence REAL NOT NULL DEFAULT 0.0")?;
    // PayPal matching-rules update (§12): keep each enrichment field separately so
    // categorization can prefer article > merchant > extracted-bank-merchant, and
    // the transaction keeps a readable audit trail of why it was matched.
    add_column_if_missing(conn, "transactions", "paypal_article_name", "paypal_article_name TEXT")?;
    add_column_if_missing(conn, "transactions", "extracted_bank_merchant", "extracted_bank_merchant TEXT")?;
    add_column_if_missing(conn, "transactions", "paypal_related_transaction_id", "paypal_related_transaction_id TEXT")?;
    add_column_if_missing(conn, "transactions", "enrichment_reason", "enrichment_reason TEXT")?;
    // Seed original_description from the current description where unset.
    conn.execute(
        "UPDATE transactions SET original_description = description WHERE original_description IS NULL",
        [],
    )?;

    // PayPal import summary: count of technical rows dropped before matching
    // (finance_tracker_paypal_matching_rules_update.md §1/§15).
    add_column_if_missing(conn, "paypal_imports", "ignored_count", "ignored_count INTEGER NOT NULL DEFAULT 0")?;
    // PayPal row audit fields so a later Confirm can re-apply full enrichment
    // (§4/§12): the conversion-row link and the human-readable match reason.
    add_column_if_missing(conn, "paypal_import_rows", "paypal_related_transaction_id", "paypal_related_transaction_id TEXT")?;
    add_column_if_missing(conn, "paypal_import_rows", "match_reason", "match_reason TEXT")?;
    // Ground-truth update §9/§12: how the row was matched — "bank_reference"
    // (deterministic Bankreferenz), "fuzzy" (fallback), "manual", or "none".
    add_column_if_missing(conn, "paypal_import_rows", "match_source", "match_source TEXT NOT NULL DEFAULT 'none'")?;

    // categorization_rules: normalized pattern + confidence + provenance.
    add_column_if_missing(conn, "categorization_rules", "normalized_pattern", "normalized_pattern TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(conn, "categorization_rules", "confidence", "confidence REAL NOT NULL DEFAULT 0.9")?;
    add_column_if_missing(conn, "categorization_rules", "source", "source TEXT NOT NULL DEFAULT 'static'")?;

    // categories: theme color token.
    add_column_if_missing(conn, "categories", "color_token", "color_token TEXT")?;

    // Category-system fields (finance_tracker_category_system.md): explicit
    // income/expense accounting flags + display ordering. `is_archived` reuses
    // the existing `active` column (is_archived == !active).
    add_column_if_missing(conn, "categories", "counts_as_expense", "counts_as_expense INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "categories", "counts_as_income", "counts_as_income INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(conn, "categories", "sort_order", "sort_order INTEGER NOT NULL DEFAULT 1000")?;

    // Planning metadata (finance_tracker_planning_budget_upgrade.md §3).
    // cost_behavior: fixed|variable|irregular|internal|income|review
    // spending_role: need|want|goal|internal|income|review
    add_column_if_missing(conn, "categories", "cost_behavior", "cost_behavior TEXT NOT NULL DEFAULT 'variable'")?;
    add_column_if_missing(conn, "categories", "spending_role", "spending_role TEXT NOT NULL DEFAULT 'want'")?;
    add_column_if_missing(conn, "categories", "is_budgetable", "is_budgetable INTEGER NOT NULL DEFAULT 1")?;

    // budget_periods predates next_income_date (Phase 6) on some installs.
    add_column_if_missing(conn, "budget_periods", "next_income_date", "next_income_date TEXT")?;
    // Budget redesign: free-text monthly-close notes, kept on the period so they
    // survive even when the month isn't formally closed.
    add_column_if_missing(conn, "budget_periods", "close_notes", "close_notes TEXT")?;

    // Recurring payments: user-given display name. When set (name_customized=1),
    // re-detection preserves it instead of overwriting with the auto-derived name.
    add_column_if_missing(conn, "recurring_payments", "name_customized", "name_customized INTEGER NOT NULL DEFAULT 0")?;

    conn.execute_batch(
        "CREATE INDEX IF NOT EXISTS idx_transactions_needs_review ON transactions(needs_review);",
    )?;
    backfill_category_accounting_flags(conn)?;
    migrate_category_corrections_cascade(conn)?;
    Ok(())
}

/// Rebuild `category_corrections` so its `transaction_id` FK cascades on delete.
/// The original schema had a plain reference with no `ON DELETE` action, so once
/// any correction history existed, deleting a transaction — or wiping all
/// transactions / resetting the database — failed with "FOREIGN KEY constraint
/// failed". Idempotent: only rebuilds when the cascade is still missing.
fn migrate_category_corrections_cascade(conn: &Connection) -> rusqlite::Result<()> {
    // foreign_key_list columns: id, seq, table, from, to, on_update, on_delete, match.
    // Collect into an owned Vec inside its own scope so the prepared statement is
    // dropped before we DROP/RENAME the table below.
    let mut fks: Vec<(String, String)> = Vec::new();
    {
        let mut stmt = conn.prepare("PRAGMA foreign_key_list(category_corrections)")?;
        let mut rows = stmt.query_map([], |r| Ok((r.get::<_, String>(2)?, r.get::<_, String>(6)?)))?;
        while let Some(row) = rows.next() {
            fks.push(row?);
        }
    }
    let cascades = fks
        .iter()
        .any(|(table, on_delete)| table == "transactions" && on_delete == "CASCADE");
    if cascades {
        return Ok(());
    }
    let fk_was_on: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    conn.execute_batch(
        "CREATE TABLE category_corrections_new (
            id TEXT PRIMARY KEY,
            transaction_id TEXT NOT NULL,
            previous_category_id TEXT,
            new_category_id TEXT NOT NULL,
            previous_prediction_source TEXT,
            created_learned_rule_id TEXT,
            created_at TEXT NOT NULL,
            FOREIGN KEY (transaction_id) REFERENCES transactions(id) ON DELETE CASCADE,
            FOREIGN KEY (new_category_id) REFERENCES categories(id)
        );
        INSERT INTO category_corrections_new
            SELECT id, transaction_id, previous_category_id, new_category_id,
                   previous_prediction_source, created_learned_rule_id, created_at
            FROM category_corrections;
        DROP TABLE category_corrections;
        ALTER TABLE category_corrections_new RENAME TO category_corrections;",
    )?;
    if fk_was_on != 0 {
        conn.pragma_update(None, "foreign_keys", "ON")?;
    }
    Ok(())
}

/// One-time back-fill of the accounting flags for rows that predate them.
/// Only touches rows still at the column default (both flags 0): infers
/// `counts_as_income` for income-type and `counts_as_expense` for expense-type
/// categories, leaving transfer/ignore/internal/review at 0. Rows the user
/// later customizes are not revisited because at least one flag will be set or
/// the type will have moved them out of the default.
fn backfill_category_accounting_flags(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE categories SET counts_as_income = 1
         WHERE type = 'income' AND counts_as_income = 0 AND counts_as_expense = 0",
        [],
    )?;
    conn.execute(
        "UPDATE categories SET counts_as_expense = 1
         WHERE type = 'expense' AND counts_as_income = 0 AND counts_as_expense = 0",
        [],
    )?;
    Ok(())
}

/// A default category, with a stable snake_case id and a two-level hierarchy.
struct SeedCat {
    id: &'static str,
    name: &'static str,
    parent_id: Option<&'static str>,
    /// income | expense | internal | review
    ty: &'static str,
    sort_order: i64,
}

const fn seed(
    id: &'static str,
    name: &'static str,
    parent_id: Option<&'static str>,
    ty: &'static str,
    sort_order: i64,
) -> SeedCat {
    SeedCat { id, name, parent_id, ty, sort_order }
}

/// The default category system (finance_tracker_category_system.md). Stable
/// snake_case ids, exactly two levels (parents have `parent_id == None`).
/// Listed parent-before-children, in `sort_order`. Accounting flags are derived
/// from `ty`: income → counts_as_income, expense → counts_as_expense, and
/// internal/review count as neither (so transfers and review categories never
/// distort spending charts).
const SPEC_CATEGORIES: &[SeedCat] = &[
    // 1. Income
    seed("income", "Income", None, "income", 10),
    seed("salary", "Salary", Some("income"), "income", 11),
    seed("refunds", "Refunds", Some("income"), "income", 12),
    seed("gifts", "Gifts", Some("income"), "income", 13),
    seed("other_income", "Other Income", Some("income"), "income", 14),
    // 2. Housing
    seed("housing", "Housing", None, "expense", 20),
    seed("rent", "Rent", Some("housing"), "expense", 21),
    seed("electricity", "Electricity", Some("housing"), "expense", 22),
    seed("heating", "Heating", Some("housing"), "expense", 23),
    seed("internet", "Internet", Some("housing"), "expense", 24),
    seed("household_fees", "Household Fees", Some("housing"), "expense", 25),
    // 3. Insurance & Contracts
    seed("insurance_contracts", "Insurance & Contracts", None, "expense", 30),
    seed("insurance", "Insurance", Some("insurance_contracts"), "expense", 31),
    seed("phone_contract", "Phone Contract", Some("insurance_contracts"), "expense", 32),
    seed("subscriptions", "Subscriptions", Some("insurance_contracts"), "expense", 33),
    seed("banking_fees", "Banking Fees", Some("insurance_contracts"), "expense", 34),
    // 4. Food & Groceries
    seed("food_groceries", "Food & Groceries", None, "expense", 40),
    seed("groceries", "Groceries", Some("food_groceries"), "expense", 41),
    seed("eating_out", "Eating Out", Some("food_groceries"), "expense", 42),
    seed("delivery", "Delivery", Some("food_groceries"), "expense", 43),
    seed("coffee_snacks", "Coffee / Snacks", Some("food_groceries"), "expense", 44),
    // 5. Transport
    seed("transport", "Transport", None, "expense", 50),
    seed("public_transport", "Public Transport", Some("transport"), "expense", 51),
    seed("fuel", "Fuel", Some("transport"), "expense", 52),
    seed("parking", "Parking", Some("transport"), "expense", 53),
    seed("car_maintenance", "Car Maintenance", Some("transport"), "expense", 54),
    seed("taxi_rideshare", "Taxi / Rideshare", Some("transport"), "expense", 55),
    // 6. Health & Fitness
    seed("health_fitness", "Health & Fitness", None, "expense", 60),
    seed("pharmacy", "Pharmacy", Some("health_fitness"), "expense", 61),
    seed("doctor", "Doctor", Some("health_fitness"), "expense", 62),
    seed("fitness", "Fitness", Some("health_fitness"), "expense", 63),
    seed("supplements", "Supplements", Some("health_fitness"), "expense", 64),
    seed("personal_care", "Personal Care", Some("health_fitness"), "expense", 65),
    // 7. Shopping
    seed("shopping", "Shopping", None, "expense", 70),
    seed("clothing", "Clothing", Some("shopping"), "expense", 71),
    seed("electronics", "Electronics", Some("shopping"), "expense", 72),
    seed("household_items", "Household Items", Some("shopping"), "expense", 73),
    seed("online_shopping", "Online Shopping", Some("shopping"), "expense", 74),
    seed("misc_shopping", "Misc Shopping", Some("shopping"), "expense", 75),
    // 8. Leisure
    seed("leisure", "Leisure", None, "expense", 80),
    seed("gaming", "Gaming", Some("leisure"), "expense", 81),
    seed("streaming", "Streaming", Some("leisure"), "expense", 82),
    seed("events", "Events", Some("leisure"), "expense", 83),
    seed("hobbies", "Hobbies", Some("leisure"), "expense", 84),
    seed("books_media", "Books / Media", Some("leisure"), "expense", 85),
    // 9. Education & Career
    seed("education_career", "Education & Career", None, "expense", 90),
    seed("courses", "Courses", Some("education_career"), "expense", 91),
    seed("books", "Books", Some("education_career"), "expense", 92),
    seed("software", "Software", Some("education_career"), "expense", 93),
    seed("applications", "Applications", Some("education_career"), "expense", 94),
    seed("work_equipment", "Work Equipment", Some("education_career"), "expense", 95),
    // 10. Savings & Investments (internal so they don't count as spending)
    seed("savings_investments", "Savings & Investments", None, "internal", 100),
    seed("savings", "Savings", Some("savings_investments"), "internal", 101),
    seed("investments", "Investments", Some("savings_investments"), "internal", 102),
    seed("emergency_fund", "Emergency Fund", Some("savings_investments"), "internal", 103),
    seed("debt_repayment", "Debt Repayment", Some("savings_investments"), "expense", 104),
    // 11. Transfers & Internal
    seed("transfers_internal", "Transfers & Internal", None, "internal", 110),
    seed("own_account_transfer", "Own Account Transfer", Some("transfers_internal"), "internal", 111),
    seed("cash_withdrawal", "Cash Withdrawal", Some("transfers_internal"), "internal", 112),
    seed("credit_card_payment", "Credit Card Payment", Some("transfers_internal"), "internal", 113),
    // 12/13. Other / Review
    seed("other_review", "Other / Review", None, "review", 120),
    seed("unknown", "Unknown", Some("other_review"), "review", 121),
    seed("uncategorized", "Uncategorized", Some("other_review"), "review", 122),
    seed("one_time_expense", "One-Time Expense", Some("other_review"), "expense", 123),
    seed("correction_needed", "Correction Needed", Some("other_review"), "review", 124),
];

/// Derive (counts_as_expense, counts_as_income) from a category type.
fn flags_for_type(ty: &str) -> (bool, bool) {
    match ty {
        "income" => (false, true),
        "expense" => (true, false),
        _ => (false, false),
    }
}

/// Seed / migrate the default category system. On a database that predates the
/// stable-id category system (`categorySchemaVersion != 2`) this runs a
/// one-time reconciliation that maps the old name-keyed defaults onto the new
/// stable ids — preserving each transaction's category by name — and then marks
/// the schema migrated. On every run it also inserts any spec categories still
/// missing (fresh installs and future additions), never touching user edits.
pub(crate) fn seed_default_categories(conn: &Connection) -> rusqlite::Result<()> {
    let migrated: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'categorySchemaVersion'",
            [],
            |r| r.get(0),
        )
        .ok();
    if migrated.as_deref() != Some("2") {
        reconcile_to_spec_categories(conn)?;
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES ('categorySchemaVersion', '2')",
            [],
        )?;
    }
    ensure_spec_categories_present(conn)?;
    Ok(())
}

/// Insert a single spec category with the correct fields and flags.
fn insert_spec_category(conn: &Connection, sc: &SeedCat, now: &str) -> rusqlite::Result<()> {
    let (exp, inc) = flags_for_type(sc.ty);
    conn.execute(
        "INSERT OR IGNORE INTO categories
            (id, name, type, parent_id, monthly_budget, description, active,
             counts_as_expense, counts_as_income, sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, NULL, NULL, 1, ?5, ?6, ?7, ?8, ?8)",
        rusqlite::params![sc.id, sc.name, sc.ty, sc.parent_id, exp as i64, inc as i64, sc.sort_order, now],
    )?;
    Ok(())
}

/// Insert any spec categories that are missing (by stable id). Never updates
/// existing rows, so user customizations are preserved.
fn ensure_spec_categories_present(conn: &Connection) -> rusqlite::Result<()> {
    let now = now_iso();
    for sc in SPEC_CATEGORIES {
        insert_spec_category(conn, sc, &now)?;
    }
    Ok(())
}

/// One-time upgrade from the legacy name-keyed defaults to the stable-id
/// category system. For each spec category: if a row with the same NAME but a
/// different id exists (a legacy default), re-point every reference to it and
/// rewrite it to the stable id + spec fields; if the stable id already exists,
/// align its structural fields; otherwise insert it fresh. Runs with foreign
/// keys disabled so primary keys can be rewritten in place; legacy categories
/// not present in the spec are left untouched.
fn reconcile_to_spec_categories(conn: &Connection) -> rusqlite::Result<()> {
    let fk_was_on: i64 = conn.query_row("PRAGMA foreign_keys", [], |r| r.get(0))?;
    conn.pragma_update(None, "foreign_keys", "OFF")?;
    let now = now_iso();
    for sc in SPEC_CATEGORIES {
        let (exp, inc) = flags_for_type(sc.ty);
        let existing_by_name: Option<String> = conn
            .query_row(
                "SELECT id FROM categories WHERE name = ?1",
                [sc.name],
                |r| r.get(0),
            )
            .ok();
        match existing_by_name {
            Some(old_id) if old_id != sc.id => {
                remap_category_references(conn, &old_id, sc.id)?;
                conn.execute(
                    "UPDATE categories
                     SET id = ?2, type = ?3, parent_id = ?4, counts_as_expense = ?5,
                         counts_as_income = ?6, sort_order = ?7, active = 1, updated_at = ?8
                     WHERE id = ?1",
                    rusqlite::params![old_id, sc.id, sc.ty, sc.parent_id, exp as i64, inc as i64, sc.sort_order, now],
                )?;
            }
            Some(_) => {
                // Stable id already present: align structural fields only.
                conn.execute(
                    "UPDATE categories
                     SET type = ?2, parent_id = ?3, counts_as_expense = ?4,
                         counts_as_income = ?5, sort_order = ?6, updated_at = ?7
                     WHERE id = ?1",
                    rusqlite::params![sc.id, sc.ty, sc.parent_id, exp as i64, inc as i64, sc.sort_order, now],
                )?;
            }
            None => insert_spec_category(conn, sc, &now)?,
        }
    }
    if fk_was_on != 0 {
        conn.pragma_update(None, "foreign_keys", "ON")?;
    }
    Ok(())
}

/// Re-point every column that references `categories.id` from `old_id` to
/// `new_id` (used when rewriting a legacy category's primary key).
fn remap_category_references(conn: &Connection, old_id: &str, new_id: &str) -> rusqlite::Result<()> {
    let updates = [
        "UPDATE categories SET parent_id = ?2 WHERE parent_id = ?1",
        "UPDATE categorization_rules SET category_id = ?2 WHERE category_id = ?1",
        "UPDATE transactions SET category_id = ?2 WHERE category_id = ?1",
        "UPDATE transactions SET predicted_category_id = ?2 WHERE predicted_category_id = ?1",
        "UPDATE category_corrections SET new_category_id = ?2 WHERE new_category_id = ?1",
        "UPDATE category_corrections SET previous_category_id = ?2 WHERE previous_category_id = ?1",
    ];
    for sql in updates {
        conn.execute(sql, rusqlite::params![old_id, new_id])?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        seed_default_categories(&conn).unwrap();
        conn
    }

    #[test]
    fn seeds_full_spec_category_set() {
        let conn = fresh();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, SPEC_CATEGORIES.len() as i64);
        assert_eq!(count, 65);

        // Stable ids, two-level hierarchy, and derived flags.
        let (ty, parent, exp, inc): (String, Option<String>, i64, i64) = conn
            .query_row(
                "SELECT type, parent_id, counts_as_expense, counts_as_income FROM categories WHERE id = 'groceries'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(ty, "expense");
        assert_eq!(parent.as_deref(), Some("food_groceries"));
        assert_eq!((exp, inc), (1, 0));

        // Internal categories count as neither (no spending distortion).
        let (exp, inc): (i64, i64) = conn
            .query_row(
                "SELECT counts_as_expense, counts_as_income FROM categories WHERE id = 'savings'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!((exp, inc), (0, 0));
    }

    #[test]
    fn seeds_default_rules_once_targeting_real_categories() {
        let conn = fresh();
        seed_default_settings(&conn).unwrap();
        seed_default_rules(&conn).unwrap();

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM categorization_rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, DEFAULT_RULES.len() as i64);

        // Every seeded rule points at an existing category (stable ids resolve).
        let orphans: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categorization_rules r
                 WHERE NOT EXISTS (SELECT 1 FROM categories c WHERE c.id = r.category_id)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(orphans, 0);

        // A REWE rule maps to groceries with the spec confidence.
        let (cat, conf): (String, f64) = conn
            .query_row(
                "SELECT category_id, confidence FROM categorization_rules WHERE pattern = 'REWE'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(cat, "groceries");
        assert!((conf - 0.95).abs() < 1e-9);

        // Idempotent: a second run doesn't duplicate.
        seed_default_rules(&conn).unwrap();
        let count2: i64 = conn
            .query_row("SELECT COUNT(*) FROM categorization_rules", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count2, DEFAULT_RULES.len() as i64);
    }

    #[test]
    fn seeds_planning_metadata() {
        let conn = fresh();
        seed_planning_metadata(&conn).unwrap();

        let meta = |id: &str| -> (String, String, i64) {
            conn.query_row(
                "SELECT cost_behavior, spending_role, is_budgetable FROM categories WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap()
        };
        assert_eq!(meta("rent"), ("fixed".into(), "need".into(), 1));
        assert_eq!(meta("groceries"), ("variable".into(), "need".into(), 1));
        assert_eq!(meta("gaming"), ("variable".into(), "want".into(), 1));
        assert_eq!(meta("savings"), ("internal".into(), "goal".into(), 0));
        assert_eq!(meta("debt_repayment"), ("fixed".into(), "goal".into(), 1));
        assert_eq!(meta("salary"), ("income".into(), "income".into(), 0));
        assert_eq!(meta("unknown"), ("review".into(), "review".into(), 0));
        // Parent (top-level) expense categories are not budgetable.
        assert_eq!(meta("food_groceries").2, 0);

        // Every category has a non-empty cost_behavior + spending_role.
        let bad: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories WHERE cost_behavior = '' OR spending_role = ''",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad, 0);
    }

    #[test]
    fn parent_detection_and_reassign_to_unknown() {
        let conn = fresh();
        // food_groceries is a parent; groceries is a leaf.
        assert!(category_has_children(&conn, "food_groceries").unwrap());
        assert!(!category_has_children(&conn, "groceries").unwrap());

        // A transaction wrongly assigned to a parent category.
        let now = now_iso();
        let tx = new_id();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, is_user_confirmed, created_at, updated_at)
             VALUES (?1, '2026-06-01', 'X', -10.0, 'expense', 'food_groceries', ?2, 0, 1, ?3, ?3)",
            rusqlite::params![tx, new_id(), now],
        )
        .unwrap();

        reassign_parent_category_transactions(&conn).unwrap();

        let (cat, review, confirmed): (String, i64, i64) = conn
            .query_row(
                "SELECT category_id, needs_review, is_user_confirmed FROM transactions WHERE id = ?1",
                [&tx],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(cat, "unknown");
        assert_eq!(review, 1);
        assert_eq!(confirmed, 0);
    }

    #[test]
    fn enforces_only_two_levels() {
        let conn = fresh();
        // Every category's parent (if any) must itself be top-level.
        let bad: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categories c
                 JOIN categories p ON p.id = c.parent_id
                 WHERE p.parent_id IS NOT NULL",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(bad, 0);
    }

    #[test]
    fn reconciles_legacy_category_to_stable_id_preserving_transactions() {
        let conn = Connection::open_in_memory().unwrap();
        run_migrations(&conn).unwrap();
        // Simulate a legacy install: one name-matching default with a UUID id
        // and a transaction assigned to it, before the stable-id migration.
        let now = now_iso();
        let legacy = new_id();
        conn.execute(
            "INSERT INTO categories (id, name, type, parent_id, monthly_budget, description, active, created_at, updated_at)
             VALUES (?1, 'Groceries', 'expense', NULL, NULL, NULL, 1, ?2, ?2)",
            rusqlite::params![legacy, now],
        )
        .unwrap();
        let tx = new_id();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, created_at, updated_at)
             VALUES (?1, '2026-06-01', 'REWE', -10.0, 'expense', ?2, ?3, ?4, ?4)",
            rusqlite::params![tx, legacy, new_id(), now],
        )
        .unwrap();

        seed_default_categories(&conn).unwrap();

        // Legacy uuid is gone; the transaction now points at the stable id.
        let legacy_rows: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories WHERE id = ?1", [&legacy], |r| r.get(0))
            .unwrap();
        assert_eq!(legacy_rows, 0);
        let cat: String = conn
            .query_row("SELECT category_id FROM transactions WHERE id = ?1", [&tx], |r| r.get(0))
            .unwrap();
        assert_eq!(cat, "groceries");
        // Idempotent: a second run keeps exactly the spec set.
        seed_default_categories(&conn).unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 65);
    }
}

/// Per-category planning overrides (id, cost_behavior, spending_role) for spec
/// categories that differ from the type-derived baseline (expense→variable/want,
/// income→income, internal→internal, review→review). Anything not listed keeps
/// the baseline.
const PLANNING_META: &[(&str, &str, &str)] = &[
    // Housing + contracts: fixed, mostly needs.
    ("housing", "fixed", "need"),
    ("rent", "fixed", "need"),
    ("electricity", "fixed", "need"),
    ("heating", "fixed", "need"),
    ("internet", "fixed", "need"),
    ("household_fees", "fixed", "need"),
    ("insurance_contracts", "fixed", "need"),
    ("insurance", "fixed", "need"),
    ("phone_contract", "fixed", "need"),
    ("subscriptions", "fixed", "want"),
    ("banking_fees", "fixed", "need"),
    // Food: variable, groceries are a need.
    ("food_groceries", "variable", "need"),
    ("groceries", "variable", "need"),
    // Transport: variable needs.
    ("transport", "variable", "need"),
    ("public_transport", "variable", "need"),
    ("fuel", "variable", "need"),
    ("car_maintenance", "irregular", "need"),
    // Health: mostly needs.
    ("health_fitness", "variable", "need"),
    ("pharmacy", "variable", "need"),
    ("doctor", "irregular", "need"),
    ("personal_care", "variable", "need"),
    // Shopping / education: some irregular.
    ("electronics", "irregular", "want"),
    ("courses", "irregular", "want"),
    ("books", "irregular", "want"),
    ("work_equipment", "irregular", "need"),
    // Savings & investments: internal money movement, goal role.
    ("savings_investments", "internal", "goal"),
    ("savings", "internal", "goal"),
    ("investments", "internal", "goal"),
    ("emergency_fund", "internal", "goal"),
    ("debt_repayment", "fixed", "goal"),
    // Other / review.
    ("one_time_expense", "irregular", "want"),
];

/// Seed planning metadata once (gated by `planningSchemaVersion`). Sets a
/// baseline from each category's `type`, marks only leaf expense categories
/// budgetable, then applies the per-category overrides. Runs one time so later
/// user edits to these fields are preserved.
pub(crate) fn seed_planning_metadata(conn: &Connection) -> rusqlite::Result<()> {
    let done: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'planningSchemaVersion'",
            [],
            |r| r.get(0),
        )
        .ok();
    if done.as_deref() == Some("1") {
        return Ok(());
    }

    // Baseline cost_behavior + spending_role by type.
    for (ty, behavior, role) in [
        ("income", "income", "income"),
        ("internal", "internal", "internal"),
        ("review", "review", "review"),
        ("expense", "variable", "want"),
    ] {
        conn.execute(
            "UPDATE categories SET cost_behavior = ?2, spending_role = ?3 WHERE type = ?1",
            rusqlite::params![ty, behavior, role],
        )?;
    }
    // Legacy non-spec types (transfer/ignore) → treat as internal/review.
    conn.execute(
        "UPDATE categories SET cost_behavior = 'internal', spending_role = 'internal' WHERE type = 'transfer'",
        [],
    )?;
    conn.execute(
        "UPDATE categories SET cost_behavior = 'review', spending_role = 'review' WHERE type = 'ignore'",
        [],
    )?;

    // Only leaf (subcategory) expense categories are budgetable by default.
    conn.execute("UPDATE categories SET is_budgetable = 0", [])?;
    conn.execute(
        "UPDATE categories SET is_budgetable = 1 WHERE type = 'expense' AND parent_id IS NOT NULL",
        [],
    )?;

    // Per-category overrides.
    for (id, behavior, role) in PLANNING_META {
        conn.execute(
            "UPDATE categories SET cost_behavior = ?2, spending_role = ?3 WHERE id = ?1",
            rusqlite::params![id, behavior, role],
        )?;
    }
    // One-time/irregular expenses aren't monthly-budgetable.
    conn.execute(
        "UPDATE categories SET is_budgetable = 0 WHERE id = 'one_time_expense'",
        [],
    )?;

    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('planningSchemaVersion', '1')",
        [],
    )?;
    Ok(())
}

/// Default categorization rules from the category-system spec, as
/// (pattern, target stable category id, confidence). All are `contains` rules.
/// Generic merchants (PayPal/Amazon) are intentionally NOT broadly matched —
/// only specific, high-signal patterns are seeded.
const DEFAULT_RULES: &[(&str, &str, f64)] = &[
    ("GEHALT", "salary", 0.95),
    ("LOHN", "salary", 0.95),
    ("MIETE", "rent", 0.95),
    ("REWE", "groceries", 0.95),
    ("LIDL", "groceries", 0.95),
    ("ALDI", "groceries", 0.95),
    ("EDEKA", "groceries", 0.95),
    ("NETFLIX", "subscriptions", 0.95),
    ("SPOTIFY", "subscriptions", 0.95),
    ("STEAM", "gaming", 0.90),
    ("PAYPAL *STEAM", "gaming", 0.90),
    ("VRR", "public_transport", 0.90),
    ("DSW21", "public_transport", 0.90),
    ("DB", "public_transport", 0.85),
    ("ARAL", "fuel", 0.90),
    ("SHELL", "fuel", 0.90),
    ("ABHEBUNG", "cash_withdrawal", 0.90),
    ("CASH WITHDRAWAL", "cash_withdrawal", 0.90),
];

/// Seed the default categorization rules once (gated by the `defaultRulesSeeded`
/// setting), so deleting a default rule doesn't bring it back on restart. Rules
/// whose target category is missing are skipped. A full database reset clears
/// the flag so the defaults return.
pub(crate) fn seed_default_rules(conn: &Connection) -> rusqlite::Result<()> {
    let seeded: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'defaultRulesSeeded'",
            [],
            |r| r.get(0),
        )
        .ok();
    if seeded.as_deref() == Some("1") {
        return Ok(());
    }
    let now = now_iso();
    let mut stmt = conn.prepare(
        "INSERT INTO categorization_rules
            (id, pattern, match_type, category_id, priority, active, note,
             normalized_pattern, confidence, source, created_at, updated_at)
         SELECT ?1, ?2, 'contains', ?3, 100, 1, NULL, '', ?4, 'static', ?5, ?5
         WHERE EXISTS (SELECT 1 FROM categories WHERE id = ?3)",
    )?;
    for (pattern, category_id, confidence) in DEFAULT_RULES {
        stmt.execute(rusqlite::params![new_id(), pattern, category_id, confidence, now])?;
    }
    conn.execute(
        "INSERT OR REPLACE INTO settings (key, value) VALUES ('defaultRulesSeeded', '1')",
        [],
    )?;
    Ok(())
}

/// Default app settings, inserted only when missing (idempotent).
pub(crate) fn seed_default_settings(conn: &Connection) -> rusqlite::Result<()> {
    let defaults = [
        ("currency", "EUR"),
        ("dateFormat", "DD.MM.YYYY"),
        ("mlEnabled", "false"),
        ("mlConfidenceThreshold", "0.8"),
        ("safeToSpendWarningThreshold", "100"),
    ];
    for (k, v) in defaults {
        conn.execute(
            "INSERT OR IGNORE INTO settings (key, value) VALUES (?1, ?2)",
            rusqlite::params![k, v],
        )?;
    }
    Ok(())
}
