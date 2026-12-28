//! Several categories per budget item (fixed commitment, savings allocation,
//! planned payment). `item_categories` is the source of truth; the legacy
//! single `linked_category_id`/`category_id` column mirrors the first selected
//! category so older code paths, copying and exports keep working. A
//! transaction is counted once per item no matter how many of the item's
//! categories match it; the same category may belong to several items.

use rusqlite::{Connection, OptionalExtension};
use tauri::State;

use crate::db::{db_err, now_iso};
use crate::AppState;

pub const SEP: char = '\u{1f}';

pub fn create_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS item_categories (
            kind TEXT NOT NULL CHECK (kind IN ('fixed','savings','payment')),
            item_id TEXT NOT NULL,
            category_id TEXT NOT NULL REFERENCES categories(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            PRIMARY KEY (kind, item_id, category_id)
        );
        CREATE INDEX IF NOT EXISTS idx_item_categories_item ON item_categories(kind, item_id);",
    )?;
    let now = now_iso();
    for (kind, table, col) in [
        ("fixed", "fixed_commitments", "linked_category_id"),
        ("savings", "savings_allocations", "linked_category_id"),
        ("payment", "planned_payments", "category_id"),
    ] {
        conn.execute(
            &format!(
                "INSERT OR IGNORE INTO item_categories (kind, item_id, category_id, created_at)
                 SELECT '{kind}', id, {col}, ?1 FROM {table} WHERE {col} IS NOT NULL"
            ),
            [&now],
        )?;
    }
    Ok(())
}

/// SQL scalar subquery: ids of the item's categories joined by SEP, falling
/// back to the legacy column when no rows exist yet.
pub fn ids_expr(kind: &str, item: &str, legacy: &str) -> String {
    format!(
        "COALESCE((SELECT group_concat(category_id, char(31)) FROM
            (SELECT category_id FROM item_categories WHERE kind = '{kind}' AND item_id = {item} ORDER BY rowid)), {legacy})"
    )
}

pub fn names_expr(kind: &str, item: &str, legacy_name: &str) -> String {
    format!(
        "COALESCE((SELECT group_concat(name, char(31)) FROM
            (SELECT c2.name AS name FROM item_categories ic JOIN categories c2 ON c2.id = ic.category_id
             WHERE ic.kind = '{kind}' AND ic.item_id = {item} ORDER BY ic.rowid)), {legacy_name})"
    )
}

pub fn split(v: Option<String>) -> Vec<String> {
    v.map(|s| s.split(SEP).filter(|x| !x.is_empty()).map(str::to_string).collect()).unwrap_or_default()
}

/// Copy the category set of one item to another (plan copying).
pub fn copy_item(conn: &Connection, kind: &str, from_id: &str, to_id: &str) -> Result<(), String> {
    conn.execute(
        "INSERT OR IGNORE INTO item_categories (kind, item_id, category_id, created_at)
         SELECT kind, ?3, category_id, ?4 FROM item_categories WHERE kind = ?1 AND item_id = ?2",
        rusqlite::params![kind, from_id, to_id, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// "(?N,?N+1,...)" list for `ids`, parameters starting at index `first`.
fn placeholders(first: usize, n: usize) -> String {
    (0..n).map(|i| format!("?{}", first + i)).collect::<Vec<_>>().join(",")
}

/// Confirmed spend across `ids` (a category or its parent matches), counted
/// once per transaction. `expense_only`: respects counts_as_expense (fixed
/// commitments); otherwise any outgoing money (savings transfers).
pub fn spent(conn: &Connection, month: &str, ids: &[String], expense_only: bool) -> Result<f64, String> {
    if ids.is_empty() {
        return Ok(0.0);
    }
    let list = placeholders(2, ids.len());
    let flag = if expense_only { "AND c.counts_as_expense = 1" } else { "" };
    let sql = format!(
        "SELECT COALESCE(SUM(ABS(t.amount)), 0)
         FROM transactions t JOIN categories c ON c.id = t.category_id
         WHERE (t.category_id IN ({list}) OR c.parent_id IN ({list}))
           AND substr(t.date, 1, 7) = ?1
           AND t.amount < 0 AND t.ignored = 0 AND t.needs_review = 0 {flag}
           AND t.id NOT IN (SELECT transaction_id FROM transfer_members)"
    );
    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&month];
    for id in ids {
        params.push(id);
    }
    conn.query_row(&sql, params.as_slice(), |r| r.get(0)).map_err(db_err)
}

fn table_of(kind: &str) -> Result<(&'static str, &'static str), String> {
    match kind {
        "fixed" => Ok(("fixed_commitments", "linked_category_id")),
        "savings" => Ok(("savings_allocations", "linked_category_id")),
        "payment" => Ok(("planned_payments", "category_id")),
        other => Err(format!("Unknown budget item kind '{other}'.")),
    }
}

pub fn set_item_categories_core(conn: &Connection, kind: &str, item_id: &str, category_ids: &[String]) -> Result<(), String> {
    let (table, col) = table_of(kind)?;
    let exists: Option<i64> = conn
        .query_row(&format!("SELECT 1 FROM {table} WHERE id = ?1"), [item_id], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    if exists.is_none() {
        return Err("Budget item not found.".to_string());
    }
    let mut unique: Vec<&String> = Vec::new();
    for id in category_ids {
        if !unique.contains(&id) {
            let ok: Option<i64> = conn
                .query_row("SELECT 1 FROM categories WHERE id = ?1", [id], |r| r.get(0))
                .optional()
                .map_err(db_err)?;
            if ok.is_none() {
                return Err("Unknown category.".to_string());
            }
            unique.push(id);
        }
    }
    conn.execute("DELETE FROM item_categories WHERE kind = ?1 AND item_id = ?2", rusqlite::params![kind, item_id])
        .map_err(db_err)?;
    for id in &unique {
        conn.execute(
            "INSERT INTO item_categories (kind, item_id, category_id, created_at) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![kind, item_id, id, now_iso()],
        )
        .map_err(db_err)?;
    }
    conn.execute(
        &format!("UPDATE {table} SET {col} = ?2 WHERE id = ?1"),
        rusqlite::params![item_id, unique.first().map(|s| s.as_str())],
    )
    .map_err(db_err)?;
    Ok(())
}

#[tauri::command]
pub fn set_item_categories(state: State<AppState>, kind: String, item_id: String, category_ids: Vec<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_item_categories_core(&conn, &kind, &item_id, &category_ids)
}
