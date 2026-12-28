//! Tags, rule-assigned tags and budget (envelope) tag/account scopes — Slice 5.
//!
//! * `tags` — normalized, case-insensitively unique names.
//! * `transaction_tags` — many-to-many; survives edits and account moves
//!   (rows are keyed by transaction id) and is removed with the transaction.
//! * `rule_tags` — tags a categorization rule assigns. Only the rule that wins
//!   the existing priority/conflict resolution assigns its tags, and assignment
//!   is additive and idempotent (`INSERT OR IGNORE`): reapplying rules never
//!   duplicates a relation and never removes a tag the user set by hand.
//! * `flexible_envelope_tags` / `flexible_envelope_accounts` — the budget scope.
//!   An envelope matches a transaction by category link **or** tag link (OR
//!   semantics, counted once), restricted to its accounts when any are set.

use crate::db::{db_err, new_id, now_iso};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

pub const MAX_TAG_LEN: usize = 40;

pub fn create_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS tags (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL UNIQUE COLLATE NOCASE,
            created_at TEXT NOT NULL
         );
         CREATE TABLE IF NOT EXISTS transaction_tags (
            transaction_id TEXT NOT NULL REFERENCES transactions(id) ON DELETE CASCADE,
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            PRIMARY KEY (transaction_id, tag_id)
         );
         CREATE INDEX IF NOT EXISTS idx_transaction_tags_tag ON transaction_tags(tag_id);
         CREATE TABLE IF NOT EXISTS rule_tags (
            rule_id TEXT NOT NULL REFERENCES categorization_rules(id) ON DELETE CASCADE,
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            PRIMARY KEY (rule_id, tag_id)
         );
         CREATE TABLE IF NOT EXISTS flexible_envelope_tags (
            flexible_envelope_id TEXT NOT NULL REFERENCES flexible_envelopes(id) ON DELETE CASCADE,
            tag_id TEXT NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
            PRIMARY KEY (flexible_envelope_id, tag_id)
         );
         CREATE TABLE IF NOT EXISTS flexible_envelope_accounts (
            flexible_envelope_id TEXT NOT NULL REFERENCES flexible_envelopes(id) ON DELETE CASCADE,
            account_id TEXT NOT NULL REFERENCES accounts(id),
            PRIMARY KEY (flexible_envelope_id, account_id)
         );",
    )
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Tag {
    pub id: String,
    pub name: String,
    pub usage_count: i64,
}

/// Trim, collapse whitespace, reject empty/too long names.
pub fn normalize_tag_name(name: &str) -> Result<String, String> {
    let n = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if n.is_empty() {
        return Err("Tag name cannot be empty.".to_string());
    }
    if n.chars().count() > MAX_TAG_LEN {
        return Err(format!("Tag names are limited to {MAX_TAG_LEN} characters."));
    }
    Ok(n)
}

/// Id of the tag with this name (case-insensitive), creating it if needed.
pub fn ensure_tag(conn: &Connection, name: &str) -> Result<String, String> {
    let name = normalize_tag_name(name)?;
    if let Some(id) = conn
        .query_row("SELECT id FROM tags WHERE name = ?1", [&name], |r| r.get::<_, String>(0))
        .optional()
        .map_err(db_err)?
    {
        return Ok(id);
    }
    let id = new_id();
    conn.execute(
        "INSERT INTO tags (id, name, created_at) VALUES (?1, ?2, ?3)",
        rusqlite::params![id, name, now_iso()],
    )
    .map_err(db_err)?;
    Ok(id)
}

fn ensure_tags(conn: &Connection, names: &[String]) -> Result<Vec<String>, String> {
    let mut ids: Vec<String> = Vec::new();
    for n in names {
        let id = ensure_tag(conn, n)?;
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    Ok(ids)
}

pub fn list_tags_core(conn: &Connection) -> Result<Vec<Tag>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT g.id, g.name, (SELECT COUNT(*) FROM transaction_tags tt WHERE tt.tag_id = g.id)
             FROM tags g ORDER BY g.name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| Ok(Tag { id: r.get(0)?, name: r.get(1)?, usage_count: r.get(2)? }))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

