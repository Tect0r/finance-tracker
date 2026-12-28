//! Transaction querying and editing — Phase 6.

use crate::db::{new_id, now_iso};
use crate::models::{NewTransaction, Transaction, TransactionFilter, TransactionUpdate};
use crate::AppState;
use rusqlite::types::Value;
use rusqlite::{Connection, OptionalExtension, Row};
use tauri::State;

use crate::db::db_err;

const TX_SELECT: &str = "SELECT t.id, t.date, t.description, t.amount, t.type, t.category_id,
        c.name AS category_name, t.account_name, t.account_id,
        (SELECT COALESCE(json_group_array(g.name), '[]') FROM transaction_tags tt JOIN tags g ON g.id = tt.tag_id WHERE tt.transaction_id = t.id) AS tags_json,
        (SELECT m.link_id FROM transfer_members m WHERE m.transaction_id = t.id) AS transfer_link_id,
        (SELECT CASE WHEN l.out_transaction_id = t.id THEN l.in_transaction_id ELSE l.out_transaction_id END
           FROM transfer_links l WHERE l.out_transaction_id = t.id OR l.in_transaction_id = t.id) AS transfer_partner_id,
        (SELECT p.account_id FROM transfer_links l JOIN transactions p
            ON p.id = CASE WHEN l.out_transaction_id = t.id THEN l.in_transaction_id ELSE l.out_transaction_id END
          WHERE l.out_transaction_id = t.id OR l.in_transaction_id = t.id) AS transfer_partner_account_id,
        t.source_file, t.notes, t.ignored,
        t.normalized_description, t.merchant_name, t.predicted_category_id,
        t.prediction_source, t.prediction_confidence, t.needs_review, t.is_user_confirmed,
        t.original_description, t.enriched_description, t.external_source,
        t.external_transaction_id, t.enrichment_status, t.enrichment_confidence,
        t.paypal_article_name, t.extracted_bank_merchant, t.paypal_related_transaction_id,
        t.enrichment_reason, t.created_at, t.updated_at
     FROM transactions t
     LEFT JOIN categories c ON c.id = t.category_id";

