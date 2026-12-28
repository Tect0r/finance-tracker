//! Internal transfers between the user's own accounts (multi-account upgrade, Slice 4).
//!
//! A transfer is an explicit link between exactly two existing transactions on
//! *different* accounts: one outflow (amount < 0) and one inflow (amount > 0) of
//! equal size. Both transactions are preserved. While linked they:
//!
//! * are excluded from income, expense, category, budget and planned-payment
//!   calculations (every such query uses [`NOT_TRANSFER`] / the
//!   `transfer_members` view), so the aggregate view nets to zero;
//! * still appear in each account's own transaction list and flow
//!   ([`account_flows`]).
//!
//! Nothing is ever linked automatically: [`suggest_transfer_pairs`] only
//! proposes candidates and the user confirms each one.

use crate::db::{db_err, new_id, now_iso};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

/// SQL predicate (alias `t`) that is true for transactions that are **not** part
/// of a linked transfer. Add to every income/expense/budget aggregate.
pub const NOT_TRANSFER: &str = "t.id NOT IN (SELECT transaction_id FROM transfer_members)";

/// Largest allowed difference between the two sides of a manually linked pair.
const AMOUNT_EPSILON: f64 = 0.005;
/// Date window (days) for suggested pairs.
const SUGGEST_WINDOW_DAYS: i64 = 4;

/// Create the `transfer_links` table and the `transfer_members` view.
pub fn create_schema(conn: &Connection) -> rusqlite::Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS transfer_links (
            id TEXT PRIMARY KEY,
            out_transaction_id TEXT NOT NULL UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
            in_transaction_id TEXT NOT NULL UNIQUE REFERENCES transactions(id) ON DELETE CASCADE,
            created_at TEXT NOT NULL,
            CHECK (out_transaction_id <> in_transaction_id)
         );
         CREATE VIEW IF NOT EXISTS transfer_members AS
            SELECT out_transaction_id AS transaction_id, id AS link_id FROM transfer_links
            UNION ALL
            SELECT in_transaction_id AS transaction_id, id AS link_id FROM transfer_links;",
    )
}

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferSide {
    pub transaction_id: String,
    pub account_id: String,
    pub account_name: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferLink {
    pub id: String,
    pub out: TransferSide,
    pub into: TransferSide,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TransferSuggestion {
    pub out: TransferSide,
    pub into: TransferSide,
    pub day_distance: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountFlow {
    pub account_id: String,
    pub account_name: String,
    pub is_archived: bool,
    /// Real income (counts_as_income, not a transfer).
    pub income: f64,
    /// Real expenses as a positive number (counts_as_expense, not a transfer).
    pub expenses: f64,
    /// Money received from own accounts via linked transfers.
    pub transfers_in: f64,
    /// Money sent to own accounts via linked transfers (positive number).
    pub transfers_out: f64,
    /// Sum of every non-ignored transaction on the account (what the balance
    /// really moved by), transfers included.
    pub net_flow: f64,
}

// ---------------------------------------------------------------------------
// Core
// ---------------------------------------------------------------------------

struct TxInfo {
    id: String,
    account_id: String,
    amount: f64,
}

fn load_tx(conn: &Connection, id: &str) -> Result<TxInfo, String> {
    conn.query_row(
        "SELECT id, account_id, amount FROM transactions WHERE id = ?1",
        [id],
        |r| Ok(TxInfo { id: r.get(0)?, account_id: r.get(1)?, amount: r.get(2)? }),
    )
    .optional()
    .map_err(db_err)?
    .ok_or_else(|| "Transaction not found.".to_string())
}

fn is_linked(conn: &Connection, id: &str) -> Result<bool, String> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM transfer_members WHERE transaction_id = ?1)",
        [id],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n != 0)
    .map_err(db_err)
}

/// Link two transactions as an internal transfer. The order of the arguments
/// does not matter; the outflow/inflow side is derived from the sign.
pub fn link_core(conn: &Connection, a: &str, b: &str) -> Result<String, String> {
    if a == b {
        return Err("A transaction cannot be linked to itself.".to_string());
    }
    let ta = load_tx(conn, a)?;
    let tb = load_tx(conn, b)?;
    let (out, into) = if ta.amount < 0.0 && tb.amount > 0.0 {
        (ta, tb)
    } else if tb.amount < 0.0 && ta.amount > 0.0 {
        (tb, ta)
    } else {
        return Err("A transfer needs one outgoing (negative) and one incoming (positive) transaction.".to_string());
    };
    if out.account_id == into.account_id {
        return Err("Both transactions are on the same account. A transfer connects two different accounts.".to_string());
    }
    if (out.amount.abs() - into.amount).abs() > AMOUNT_EPSILON {
        return Err(format!(
            "The amounts differ ({:.2} out, {:.2} in). Only transactions of equal size can be linked.",
            out.amount.abs(),
            into.amount
        ));
    }
    if is_linked(conn, &out.id)? || is_linked(conn, &into.id)? {
        return Err("One of the transactions is already part of a transfer. Unlink it first.".to_string());
    }
    let id = new_id();
    conn.execute(
        "INSERT INTO transfer_links (id, out_transaction_id, in_transaction_id, created_at)
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![id, out.id, into.id, now_iso()],
    )
    .map_err(db_err)?;
    Ok(id)
}