pub fn rename_tag_core(conn: &Connection, id: &str, name: &str) -> Result<(), String> {
    let name = normalize_tag_name(name)?;
    let clash: Option<String> = conn
        .query_row("SELECT id FROM tags WHERE name = ?1 AND id <> ?2", rusqlite::params![name, id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    if clash.is_some() {
        return Err("A tag with this name already exists.".to_string());
    }
    let n = conn
        .execute("UPDATE tags SET name = ?2 WHERE id = ?1", rusqlite::params![id, name])
        .map_err(db_err)?;
    if n == 0 {
        return Err("Tag not found.".to_string());
    }
    Ok(())
}

/// Delete a tag everywhere (transactions, rules, budget scopes).
pub fn delete_tag_core(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM tags WHERE id = ?1", [id]).map_err(db_err)?;
    Ok(())
}

/// Replace the tag set of one transaction.
pub fn set_transaction_tags_core(conn: &Connection, tx_id: &str, names: &[String]) -> Result<(), String> {
    let exists: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM transactions WHERE id = ?1)", [tx_id], |r| r.get::<_, i64>(0))
        .map_err(db_err)?
        != 0;
    if !exists {
        return Err("Transaction not found.".to_string());
    }
    let ids = ensure_tags(conn, names)?;
    conn.execute("DELETE FROM transaction_tags WHERE transaction_id = ?1", [tx_id]).map_err(db_err)?;
    for tid in ids {
        conn.execute(
            "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id, created_at) VALUES (?1, ?2, ?3)",
            rusqlite::params![tx_id, tid, now_iso()],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

/// Add tags to many transactions (idempotent). Returns relations newly created.
pub fn add_tags_core(conn: &Connection, tx_ids: &[String], names: &[String]) -> Result<usize, String> {
    let tag_ids = ensure_tags(conn, names)?;
    let mut added = 0;
    for tx in tx_ids {
        for tid in &tag_ids {
            added += conn
                .execute(
                    "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id, created_at)
                     SELECT ?1, ?2, ?3 WHERE EXISTS(SELECT 1 FROM transactions WHERE id = ?1)",
                    rusqlite::params![tx, tid, now_iso()],
                )
                .map_err(db_err)?;
        }
    }
    Ok(added)
}

pub fn remove_tag_core(conn: &Connection, tx_ids: &[String], tag_id: &str) -> Result<usize, String> {
    let mut n = 0;
    for tx in tx_ids {
        n += conn
            .execute(
                "DELETE FROM transaction_tags WHERE transaction_id = ?1 AND tag_id = ?2",
                rusqlite::params![tx, tag_id],
            )
            .map_err(db_err)?;
    }
    Ok(n)
}

// ---------------------------------------------------------------------------
// Rule tags
// ---------------------------------------------------------------------------

pub fn set_rule_tags_core(conn: &Connection, rule_id: &str, names: &[String]) -> Result<(), String> {
    let ids = ensure_tags(conn, names)?;
    conn.execute("DELETE FROM rule_tags WHERE rule_id = ?1", [rule_id]).map_err(db_err)?;
    for tid in ids {
        conn.execute(
            "INSERT OR IGNORE INTO rule_tags (rule_id, tag_id) VALUES (?1, ?2)",
            rusqlite::params![rule_id, tid],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

pub fn rule_tag_names(conn: &Connection, rule_id: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT g.name FROM rule_tags rt JOIN tags g ON g.id = rt.tag_id
             WHERE rt.rule_id = ?1 ORDER BY g.name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([rule_id], |r| r.get::<_, String>(0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Assign the tags of each transaction's winning rule (the same rule the
/// category pipeline picks). `ids = None` covers every transaction. Idempotent
/// and additive. Returns the number of relations newly created.
pub fn sync_rule_tags(conn: &Connection, ids: Option<&[String]>) -> Result<usize, String> {
    let has_rule_tags: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM rule_tags)", [], |r| r.get::<_, i64>(0))
        .map_err(db_err)?
        != 0;
    if !has_rule_tags {
        return Ok(0);
    }
    let ruleset = crate::categorization::load_ruleset(conn)?;
    let ct = crate::categorization::cat_text(conn);
    let mut stmt = conn
        .prepare(&format!("SELECT t.id, {ct} AS cat_text FROM transactions t"))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    drop(stmt);

    let wanted: Option<std::collections::HashSet<&String>> = ids.map(|v| v.iter().collect());
    let now = now_iso();
    let mut created = 0;
    for (id, text) in rows {
        if let Some(w) = &wanted {
            if !w.contains(&id) {
                continue;
            }
        }
        let Some(m) = ruleset.categorize(&text) else { continue };
        created += conn
            .execute(
                "INSERT OR IGNORE INTO transaction_tags (transaction_id, tag_id, created_at)
                 SELECT ?1, rt.tag_id, ?3 FROM rule_tags rt WHERE rt.rule_id = ?2",
                rusqlite::params![id, m.rule_id, now],
            )
            .map_err(db_err)?;
    }
    Ok(created)
}

// ---------------------------------------------------------------------------
// Envelope (budget) scope
// ---------------------------------------------------------------------------

pub fn set_envelope_scope_core(
    conn: &Connection,
    envelope_id: &str,
    tag_names: &[String],
    account_ids: &[String],
) -> Result<(), String> {
    let exists: bool = conn
        .query_row("SELECT EXISTS(SELECT 1 FROM flexible_envelopes WHERE id = ?1)", [envelope_id], |r| {
            r.get::<_, i64>(0)
        })
        .map_err(db_err)?
        != 0;
    if !exists {
        return Err("Envelope not found.".to_string());
    }
    for a in account_ids {
        let ok: bool = conn
            .query_row("SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1)", [a], |r| r.get::<_, i64>(0))
            .map_err(db_err)?
            != 0;
        if !ok {
            return Err("One of the selected accounts does not exist.".to_string());
        }
    }
    let tag_ids = ensure_tags(conn, tag_names)?;
    conn.execute("DELETE FROM flexible_envelope_tags WHERE flexible_envelope_id = ?1", [envelope_id])
        .map_err(db_err)?;
    conn.execute("DELETE FROM flexible_envelope_accounts WHERE flexible_envelope_id = ?1", [envelope_id])
        .map_err(db_err)?;
    for t in tag_ids {
        conn.execute(
            "INSERT OR IGNORE INTO flexible_envelope_tags (flexible_envelope_id, tag_id) VALUES (?1, ?2)",
            rusqlite::params![envelope_id, t],
        )
        .map_err(db_err)?;
    }
    for a in account_ids {
        conn.execute(
            "INSERT OR IGNORE INTO flexible_envelope_accounts (flexible_envelope_id, account_id) VALUES (?1, ?2)",
            rusqlite::params![envelope_id, a],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn list_tags(state: State<AppState>) -> Result<Vec<Tag>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_tags_core(&conn)
}

#[tauri::command]
pub fn rename_tag(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    rename_tag_core(&conn, &id, &name)
}

#[tauri::command]
pub fn delete_tag(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_tag_core(&conn, &id)
}

#[tauri::command]
pub fn set_transaction_tags(state: State<AppState>, transaction_id: String, tags: Vec<String>) -> Result<(), String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(db_err)?;
    set_transaction_tags_core(&tx, &transaction_id, &tags)?;
    tx.commit().map_err(db_err)
}

#[tauri::command]
pub fn add_tags_to_transactions(state: State<AppState>, ids: Vec<String>, tags: Vec<String>) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(db_err)?;
    let n = add_tags_core(&tx, &ids, &tags)?;
    tx.commit().map_err(db_err)?;
    Ok(n)
}

#[tauri::command]
pub fn remove_tag_from_transactions(state: State<AppState>, ids: Vec<String>, tag_id: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    remove_tag_core(&conn, &ids, &tag_id)
}

#[tauri::command]
pub fn set_envelope_scope(
    state: State<AppState>,
    envelope_id: String,
    tags: Vec<String>,
    account_ids: Vec<String>,
) -> Result<(), String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let tx = conn.transaction().map_err(db_err)?;
    set_envelope_scope_core(&tx, &envelope_id, &tags, &account_ids)?;
    tx.commit().map_err(db_err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::NewRule;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        conn
    }

    fn account(conn: &Connection, name: &str) -> String {
        let id = new_id();
        conn.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance, created_at, updated_at)
             VALUES (?1, ?2, 'checking', 'EUR', 0, 0, ?3, ?3)",
            rusqlite::params![id, name, now_iso()],
        )
        .unwrap();
        id
    }

    fn tx(conn: &Connection, account: &str, desc: &str, amount: f64, cat: Option<&str>) -> String {
        let id = new_id();
        let cat: Option<String> =
            cat.map(|n| conn.query_row("SELECT id FROM categories WHERE name = ?1", [n], |r| r.get(0)).unwrap());
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_id, source_row_hash, ignored, needs_review, created_at, updated_at)
             VALUES (?1, '2026-06-10', ?2, ?3, 'x', ?4, ?5, ?6, 0, 0, ?7, ?7)",
            rusqlite::params![id, desc, amount, cat, account, new_id(), now_iso()],
        )
        .unwrap();
        id
    }

    fn envelope(conn: &Connection, cats: &[&str]) -> String {
        let id = new_id();
        conn.execute(
            "INSERT OR IGNORE INTO budget_periods (id, year, month, name, expected_income, created_at, updated_at)
             VALUES (?1, 2026, 6, 'Juni', 0, ?2, ?2)",
            rusqlite::params![new_id(), now_iso()],
        )
        .unwrap();
        let period: String = conn
            .query_row("SELECT id FROM budget_periods WHERE year = 2026 AND month = 6", [], |r| r.get(0))
            .unwrap();
        conn.execute(
            "INSERT INTO flexible_envelopes (id, budget_period_id, name, planned_amount, sort_order, is_buffer, created_at, updated_at)
             VALUES (?1, ?2, 'E', 100, 0, 0, ?3, ?3)",
            rusqlite::params![id, period, now_iso()],
        )
        .unwrap();
        for c in cats {
            let cid: String = conn.query_row("SELECT id FROM categories WHERE name = ?1", [c], |r| r.get(0)).unwrap();
            conn.execute(
                "INSERT INTO flexible_envelope_categories (flexible_envelope_id, category_id, created_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![id, cid, now_iso()],
            )
            .unwrap();
        }
        id
    }

    /// Drill-down total; asserted equal to the headline "spent" figure.
    fn spent(conn: &Connection, env: &str) -> f64 {
        let list = crate::plan::envelope_transactions_core(conn, "2026-06", env).unwrap();
        let total: f64 = list.iter().filter(|t| t.direction == "expense").map(|t| t.amount.abs()).sum();
        assert_eq!(total, crate::plan::envelope_spent(conn, "2026-06", env).unwrap());
        total
    }

    #[test]
    fn income_categories_count_as_inflow_once_per_budget_and_not_as_spending() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let inc: String = conn
            .query_row("SELECT name FROM categories WHERE type = 'income' LIMIT 1", [], |r| r.get(0))
            .unwrap();
        let env1 = envelope(&conn, &[inc.as_str(), "Groceries"]);
        // Second budget sharing the income category counts the same inflow again.
        let env2 = {
            let id = new_id();
            let period: String = conn.query_row("SELECT id FROM budget_periods LIMIT 1", [], |r| r.get(0)).unwrap();
            conn.execute(
                "INSERT INTO flexible_envelopes (id, budget_period_id, name, planned_amount, sort_order, is_buffer, created_at, updated_at)
                 VALUES (?1, ?2, 'I', 500, 1, 0, ?3, ?3)",
                rusqlite::params![id, period, now_iso()],
            )
            .unwrap();
            let cid: String = conn.query_row("SELECT id FROM categories WHERE name = ?1", [inc.as_str()], |r| r.get(0)).unwrap();
            conn.execute(
                "INSERT INTO flexible_envelope_categories (flexible_envelope_id, category_id, created_at) VALUES (?1, ?2, ?3)",
                rusqlite::params![id, cid, now_iso()],
            )
            .unwrap();
            id
        };
        tx(&conn, &a, "salary", 300.0, Some(inc.as_str()));
        tx(&conn, &a, "food", -25.0, Some("Groceries"));

        assert_eq!(crate::plan::envelope_received(&conn, "2026-06", &env1).unwrap(), 300.0);
        assert_eq!(crate::plan::envelope_received(&conn, "2026-06", &env2).unwrap(), 300.0);
        assert_eq!(spent(&conn, &env1), 25.0); // inflow is not consumption
        assert_eq!(spent(&conn, &env2), 0.0);
        let list = crate::plan::envelope_transactions_core(&conn, "2026-06", &env1).unwrap();
        assert_eq!(list.iter().filter(|t| t.direction == "income").count(), 1);
    }

    #[test]
    fn fixed_savings_and_payments_accept_several_categories_counted_once() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let cid = |n: &str| -> String { conn.query_row("SELECT id FROM categories WHERE name = ?1", [n], |r| r.get(0)).unwrap() };
        let (g, e) = (cid("Groceries"), cid("Eating Out"));
        let period = {
            envelope(&conn, &[]);
            conn.query_row::<String, _, _>("SELECT id FROM budget_periods WHERE year = 2026 AND month = 6", [], |r| r.get(0)).unwrap()
        };
        let fixed = new_id();
        conn.execute(
            "INSERT INTO fixed_commitments (id, budget_period_id, name, planned_amount, frequency, is_active, created_at, updated_at)
             VALUES (?1, ?2, 'F', 100, 'monthly', 1, ?3, ?3)",
            rusqlite::params![fixed, period, now_iso()],
        )
        .unwrap();
        crate::multicat::set_item_categories_core(&conn, "fixed", &fixed, &[g.clone(), e.clone(), g.clone()]).unwrap();
        tx(&conn, &a, "a", -10.0, Some("Groceries"));
        tx(&conn, &a, "b", -5.0, Some("Eating Out"));
        let ids = vec![g.clone(), e.clone()];
        assert_eq!(crate::multicat::spent(&conn, "2026-06", &ids, true).unwrap(), 15.0);
        assert_eq!(crate::multicat::spent(&conn, "2026-06", &[], true).unwrap(), 0.0);
        // Legacy column mirrors the first category; the set has no duplicates.
        let first: Option<String> = conn.query_row("SELECT linked_category_id FROM fixed_commitments WHERE id = ?1", [&fixed], |r| r.get(0)).unwrap();
        assert_eq!(first, Some(g));
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM item_categories WHERE item_id = ?1", [&fixed], |r| r.get(0)).unwrap();
        assert_eq!(n, 2);
        crate::multicat::set_item_categories_core(&conn, "fixed", &fixed, &[]).unwrap();
        let none: Option<String> = conn.query_row("SELECT linked_category_id FROM fixed_commitments WHERE id = ?1", [&fixed], |r| r.get(0)).unwrap();
        assert!(none.is_none());
        assert!(crate::multicat::set_item_categories_core(&conn, "bogus", &fixed, &[]).is_err());
    }

    #[test]
    fn tag_names_are_case_insensitive_and_normalized() {
        let conn = fresh_db();
        let a = ensure_tag(&conn, "  Urlaub   2026 ").unwrap();
        assert_eq!(ensure_tag(&conn, "urlaub 2026").unwrap(), a);
        assert!(ensure_tag(&conn, "   ").is_err());
        assert!(ensure_tag(&conn, &"x".repeat(41)).is_err());
        assert_eq!(list_tags_core(&conn).unwrap().len(), 1);
    }

    #[test]
    fn budget_matrix_or_matching_counts_once() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Zweit");
        let env = envelope(&conn, &["Groceries"]);

        let _cat_only = tx(&conn, &a, "c", -10.0, Some("Groceries"));
        let tag_only = tx(&conn, &a, "t", -20.0, Some("Eating Out"));
        let both = tx(&conn, &a, "b", -40.0, Some("Groceries"));
        let _other = tx(&conn, &a, "o", -80.0, Some("Eating Out"));
        let _refund = tx(&conn, &a, "r", 5.0, Some("Groceries"));
        add_tags_core(&conn, &[tag_only.clone(), both.clone()], &["Urlaub".to_string()]).unwrap();
        // Two linked tags on one transaction must not double-count.
        add_tags_core(&conn, &[both.clone()], &["Geschenk".to_string()]).unwrap();
        set_envelope_scope_core(&conn, &env, &["Urlaub".to_string(), "Geschenk".to_string()], &[]).unwrap();

        assert_eq!(spent(&conn, &env), 10.0 + 20.0 + 40.0);
        let list = crate::plan::envelope_transactions_core(&conn, "2026-06", &env).unwrap();
        assert_eq!(list.iter().find(|t| t.id == both).unwrap().matched_by, "both");
        assert_eq!(list.iter().find(|t| t.id == tag_only).unwrap().matched_by, "tag");

        // Account scope restricts both category and tag matches.
        let tag_b = tx(&conn, &b, "tb", -7.0, None);
        add_tags_core(&conn, &[tag_b], &["Urlaub".to_string()]).unwrap();
        assert_eq!(spent(&conn, &env), 77.0);
        set_envelope_scope_core(&conn, &env, &["Urlaub".to_string()], &[b.clone()]).unwrap();
        assert_eq!(spent(&conn, &env), 7.0);
        set_envelope_scope_core(&conn, &env, &["Urlaub".to_string()], &[]).unwrap();
        assert_eq!(spent(&conn, &env), 77.0);
    }

    #[test]
    fn linked_transfers_never_count_in_tag_budgets() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Zweit");
        let env = envelope(&conn, &[]);
        let out = tx(&conn, &a, "out", -500.0, None);
        let inn = tx(&conn, &b, "in", 500.0, None);
        add_tags_core(&conn, &[out.clone(), inn.clone()], &["Urlaub".to_string()]).unwrap();
        set_envelope_scope_core(&conn, &env, &["Urlaub".to_string()], &[]).unwrap();
        assert_eq!(spent(&conn, &env), 500.0);
        crate::transfers::link_core(&conn, &out, &inn).unwrap();
        assert_eq!(spent(&conn, &env), 0.0);
        crate::transfers::unlink_core(&conn, &out).unwrap();
        assert_eq!(spent(&conn, &env), 500.0);
    }

    /// Several categories + tags in one budget are OR-ed and count a transaction
    /// once; the same category/tag in several budgets counts once in EACH.
    #[test]
    fn multiple_categories_count_once_per_budget_and_once_in_every_budget() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let multi = envelope(&conn, &["Groceries", "Eating Out"]);
        let tags_only = envelope(&conn, &[]);
        let other = envelope(&conn, &["Groceries"]);
        for env in [&multi, &tags_only] {
            set_envelope_scope_core(&conn, env, &["Urlaub".to_string(), "Familie".to_string()], &[]).unwrap();
        }
        // Matches via category only.
        tx(&conn, &a, "nur-kategorie", -10.0, Some("Eating Out"));
        // Matches Groceries AND both tags: still 30 once in `multi`.
        let both = tx(&conn, &a, "alles", -30.0, Some("Groceries"));
        add_tags_core(&conn, &[both.clone()], &["Urlaub".to_string(), "Familie".to_string()]).unwrap();
        // Tag only, no category.
        let t = tx(&conn, &a, "nur-tag", -5.0, None);
        add_tags_core(&conn, &[t], &["Familie".to_string()]).unwrap();

        assert_eq!(spent(&conn, &multi), 45.0);
        assert_eq!(spent(&conn, &tags_only), 35.0); // 30 + 5, never 30 twice
        assert_eq!(spent(&conn, &other), 30.0); // shared category: counts here too
    }

    #[test]
    fn refunds_do_not_reduce_budgets_and_sidebar_scope_does_not_change_progress() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Zweit");
        let env = envelope(&conn, &["Groceries"]);
        tx(&conn, &a, "kauf", -40.0, Some("Groceries"));
        tx(&conn, &b, "kauf2", -10.0, Some("Groceries"));
        // Documented semantics: a refund (positive amount) is not counted.
        tx(&conn, &a, "erstattung", 15.0, Some("Groceries"));
        assert_eq!(spent(&conn, &env), 50.0);
        // The sidebar account view never mutates official budget progress.
        let _g = crate::scope::enter(Some(&b));
        assert_eq!(spent(&conn, &env), 50.0);
    }

    #[test]
    fn rule_tags_are_idempotent_additive_and_winner_only() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let groceries: String =
            conn.query_row("SELECT id FROM categories WHERE name = 'Groceries'", [], |r| r.get(0)).unwrap();
        let mk = |pattern: &str, priority: i64, tags: &[&str]| {
            crate::rules::create_rule_core(
                &conn,
                NewRule {
                    pattern: pattern.into(),
                    match_type: "contains".into(),
                    category_id: groceries.clone(),
                    priority,
                    note: None,
                    tags: tags.iter().map(|s| s.to_string()).collect(),
                },
            )
            .unwrap()
        };
        mk("rewe", 10, &["Lebensmittel"]);
        mk("rewe markt", 50, &["Wocheneinkauf"]); // higher priority wins
        let t = tx(&conn, &a, "REWE MARKT Berlin", -12.0, None);
        let manual = tx(&conn, &a, "REWE sonst", -3.0, None);
        add_tags_core(&conn, &[manual.clone()], &["Handarbeit".to_string()]).unwrap();

        let n1 = sync_rule_tags(&conn, None).unwrap();
        let n2 = sync_rule_tags(&conn, None).unwrap();
        assert!(n1 >= 2);
        assert_eq!(n2, 0, "re-running must not create duplicates");

        let names = |id: &str| -> Vec<String> {
            let mut s = conn
                .prepare("SELECT g.name FROM transaction_tags tt JOIN tags g ON g.id = tt.tag_id WHERE tt.transaction_id = ?1 ORDER BY g.name")
                .unwrap();
            s.query_map([id], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect()
        };
        assert_eq!(names(&t), vec!["Wocheneinkauf".to_string()]); // winner only
        // Hand-set tags survive, the rule tag is added on top.
        assert_eq!(names(&manual), vec!["Handarbeit".to_string(), "Lebensmittel".to_string()]);
    }

    #[test]
    fn deleting_a_tag_or_transaction_cleans_relations() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let t = tx(&conn, &a, "x", -1.0, None);
        set_transaction_tags_core(&conn, &t, &["A".to_string(), "a".to_string(), "B".to_string()]).unwrap();
        let tags = list_tags_core(&conn).unwrap();
        assert_eq!(tags.len(), 2);
        delete_tag_core(&conn, &tags[0].id).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM transaction_tags", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1);
        conn.execute("DELETE FROM transactions WHERE id = ?1", [&t]).unwrap();
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM transaction_tags", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }
}