fn row_to_transaction(row: &Row) -> rusqlite::Result<Transaction> {
    Ok(Transaction {
        id: row.get("id")?,
        date: row.get("date")?,
        description: row.get("description")?,
        amount: row.get("amount")?,
        r#type: row.get("type")?,
        category_id: row.get("category_id")?,
        category_name: row.get("category_name")?,
        account_name: row.get("account_name")?,
        account_id: row.get("account_id")?,
        tags: {
            let j: String = row.get("tags_json")?;
            let mut v: Vec<String> = serde_json::from_str(&j).unwrap_or_default();
            v.sort_by_key(|s| s.to_lowercase());
            v
        },
        transfer_link_id: row.get("transfer_link_id")?,
        transfer_partner_id: row.get("transfer_partner_id")?,
        transfer_partner_account_id: row.get("transfer_partner_account_id")?,
        source_file: row.get("source_file")?,
        notes: row.get("notes")?,
        ignored: row.get::<_, i64>("ignored")? != 0,
        normalized_description: row.get("normalized_description")?,
        merchant_name: row.get("merchant_name")?,
        predicted_category_id: row.get("predicted_category_id")?,
        prediction_source: row.get("prediction_source")?,
        prediction_confidence: row.get("prediction_confidence")?,
        needs_review: row.get::<_, i64>("needs_review")? != 0,
        is_user_confirmed: row.get::<_, i64>("is_user_confirmed")? != 0,
        original_description: row.get("original_description")?,
        enriched_description: row.get("enriched_description")?,
        external_source: row.get("external_source")?,
        external_transaction_id: row.get("external_transaction_id")?,
        enrichment_status: row.get("enrichment_status")?,
        enrichment_confidence: row.get("enrichment_confidence")?,
        paypal_article_name: row.get("paypal_article_name")?,
        extracted_bank_merchant: row.get("extracted_bank_merchant")?,
        paypal_related_transaction_id: row.get("paypal_related_transaction_id")?,
        enrichment_reason: row.get("enrichment_reason")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

fn unknown_category_id(conn: &Connection) -> Option<String> {
    conn.query_row(
        "SELECT id FROM categories WHERE name = 'Unknown' LIMIT 1",
        [],
        |r| r.get(0),
    )
    .optional()
    .ok()
    .flatten()
}

/// List transactions matching the given filter, newest first.
#[tauri::command]
pub fn list_transactions(
    state: State<AppState>,
    filter: TransactionFilter,
) -> Result<Vec<Transaction>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_transactions_core(&conn, filter)
}

fn list_transactions_core(
    conn: &Connection,
    filter: TransactionFilter,
) -> Result<Vec<Transaction>, String> {
    let mut clauses: Vec<String> = Vec::new();
    let mut params: Vec<Value> = Vec::new();

    if let Some(month) = filter.month.as_deref().filter(|m| !m.is_empty()) {
        clauses.push("substr(t.date, 1, 7) = ?".to_string());
        params.push(Value::from(month.to_string()));
    } else if let Some(year) = filter.year.as_deref().filter(|y| !y.is_empty()) {
        // Year-only filter (when a month isn't chosen).
        clauses.push("substr(t.date, 1, 4) = ?".to_string());
        params.push(Value::from(year.to_string()));
    }
    if let Some(acct) = filter.account_id.as_deref().filter(|a| !a.is_empty()) {
        clauses.push("t.account_id = ?".to_string());
        params.push(Value::from(acct.to_string()));
    }
    if let Some(tag) = filter.tag_id.as_deref().filter(|c| !c.is_empty()) {
        clauses.push("EXISTS (SELECT 1 FROM transaction_tags tf WHERE tf.transaction_id = t.id AND tf.tag_id = ?)".to_string());
        params.push(Value::from(tag.to_string()));
    }
    if let Some(cat) = filter.category_id.as_deref().filter(|c| !c.is_empty()) {
        clauses.push("t.category_id = ?".to_string());
        params.push(Value::from(cat.to_string()));
    }
    if let Some(t) = filter.tx_type.as_deref().filter(|t| !t.is_empty()) {
        clauses.push("t.type = ?".to_string());
        params.push(Value::from(t.to_string()));
    }
    if let Some(search) = filter.search.as_deref().filter(|s| !s.trim().is_empty()) {
        clauses.push("LOWER(t.description) LIKE ?".to_string());
        params.push(Value::from(format!("%{}%", search.trim().to_lowercase())));
    }
    if filter.only_uncategorized {
        match unknown_category_id(conn) {
            Some(unknown) => {
                clauses.push("(t.category_id IS NULL OR t.category_id = ?)".to_string());
                params.push(Value::from(unknown));
            }
            None => clauses.push("t.category_id IS NULL".to_string()),
        }
    }
    if filter.only_needs_review {
        clauses.push("t.needs_review = 1".to_string());
    }
    if !filter.include_ignored {
        clauses.push("t.ignored = 0".to_string());
    }

    let mut sql = TX_SELECT.to_string();
    if !clauses.is_empty() {
        sql.push_str(" WHERE ");
        sql.push_str(&clauses.join(" AND "));
    }
    sql.push_str(" ORDER BY t.date DESC, t.created_at DESC");

    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params_from_iter(params), row_to_transaction)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Whether an active rule already categorizes `description` to `category_id`.
/// Lets the UI tell the user a merchant is already covered, so they don't keep
/// re-learning the same thing (the learned rule would be a no-op anyway).
#[tauri::command]
pub fn check_already_learned(
    state: State<AppState>,
    description: String,
    category_id: String,
) -> Result<bool, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    crate::corrections::is_already_learned(&conn, &description, &category_id)
}

/// Distinct months ("YYYY-MM") present in the data, newest first.
#[tauri::command]
pub fn list_transaction_months(
    state: State<AppState>,
    account_id: Option<String>,
) -> Result<Vec<String>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    list_transaction_months_core(&conn)
}