/// Remove a link. `id` may be the link id or the id of either transaction.
/// Both transactions stay untouched. Returns the number of links removed.
pub fn unlink_core(conn: &Connection, id: &str) -> Result<usize, String> {
    conn.execute(
        "DELETE FROM transfer_links
         WHERE id = ?1 OR out_transaction_id = ?1 OR in_transaction_id = ?1",
        [id],
    )
    .map_err(db_err)
}

const SIDE_SELECT: &str = "SELECT t.id, t.account_id, a.name, t.date,
        COALESCE(t.enriched_description, t.description), t.amount
     FROM transactions t JOIN accounts a ON a.id = t.account_id";

fn side(r: &rusqlite::Row, o: usize) -> rusqlite::Result<TransferSide> {
    Ok(TransferSide {
        transaction_id: r.get(o)?,
        account_id: r.get(o + 1)?,
        account_name: r.get(o + 2)?,
        date: r.get(o + 3)?,
        description: r.get(o + 4)?,
        amount: r.get(o + 5)?,
    })
}

/// All linked transfers, newest first. With `account_id`, only transfers that
/// touch that account (as source or target).
pub fn list_core(conn: &Connection, account_id: Option<&str>) -> Result<Vec<TransferLink>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT l.id, l.created_at,
                    o.id, o.account_id, oa.name, o.date, COALESCE(o.enriched_description, o.description), o.amount,
                    i.id, i.account_id, ia.name, i.date, COALESCE(i.enriched_description, i.description), i.amount
             FROM transfer_links l
             JOIN transactions o ON o.id = l.out_transaction_id
             JOIN accounts oa ON oa.id = o.account_id
             JOIN transactions i ON i.id = l.in_transaction_id
             JOIN accounts ia ON ia.id = i.account_id
             WHERE (?1 IS NULL OR o.account_id = ?1 OR i.account_id = ?1)
             ORDER BY o.date DESC, l.created_at DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([account_id], |r| {
            Ok(TransferLink {
                id: r.get(0)?,
                created_at: r.get(1)?,
                out: side(r, 2)?,
                into: side(r, 8)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn days_between(a: &str, b: &str) -> Option<i64> {
    let pa = chrono::NaiveDate::parse_from_str(a.get(..10)?, "%Y-%m-%d").ok()?;
    let pb = chrono::NaiveDate::parse_from_str(b.get(..10)?, "%Y-%m-%d").ok()?;
    Some((pa - pb).num_days().abs())
}

/// Propose unlinked pairs: opposite signs, equal absolute amount, different
/// accounts, dates within a few days. Never links anything by itself.
pub fn suggest_core(conn: &Connection, limit: usize) -> Result<Vec<TransferSuggestion>, String> {
    let sql = format!(
        "{SIDE_SELECT} WHERE t.ignored = 0 AND {NOT_TRANSFER} AND t.amount {{op}} 0 ORDER BY t.date"
    );
    let outs: Vec<TransferSide> = conn
        .prepare(&sql.replace("{op}", "<"))
        .map_err(db_err)?
        .query_map([], |r| side(r, 0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)?;
    let ins: Vec<TransferSide> = conn
        .prepare(&sql.replace("{op}", ">"))
        .map_err(db_err)?
        .query_map([], |r| side(r, 0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<_>>()
        .map_err(db_err)?;

    let mut out: Vec<TransferSuggestion> = Vec::new();
    for o in &outs {
        for i in &ins {
            if o.account_id == i.account_id || (o.amount.abs() - i.amount).abs() > AMOUNT_EPSILON {
                continue;
            }
            if let Some(d) = days_between(&o.date, &i.date) {
                if d <= SUGGEST_WINDOW_DAYS {
                    out.push(TransferSuggestion { out: clone_side(o), into: clone_side(i), day_distance: d });
                }
            }
        }
    }
    out.sort_by(|a, b| {
        a.day_distance
            .cmp(&b.day_distance)
            .then_with(|| b.out.date.cmp(&a.out.date))
    });
    out.truncate(limit);
    Ok(out)
}

fn clone_side(s: &TransferSide) -> TransferSide {
    TransferSide {
        transaction_id: s.transaction_id.clone(),
        account_id: s.account_id.clone(),
        account_name: s.account_name.clone(),
        date: s.date.clone(),
        description: s.description.clone(),
        amount: s.amount,
    }
}

/// Per-account flow for a month (`YYYY-MM`) or all time (`None`). Independent
/// of the sidebar selection: one row per account, so transfers are visible on
/// both sides while the sum of `transfers_in - transfers_out` is zero.
pub fn account_flows_core(conn: &Connection, month: Option<&str>) -> Result<Vec<AccountFlow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT a.id, a.name, a.is_archived,
                COALESCE(SUM(CASE WHEN m.transaction_id IS NULL AND COALESCE(c.counts_as_income, 0) = 1 AND t.amount > 0
                                  THEN t.amount ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN m.transaction_id IS NULL AND COALESCE(c.counts_as_expense, 0) = 1 AND t.amount < 0
                                  THEN -t.amount ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN m.transaction_id IS NOT NULL AND t.amount > 0 THEN t.amount ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN m.transaction_id IS NOT NULL AND t.amount < 0 THEN -t.amount ELSE 0 END), 0),
                COALESCE(SUM(t.amount), 0)
             FROM accounts a
             LEFT JOIN transactions t
                    ON t.account_id = a.id AND t.ignored = 0
                   AND (?1 IS NULL OR substr(t.date, 1, 7) = ?1)
             LEFT JOIN categories c ON c.id = t.category_id
             LEFT JOIN transfer_members m ON m.transaction_id = t.id
             GROUP BY a.id
             ORDER BY a.sort_order, a.name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([month], |r| {
            Ok(AccountFlow {
                account_id: r.get(0)?,
                account_name: r.get(1)?,
                is_archived: r.get::<_, i64>(2)? != 0,
                income: r.get(3)?,
                expenses: r.get(4)?,
                transfers_in: r.get(5)?,
                transfers_out: r.get(6)?,
                net_flow: r.get(7)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn link_transfer(state: State<AppState>, transaction_a: String, transaction_b: String) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    link_core(&conn, &transaction_a, &transaction_b)
}

#[tauri::command]
pub fn unlink_transfer(state: State<AppState>, id: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    unlink_core(&conn, &id)
}

#[tauri::command]
pub fn list_transfers(state: State<AppState>, account_id: Option<String>) -> Result<Vec<TransferLink>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_core(&conn, account_id.as_deref())
}

#[tauri::command]
pub fn suggest_transfers(state: State<AppState>, limit: Option<usize>) -> Result<Vec<TransferSuggestion>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    suggest_core(&conn, limit.unwrap_or(50))
}

#[tauri::command]
pub fn account_flows(state: State<AppState>, month: Option<String>) -> Result<Vec<AccountFlow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    account_flows_core(&conn, month.as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    fn tx_on(conn: &Connection, account: &str, date: &str, amount: f64, category: Option<&str>) -> String {
        let id = new_id();
        let cat: Option<String> = category.map(|n| {
            conn.query_row("SELECT id FROM categories WHERE name = ?1", [n], |r| r.get(0)).unwrap()
        });
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_id, source_row_hash, ignored, needs_review, created_at, updated_at)
             VALUES (?1, ?2, 'x', ?3, 'x', ?4, ?5, ?6, 0, 0, ?7, ?7)",
            rusqlite::params![id, date, amount, cat, account, new_id(), now_iso()],
        )
        .unwrap();
        id
    }

    #[test]
    fn links_validate_and_unlink_restores() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, None);
        let inn = tx_on(&conn, &b, "2026-06-03", 500.0, None);
        let same_acct = tx_on(&conn, &a, "2026-06-03", 500.0, None);
        let other_amount = tx_on(&conn, &b, "2026-06-03", 400.0, None);
        let out2 = tx_on(&conn, &a, "2026-06-03", -10.0, None);

        assert!(link_core(&conn, &out, &out2).unwrap_err().contains("one outgoing"));
        assert!(link_core(&conn, &out, &same_acct).unwrap_err().contains("same account"));
        assert!(link_core(&conn, &out, &other_amount).unwrap_err().contains("differ"));
        assert!(link_core(&conn, &out, &out).is_err());

        // Argument order does not matter.
        let link = link_core(&conn, &inn, &out).unwrap();
        assert!(link_core(&conn, &out, &inn).unwrap_err().contains("already"));
        let listed = list_core(&conn, None).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].out.transaction_id, out);
        assert_eq!(listed[0].into.transaction_id, inn);
        assert_eq!(list_core(&conn, Some(&b)).unwrap().len(), 1);
        assert_eq!(list_core(&conn, Some("nobody")).unwrap().len(), 0);

        assert_eq!(unlink_core(&conn, &link).unwrap(), 1);
        assert!(list_core(&conn, None).unwrap().is_empty());
        // Both transactions survive; unlink by transaction id also works.
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 5);
        link_core(&conn, &out, &inn).unwrap();
        assert_eq!(unlink_core(&conn, &inn).unwrap(), 1);
    }

    #[test]
    fn deleting_a_transaction_removes_its_link() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, None);
        let inn = tx_on(&conn, &b, "2026-06-03", 500.0, None);
        link_core(&conn, &out, &inn).unwrap();
        conn.execute("DELETE FROM transactions WHERE id = ?1", [&out]).unwrap();
        assert!(list_core(&conn, None).unwrap().is_empty());
    }

    #[test]
    fn flows_show_both_sides_and_net_to_zero() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        tx_on(&conn, &a, "2026-06-01", 2000.0, Some("Salary"));
        tx_on(&conn, &a, "2026-06-02", -200.0, Some("Groceries"));
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, Some("Groceries")); // mis-categorised transfer
        let inn = tx_on(&conn, &b, "2026-06-03", 500.0, None);
        link_core(&conn, &out, &inn).unwrap();

        let flows = account_flows_core(&conn, Some("2026-06")).unwrap();
        let fa = flows.iter().find(|f| f.account_id == a).unwrap();
        let fb = flows.iter().find(|f| f.account_id == b).unwrap();
        assert_eq!((fa.income, fa.expenses), (2000.0, 200.0)); // transfer not an expense
        assert_eq!((fa.transfers_out, fa.transfers_in), (500.0, 0.0));
        assert_eq!(fa.net_flow, 1300.0); // the balance really moved by the transfer
        assert_eq!((fb.income, fb.expenses, fb.transfers_in, fb.net_flow), (0.0, 0.0, 500.0, 500.0));
        let total_in: f64 = flows.iter().map(|f| f.transfers_in).sum();
        let total_out: f64 = flows.iter().map(|f| f.transfers_out).sum();
        assert_eq!(total_in, total_out);
        assert!(account_flows_core(&conn, Some("2026-07")).unwrap().iter().all(|f| f.net_flow == 0.0));
    }

    #[test]
    fn suggestions_are_proposals_only() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, None);
        let inn = tx_on(&conn, &b, "2026-06-05", 500.0, None);
        tx_on(&conn, &b, "2026-06-20", 500.0, None); // too far away
        tx_on(&conn, &a, "2026-06-03", 500.0, None); // same account
        let s = suggest_core(&conn, 10).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].out.transaction_id, out);
        assert_eq!(s[0].into.transaction_id, inn);
        assert_eq!(s[0].day_distance, 2);
        assert!(list_core(&conn, None).unwrap().is_empty()); // nothing auto-linked
        link_core(&conn, &out, &inn).unwrap();
        assert!(suggest_core(&conn, 10).unwrap().is_empty());
    }

    #[test]
    fn linked_transfer_is_excluded_from_reports_and_unlink_restores() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        tx_on(&conn, &a, "2026-06-01", 2000.0, Some("Salary"));
        tx_on(&conn, &a, "2026-06-02", -200.0, Some("Groceries"));
        // A transfer that was categorised as a normal expense / income.
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, Some("Groceries"));
        let inn = tx_on(&conn, &b, "2026-06-03", 500.0, Some("Salary"));

        let o = crate::reports::overview(&conn, "2026-06").unwrap();
        assert_eq!((o.income, o.expenses), (2500.0, 700.0));

        let link = link_core(&conn, &out, &inn).unwrap();
        let o = crate::reports::overview(&conn, "2026-06").unwrap();
        assert_eq!((o.income, o.expenses, o.net), (2000.0, 200.0, 1800.0));
        {
            let _g = crate::scope::enter(Some(&b));
            let o = crate::reports::overview(&conn, "2026-06").unwrap();
            assert_eq!((o.income, o.expenses), (0.0, 0.0));
        }

        unlink_core(&conn, &link).unwrap();
        let o = crate::reports::overview(&conn, "2026-06").unwrap();
        assert_eq!((o.income, o.expenses), (2500.0, 700.0));
    }

    #[test]
    fn moving_one_side_onto_the_others_account_is_refused() {
        let mut conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = account(&conn, "Tagesgeld");
        let out = tx_on(&conn, &a, "2026-06-03", -500.0, None);
        let inn = tx_on(&conn, &b, "2026-06-03", 500.0, None);
        link_core(&conn, &out, &inn).unwrap();
        let err = crate::import::move_ids_to_account(&mut conn, &[out.clone()], &b).unwrap_err();
        assert!(err.contains("same account"), "{err}");
        let acct: String =
            conn.query_row("SELECT account_id FROM transactions WHERE id = ?1", [&out], |r| r.get(0)).unwrap();
        assert_eq!(acct, a);
    }
}