fn list_transaction_months_core(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT DISTINCT substr(date, 1, 7) AS m FROM transactions WHERE acct_ok(account_id) ORDER BY m DESC")
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn get_transaction(conn: &Connection, id: &str) -> Result<Transaction, String> {
    conn.query_row(
        &format!("{TX_SELECT} WHERE t.id = ?1"),
        [id],
        row_to_transaction,
    )
    .map_err(db_err)
}

/// Edit a transaction's category, note, and ignored flag (manual correction).
#[tauri::command]
pub fn update_transaction(
    state: State<AppState>,
    payload: TransactionUpdate,
) -> Result<Transaction, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_transaction_core(&conn, payload)
}

fn update_transaction_core(
    conn: &Connection,
    payload: TransactionUpdate,
) -> Result<Transaction, String> {
    if let Some(cat) = payload.category_id.as_deref() {
        let exists: bool = conn
            .query_row("SELECT 1 FROM categories WHERE id = ?1", [cat], |_| Ok(true))
            .optional()
            .map_err(db_err)?
            .unwrap_or(false);
        if !exists {
            return Err("The selected category does not exist.".to_string());
        }
        if crate::db::category_has_children(conn, cat).map_err(db_err)? {
            return Err("Parent categories can't be assigned to a transaction — choose a subcategory.".to_string());
        }
    }
    let note = payload
        .note
        .as_deref()
        .map(str::trim)
        .filter(|n| !n.is_empty());

    // Capture pre-update state so we can log a correction if the category moved.
    // Use the *displayed* description (PayPal-enriched or original bank text, per
    // the user's setting) so a learned rule is built from what the user sees and
    // from the same text the categorizer matches against.
    let desc_sql = crate::settings::display_description_sql(conn);
    let prev: Option<(String, Option<String>, String)> = conn
        .query_row(
            &format!("SELECT {desc_sql}, t.category_id, t.prediction_source FROM transactions t WHERE t.id = ?1"),
            [&payload.id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(db_err)?;

    // A manual category choice is a user confirmation: record it as the
    // prediction source, clear the review flag, and protect it from re-applies.
    // Clearing the category sends the row back to review as unknown.
    let confirmed = payload.category_id.is_some();
    let (source, confidence, needs_review): (&str, f64, i64) = if confirmed {
        ("manual", 1.0, 0)
    } else {
        ("unknown", 0.0, 1)
    };
    let changed = conn
        .execute(
            "UPDATE transactions SET category_id = ?2, notes = ?3, ignored = ?4,
                is_user_confirmed = ?5, prediction_source = ?6, prediction_confidence = ?7,
                needs_review = ?8, predicted_category_id = ?9, updated_at = ?10
             WHERE id = ?1",
            rusqlite::params![
                payload.id,
                payload.category_id,
                note,
                payload.ignored as i64,
                confirmed as i64,
                source,
                confidence,
                needs_review,
                payload.category_id,
                now_iso(),
            ],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Transaction not found.".to_string());
    }

    // Log the manual correction (and optionally learn a rule) when the user
    // assigned a category different from the previous one.
    if let (Some((desc, prev_cat, prev_src)), Some(new_cat)) =
        (&prev, payload.category_id.as_deref())
    {
        if prev_cat.as_deref() != Some(new_cat) {
            crate::corrections::record_correction(
                conn,
                &payload.id,
                desc,
                prev_cat.as_deref(),
                Some(prev_src.as_str()),
                new_cat,
                payload.create_learned_rule,
            )?;
        }
    }

    get_transaction(conn, &payload.id)
}

/// Manually add a single transaction (Transactions page "Add transaction").
/// Assigning a category marks it user-confirmed so rules won't overwrite it.
#[tauri::command]
pub fn create_transaction(
    state: State<AppState>,
    payload: NewTransaction,
) -> Result<Transaction, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_transaction_core(&conn, payload)
}

fn create_transaction_core(
    conn: &Connection,
    payload: NewTransaction,
) -> Result<Transaction, String> {
    if payload.description.trim().is_empty() {
        return Err("Description is required.".to_string());
    }
    if chrono::NaiveDate::parse_from_str(&payload.date, "%Y-%m-%d").is_err() {
        return Err("Date must be a valid date (YYYY-MM-DD).".to_string());
    }
    if !payload.amount.is_finite() {
        return Err("Amount must be a number.".to_string());
    }

    if let Some(cat) = payload.category_id.as_deref().filter(|c| !c.is_empty()) {
        let exists: bool = conn
            .query_row("SELECT 1 FROM categories WHERE id = ?1", [cat], |_| Ok(true))
            .optional()
            .map_err(db_err)?
            .unwrap_or(false);
        if !exists {
            return Err("The selected category does not exist.".to_string());
        }
        if crate::db::category_has_children(conn, cat).map_err(db_err)? {
            return Err("Parent categories can't be assigned to a transaction — choose a subcategory.".to_string());
        }
    }

    let category_id = payload.category_id.as_deref().filter(|c| !c.is_empty());
    let confirmed = category_id.is_some();
    let (source, confidence, needs_review): (&str, f64, i64) =
        if confirmed { ("manual", 1.0, 0) } else { ("unknown", 0.0, 1) };
    let tx_type = if payload.amount > 0.0 {
        "income"
    } else if payload.amount < 0.0 {
        "expense"
    } else {
        "unknown"
    };
    let description = payload.description.trim();
    let note = payload.note.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let account = payload.account_name.as_deref().map(str::trim).filter(|a| !a.is_empty());
    let account_id: String = match payload.account_id.as_deref().filter(|a| !a.is_empty()) {
        Some(a) => {
            let exists: bool = conn
                .query_row("SELECT 1 FROM accounts WHERE id = ?1", [a], |_| Ok(true))
                .optional()
                .map_err(db_err)?
                .unwrap_or(false);
            if !exists {
                return Err("The selected account does not exist.".to_string());
            }
            a.to_string()
        }
        None => crate::migrations::ensure_default_account(conn).map_err(db_err)?,
    };
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO transactions
            (id, date, description, original_description, normalized_description, amount, type,
             category_id, predicted_category_id, prediction_source, prediction_confidence,
             needs_review, is_user_confirmed, account_name, source_file, source_row_hash, notes,
             ignored, enrichment_status, created_at, updated_at, account_id)
         VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?7, ?8, ?9, ?10, ?11, ?12, 'manual entry', ?13, ?14, 0, 'none', ?15, ?15, ?16)",
        rusqlite::params![
            id,
            payload.date,
            description,
            crate::categorization::normalize_text(description),
            payload.amount,
            tx_type,
            category_id,
            source,
            confidence,
            needs_review,
            confirmed as i64,
            account,
            format!("manual-{}", new_id()), // unique hash; manual entries may duplicate
            note,
            now,
            account_id,
        ],
    )
    .map_err(db_err)?;
    get_transaction(conn, &id)
}

/// Assign a category to several transactions at once.
#[tauri::command]
pub fn bulk_set_category(
    state: State<AppState>,
    ids: Vec<String>,
    category_id: String,
) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    bulk_set_category_core(&conn, ids, category_id)
}

fn bulk_set_category_core(
    conn: &Connection,
    ids: Vec<String>,
    category_id: String,
) -> Result<usize, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    let exists: bool = conn
        .query_row("SELECT 1 FROM categories WHERE id = ?1", [&category_id], |_| {
            Ok(true)
        })
        .optional()
        .map_err(db_err)?
        .unwrap_or(false);
    if !exists {
        return Err("The selected category does not exist.".to_string());
    }
    if crate::db::category_has_children(conn, &category_id).map_err(db_err)? {
        return Err("Parent categories can't be assigned to a transaction — choose a subcategory.".to_string());
    }

    let placeholders = std::iter::repeat("?")
        .take(ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    // Bulk categorization is a manual user action: confirm and clear review.
    let sql = format!(
        "UPDATE transactions SET category_id = ?, is_user_confirmed = 1,
            prediction_source = 'manual', prediction_confidence = 1.0, needs_review = 0,
            predicted_category_id = ?, updated_at = ? WHERE id IN ({})",
        placeholders
    );
    let mut params: Vec<Value> = vec![
        Value::from(category_id.clone()),
        Value::from(category_id),
        Value::from(now_iso()),
    ];
    params.extend(ids.into_iter().map(Value::from));

    let changed = conn
        .execute(&sql, rusqlite::params_from_iter(params))
        .map_err(db_err)?;
    Ok(changed)
}

/// Delete several transactions.
#[tauri::command]
pub fn delete_transactions(state: State<AppState>, ids: Vec<String>) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_transactions_core(&conn, ids)
}

fn delete_transactions_core(conn: &Connection, ids: Vec<String>) -> Result<usize, String> {
    if ids.is_empty() {
        return Ok(0);
    }
    let placeholders = std::iter::repeat("?")
        .take(ids.len())
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("DELETE FROM transactions WHERE id IN ({})", placeholders);
    let params: Vec<Value> = ids.into_iter().map(Value::from).collect();
    let changed = conn
        .execute(&sql, rusqlite::params_from_iter(params))
        .map_err(db_err)?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::new_id;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        conn
    }

    fn cat_id(conn: &Connection, name: &str) -> String {
        conn.query_row("SELECT id FROM categories WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn insert_tx(conn: &Connection, date: &str, desc: &str, amount: f64, cat: Option<&str>, ignored: bool) -> String {
        let id = new_id();
        let now = now_iso();
        let category = cat.map(|c| cat_id(conn, c));
        let ty = if amount >= 0.0 { "income" } else { "expense" };
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, ?7, NULL, ?8, ?9, ?9)",
            rusqlite::params![id, date, desc, amount, ty, category, new_id(), ignored as i64, now],
        )
        .unwrap();
        id
    }

    fn run_filter(conn: &Connection, f: TransactionFilter) -> Vec<Transaction> {
        list_transactions_core(conn, f).unwrap()
    }

    #[test]
    fn filters_hide_ignored_by_default() {
        let conn = fresh_db();
        insert_tx(&conn, "2026-06-01", "Visible", -10.0, None, false);
        insert_tx(&conn, "2026-06-02", "Hidden", -5.0, None, true);

        let visible = run_filter(&conn, TransactionFilter::default());
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].description, "Visible");

        let all = run_filter(
            &conn,
            TransactionFilter { include_ignored: true, ..Default::default() },
        );
        assert_eq!(all.len(), 2);
    }

    #[test]
    fn filters_by_month_and_search() {
        let conn = fresh_db();
        insert_tx(&conn, "2026-05-15", "REWE", -10.0, None, false);
        insert_tx(&conn, "2026-06-15", "REWE CITY", -12.0, None, false);
        insert_tx(&conn, "2026-06-16", "ALDI", -8.0, None, false);

        let june = run_filter(
            &conn,
            TransactionFilter { month: Some("2026-06".into()), ..Default::default() },
        );
        assert_eq!(june.len(), 2);

        let rewe = run_filter(
            &conn,
            TransactionFilter { search: Some("rewe".into()), ..Default::default() },
        );
        assert_eq!(rewe.len(), 2);
    }

    #[test]
    fn only_uncategorized_includes_unknown_and_null() {
        let conn = fresh_db();
        insert_tx(&conn, "2026-06-01", "A", -10.0, Some("Unknown"), false);
        insert_tx(&conn, "2026-06-02", "B", -10.0, None, false);
        insert_tx(&conn, "2026-06-03", "C", -10.0, Some("Groceries"), false);

        let unc = run_filter(
            &conn,
            TransactionFilter { only_uncategorized: true, ..Default::default() },
        );
        assert_eq!(unc.len(), 2);
    }

    /// A leaf category (no children) that can be assigned to a transaction.
    fn leaf_cat(conn: &Connection) -> String {
        conn.query_row(
            "SELECT c.id FROM categories c
             WHERE c.active = 1 AND c.name != 'Unknown'
               AND NOT EXISTS (SELECT 1 FROM categories ch WHERE ch.parent_id = c.id)
             LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    /// A parent category (has children), if any exist in the seed.
    fn parent_cat(conn: &Connection) -> Option<String> {
        conn.query_row(
            "SELECT c.id FROM categories c
             WHERE EXISTS (SELECT 1 FROM categories ch WHERE ch.parent_id = c.id)
             LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
    }

    #[test]
    fn filters_by_year_type_and_needs_review() {
        let conn = fresh_db();
        insert_tx(&conn, "2025-12-01", "Old", -10.0, None, false);
        insert_tx(&conn, "2026-06-15", "Salary", 2000.0, None, false);
        insert_tx(&conn, "2026-06-16", "Shop", -20.0, None, false);

        let y2026 = run_filter(
            &conn,
            TransactionFilter { year: Some("2026".into()), ..Default::default() },
        );
        assert_eq!(y2026.len(), 2);

        let income = run_filter(
            &conn,
            TransactionFilter { tx_type: Some("income".into()), ..Default::default() },
        );
        assert_eq!(income.len(), 1);
        assert_eq!(income[0].description, "Salary");

        // Flag exactly one row for review and confirm the filter narrows to it.
        conn.execute("UPDATE transactions SET needs_review = 0", []).unwrap();
        conn.execute(
            "UPDATE transactions SET needs_review = 1 WHERE description = 'Shop'",
            [],
        )
        .unwrap();
        let review = run_filter(
            &conn,
            TransactionFilter { only_needs_review: true, ..Default::default() },
        );
        assert_eq!(review.len(), 1);
        assert_eq!(review[0].description, "Shop");
    }

    #[test]
    fn list_months_returns_distinct_desc() {
        let conn = fresh_db();
        insert_tx(&conn, "2026-06-01", "A", -1.0, None, false);
        insert_tx(&conn, "2026-06-20", "B", -1.0, None, false);
        insert_tx(&conn, "2026-04-10", "C", -1.0, None, false);

        let months = list_transaction_months_core(&conn).unwrap();
        assert_eq!(months, vec!["2026-06".to_string(), "2026-04".to_string()]);
    }

    #[test]
    fn create_transaction_validates_and_inserts() {
        let conn = fresh_db();
        let cat = leaf_cat(&conn);

        // Empty description rejected.
        let bad = create_transaction_core(
            &conn,
            NewTransaction {
                date: "2026-06-01".into(),
                description: "  ".into(),
                amount: -5.0,
                category_id: None,
                account_name: None,
                account_id: None,
                note: None,
            },
        );
        assert!(bad.is_err());

        // Invalid date rejected.
        let bad_date = create_transaction_core(
            &conn,
            NewTransaction {
                date: "nope".into(),
                description: "X".into(),
                amount: -5.0,
                category_id: None,
                account_name: None,
                account_id: None,
                note: None,
            },
        );
        assert!(bad_date.is_err());

        // Valid, categorized expense is confirmed and not flagged for review.
        let tx = create_transaction_core(
            &conn,
            NewTransaction {
                date: "2026-06-01".into(),
                description: "Coffee".into(),
                amount: -3.5,
                category_id: Some(cat.clone()),
                account_name: Some(" Giro ".into()),
                account_id: None,
                note: Some(" tasty ".into()),
            },
        )
        .unwrap();
        assert_eq!(tx.r#type, "expense");
        assert_eq!(tx.category_id.as_deref(), Some(cat.as_str()));
        assert!(tx.is_user_confirmed);
        assert!(!tx.needs_review);
        assert_eq!(tx.account_name.as_deref(), Some("Giro"));
        assert_eq!(tx.notes.as_deref(), Some("tasty"));

        // Uncategorized income lands in review as unknown.
        let inc = create_transaction_core(
            &conn,
            NewTransaction {
                date: "2026-06-02".into(),
                description: "Gift".into(),
                amount: 50.0,
                category_id: None,
                account_name: None,
                account_id: None,
                note: None,
            },
        )
        .unwrap();
        assert_eq!(inc.r#type, "income");
        assert!(inc.needs_review);
        assert!(!inc.is_user_confirmed);
    }

    #[test]
    fn create_transaction_rejects_unknown_and_parent_categories() {
        let conn = fresh_db();
        let missing = create_transaction_core(
            &conn,
            NewTransaction {
                date: "2026-06-01".into(),
                description: "X".into(),
                amount: -1.0,
                category_id: Some("does-not-exist".into()),
                account_name: None,
                account_id: None,
                note: None,
            },
        );
        assert!(missing.is_err());

        if let Some(parent) = parent_cat(&conn) {
            let res = create_transaction_core(
                &conn,
                NewTransaction {
                    date: "2026-06-01".into(),
                    description: "X".into(),
                    amount: -1.0,
                    category_id: Some(parent),
                    account_name: None,
                    account_id: None,
                    note: None,
                },
            );
            assert!(res.is_err());
        }
    }

    #[test]
    fn update_transaction_confirms_and_logs_correction() {
        let conn = fresh_db();
        let cat = leaf_cat(&conn);
        let id = insert_tx(&conn, "2026-06-01", "REWE", -10.0, None, false);

        let updated = update_transaction_core(
            &conn,
            TransactionUpdate {
                id: id.clone(),
                category_id: Some(cat.clone()),
                note: Some("groceries".into()),
                ignored: false,
                create_learned_rule: false,
            },
        )
        .unwrap();
        assert_eq!(updated.category_id.as_deref(), Some(cat.as_str()));
        assert!(updated.is_user_confirmed);
        assert!(!updated.needs_review);
        assert_eq!(updated.prediction_source, "manual");

        // A correction row was logged for the category change.
        let corrections: i64 = conn
            .query_row("SELECT COUNT(*) FROM category_corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(corrections, 1);

        // Clearing the category sends the row back to review.
        let cleared = update_transaction_core(
            &conn,
            TransactionUpdate {
                id: id.clone(),
                category_id: None,
                note: None,
                ignored: false,
                create_learned_rule: false,
            },
        )
        .unwrap();
        assert!(cleared.category_id.is_none());
        assert!(cleared.needs_review);
        assert!(!cleared.is_user_confirmed);
    }

    #[test]
    fn update_transaction_rejects_bad_category_and_missing_row() {
        let conn = fresh_db();
        let id = insert_tx(&conn, "2026-06-01", "A", -1.0, None, false);

        let bad = update_transaction_core(
            &conn,
            TransactionUpdate {
                id: id.clone(),
                category_id: Some("nope".into()),
                note: None,
                ignored: false,
                create_learned_rule: false,
            },
        );
        assert!(bad.is_err());

        // Updating a non-existent row with no category change errors as not found.
        let missing = update_transaction_core(
            &conn,
            TransactionUpdate {
                id: "ghost".into(),
                category_id: None,
                note: None,
                ignored: true,
                create_learned_rule: false,
            },
        );
        assert!(missing.is_err());
    }

    #[test]
    fn bulk_set_category_updates_many() {
        let conn = fresh_db();
        let cat = leaf_cat(&conn);
        let a = insert_tx(&conn, "2026-06-01", "A", -1.0, None, false);
        let b = insert_tx(&conn, "2026-06-02", "B", -1.0, None, false);

        assert_eq!(bulk_set_category_core(&conn, vec![], cat.clone()).unwrap(), 0);

        let n = bulk_set_category_core(&conn, vec![a.clone(), b.clone()], cat.clone()).unwrap();
        assert_eq!(n, 2);
        let confirmed: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM transactions WHERE is_user_confirmed = 1 AND category_id = ?1",
                [&cat],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(confirmed, 2);

        assert!(bulk_set_category_core(&conn, vec![a], "nope".into()).is_err());
    }

    #[test]
    fn delete_transactions_removes_rows() {
        let conn = fresh_db();
        let a = insert_tx(&conn, "2026-06-01", "A", -1.0, None, false);
        let b = insert_tx(&conn, "2026-06-02", "B", -1.0, None, false);

        assert_eq!(delete_transactions_core(&conn, vec![]).unwrap(), 0);
        assert_eq!(delete_transactions_core(&conn, vec![a]).unwrap(), 1);
        let remaining = run_filter(&conn, TransactionFilter::default());
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].id, b);
    }
}
