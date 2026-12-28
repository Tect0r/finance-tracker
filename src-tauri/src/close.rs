//! Monthly close workflow — Planning upgrade Phase 8.
//!
//! Summarizes a month (income, expenses, leftover, savings rate, fixed vs
//! variable, top categories, over-budget categories, review/uncategorized
//! amounts) with pre-close warnings, lets the user snapshot it into
//! `monthly_closes`, and capture up to a few next-month `planning_actions`.
//! Computation reuses the dashboard/budget logic so the numbers always match.

use crate::db::{new_id, now_iso};
use crate::{budget, reports, AppState};
use chrono::Local;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use crate::db::db_err;

const VALID_ACTION_STATUS: &[&str] = &["open", "done", "dismissed"];
const UNCATEGORIZED_WARN_THRESHOLD: f64 = 50.0;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OverBudgetRow {
    pub category_id: String,
    pub category_name: String,
    pub budget: f64,
    pub spent: f64,
    pub over_by: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyCloseSummary {
    pub month: String,
    pub income_total: f64,
    pub expense_total: f64,
    pub leftover_amount: f64,
    pub savings_rate: Option<f64>,
    pub fixed_cost_total: f64,
    pub variable_spending_total: f64,
    pub top_categories: Vec<reports::CategorySpend>,
    pub over_budget: Vec<OverBudgetRow>,
    pub review_transaction_count: i64,
    pub review_amount: f64,
    pub uncategorized_amount: f64,
    pub is_closed: bool,
    pub closed_at: Option<String>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanningAction {
    pub id: String,
    pub title: String,
    pub status: String,
    /// "YYYY-MM" of the action's budget period.
    pub month: String,
}

fn parse_month(month: &str) -> Result<(i64, i64), String> {
    let mut parts = month.split('-');
    let y: i64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    let m: i64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    if !(1..=12).contains(&m) {
        return Err("Invalid month (expected YYYY-MM).".to_string());
    }
    Ok((y, m))
}

const MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

fn month_label(year: i64, month: i64) -> String {
    format!(
        "{} {}",
        MONTH_NAMES.get((month - 1) as usize).copied().unwrap_or(""),
        year
    )
}

/// Find (or create) the budget period id for a month.
fn get_or_create_period_id(conn: &Connection, month: &str) -> Result<String, String> {
    let (year, mon) = parse_month(month)?;
    if let Some(id) = conn
        .query_row(
            "SELECT id FROM budget_periods WHERE year = ?1 AND month = ?2",
            rusqlite::params![year, mon],
            |r| r.get::<_, String>(0),
        )
        .optional()
        .map_err(db_err)?
    {
        return Ok(id);
    }
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO budget_periods (id, year, month, name, expected_income, planned_savings, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, 0, NULL, ?5, ?5)",
        rusqlite::params![id, year, mon, month_label(year, mon), now],
    )
    .map_err(db_err)?;
    Ok(id)
}

/// Compute the live close summary for a month.
fn close_summary(conn: &Connection, month: &str) -> Result<MonthlyCloseSummary, String> {
    let today = Local::now().date_naive();
    let ov = reports::overview(conn, month)?;
    let pl = reports::planning_summary(conn, month, today)?;
    let top_categories = reports::top_categories(conn, month, 5)?;
    let bv = budget::budget_view(conn, month, today)?;

    let over_budget: Vec<OverBudgetRow> = bv
        .rows
        .iter()
        .filter(|r| r.status.as_deref() == Some("over_budget"))
        .map(|r| {
            let budget = r.budget.unwrap_or(0.0);
            OverBudgetRow {
                category_id: r.category_id.clone(),
                category_name: r.category_name.clone(),
                budget,
                spent: r.spent,
                over_by: r.spent - budget,
            }
        })
        .collect();

    let (review_transaction_count, review_amount): (i64, f64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(ABS(amount)), 0) FROM transactions
             WHERE needs_review = 1 AND ignored = 0 AND substr(date, 1, 7) = ?1",
            [month],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_err)?;

    let uncategorized_amount: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(ABS(amount)), 0) FROM transactions
             WHERE ignored = 0 AND substr(date, 1, 7) = ?1
               AND (category_id IS NULL OR category_id IN ('unknown', 'uncategorized'))",
            [month],
            |r| r.get(0),
        )
        .map_err(db_err)?;

    // Closed state (joined to the month's budget period).
    let (year, mon) = parse_month(month)?;
    let closed_at: Option<String> = conn
        .query_row(
            "SELECT mc.created_at FROM monthly_closes mc
             JOIN budget_periods bp ON bp.id = mc.budget_period_id
             WHERE bp.year = ?1 AND bp.month = ?2",
            rusqlite::params![year, mon],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;

    let mut warnings = Vec::new();
    if review_transaction_count > 0 {
        warnings.push(format!(
            "{} transaction{} still need review.",
            review_transaction_count,
            if review_transaction_count == 1 { "" } else { "s" }
        ));
    }
    if ov.income <= 0.0 {
        warnings.push("Income appears missing for this month.".to_string());
    }
    if uncategorized_amount > UNCATEGORIZED_WARN_THRESHOLD {
        warnings.push(format!(
            "Large uncategorized amount still unsorted ({:.2}).",
            uncategorized_amount
        ));
    }

    Ok(MonthlyCloseSummary {
        month: month.to_string(),
        income_total: ov.income,
        expense_total: ov.expenses,
        leftover_amount: ov.net,
        savings_rate: ov.savings_rate,
        fixed_cost_total: pl.fixed_cost_total,
        variable_spending_total: pl.variable_spending_total,
        top_categories,
        over_budget,
        review_transaction_count,
        review_amount,
        uncategorized_amount,
        is_closed: closed_at.is_some(),
        closed_at,
        warnings,
    })
}

#[tauri::command]
pub fn get_monthly_close(state: State<AppState>, month: String) -> Result<MonthlyCloseSummary, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    close_summary(&conn, &month)
}

/// Snapshot the month into `monthly_closes` (idempotent upsert by period).
#[tauri::command]
pub fn close_month(state: State<AppState>, month: String) -> Result<MonthlyCloseSummary, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    close_month_core(&conn, &month)
}

fn close_month_core(conn: &Connection, month: &str) -> Result<MonthlyCloseSummary, String> {
    let summary = close_summary(conn, month)?;
    let period_id = get_or_create_period_id(conn, month)?;
    let now = now_iso();
    conn.execute(
        "INSERT INTO monthly_closes
            (id, budget_period_id, income_total, expense_total, fixed_cost_total,
             variable_spending_total, savings_rate, leftover_amount, review_transaction_count,
             notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, ?10, ?10)
         ON CONFLICT(budget_period_id) DO UPDATE SET
            income_total = excluded.income_total,
            expense_total = excluded.expense_total,
            fixed_cost_total = excluded.fixed_cost_total,
            variable_spending_total = excluded.variable_spending_total,
            savings_rate = excluded.savings_rate,
            leftover_amount = excluded.leftover_amount,
            review_transaction_count = excluded.review_transaction_count,
            updated_at = excluded.updated_at",
        rusqlite::params![
            new_id(),
            period_id,
            summary.income_total,
            summary.expense_total,
            summary.fixed_cost_total,
            summary.variable_spending_total,
            summary.savings_rate,
            summary.leftover_amount,
            summary.review_transaction_count,
            now,
        ],
    )
    .map_err(db_err)?;
    close_summary(conn, month)
}

/// Reopen a closed month (removes the snapshot).
#[tauri::command]
pub fn reopen_month(state: State<AppState>, month: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    reopen_month_core(&conn, &month)
}

fn reopen_month_core(conn: &Connection, month: &str) -> Result<(), String> {
    let (year, mon) = parse_month(month)?;
    conn.execute(
        "DELETE FROM monthly_closes WHERE budget_period_id IN
            (SELECT id FROM budget_periods WHERE year = ?1 AND month = ?2)",
        rusqlite::params![year, mon],
    )
    .map_err(db_err)?;
    Ok(())
}

fn row_to_action(r: &rusqlite::Row) -> rusqlite::Result<PlanningAction> {
    let year: i64 = r.get("year")?;
    let month: i64 = r.get("month")?;
    Ok(PlanningAction {
        id: r.get("id")?,
        title: r.get("title")?,
        status: r.get("status")?,
        month: format!("{:04}-{:02}", year, month),
    })
}

const ACTION_SELECT: &str = "SELECT a.id, a.title, a.status, bp.year, bp.month
     FROM planning_actions a JOIN budget_periods bp ON bp.id = a.budget_period_id";

/// List a month's planning actions.
#[tauri::command]
pub fn list_planning_actions(state: State<AppState>, month: String) -> Result<Vec<PlanningAction>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_planning_actions_core(&conn, &month)
}

fn list_planning_actions_core(conn: &Connection, month: &str) -> Result<Vec<PlanningAction>, String> {
    let (year, mon) = parse_month(month)?;
    let mut stmt = conn
        .prepare(&format!(
            "{ACTION_SELECT} WHERE bp.year = ?1 AND bp.month = ?2
             ORDER BY CASE a.status WHEN 'open' THEN 0 ELSE 1 END, a.created_at"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![year, mon], row_to_action)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// All open planning actions across months (for the dashboard).
#[tauri::command]
pub fn list_open_actions(state: State<AppState>) -> Result<Vec<PlanningAction>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_open_actions_core(&conn)
}

fn list_open_actions_core(conn: &Connection) -> Result<Vec<PlanningAction>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{ACTION_SELECT} WHERE a.status = 'open' ORDER BY bp.year DESC, bp.month DESC, a.created_at"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_action)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

#[tauri::command]
pub fn create_planning_action(
    state: State<AppState>,
    month: String,
    title: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_planning_action_core(&conn, &month, &title)
}

fn create_planning_action_core(conn: &Connection, month: &str, title: &str) -> Result<(), String> {
    if title.trim().is_empty() {
        return Err("Action title cannot be empty.".to_string());
    }
    let period_id = get_or_create_period_id(conn, month)?;
    let now = now_iso();
    conn.execute(
        "INSERT INTO planning_actions (id, budget_period_id, title, status, created_at, updated_at)
         VALUES (?1, ?2, ?3, 'open', ?4, ?4)",
        rusqlite::params![new_id(), period_id, title.trim(), now],
    )
    .map_err(db_err)?;
    Ok(())
}

#[tauri::command]
pub fn set_planning_action_status(
    state: State<AppState>,
    id: String,
    status: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_planning_action_status_core(&conn, &id, &status)
}

fn set_planning_action_status_core(conn: &Connection, id: &str, status: &str) -> Result<(), String> {
    if !VALID_ACTION_STATUS.contains(&status) {
        return Err("Invalid action status.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE planning_actions SET status = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, status, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Action not found.".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        crate::db::seed_planning_metadata(&conn).unwrap();
        conn
    }

    fn add_tx(conn: &Connection, date: &str, amount: f64, category: Option<&str>, needs_review: i64) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, 'x', ?3, 'expense', ?4, ?5, ?6, 0, ?7, ?7)",
            rusqlite::params![new_id(), date, amount, category, new_id(), needs_review, now],
        )
        .unwrap();
    }

    #[test]
    fn summary_warnings_and_over_budget() {
        let conn = fresh_db();
        add_tx(&conn, "2026-06-01", 2000.0, Some("salary"), 0);
        add_tx(&conn, "2026-06-02", -1000.0, Some("rent"), 0); // fixed
        add_tx(&conn, "2026-06-03", -400.0, Some("groceries"), 0); // variable, over budget
        add_tx(&conn, "2026-06-04", -60.0, Some("unknown"), 1); // review + uncategorized
        // Budget groceries to 300 so it shows as over-budget (400 spent).
        let pid = get_or_create_period_id(&conn, "2026-06").unwrap();
        let now = now_iso();
        conn.execute(
            "INSERT INTO category_budgets (id, budget_period_id, category_id, amount, rollover_enabled, notes, created_at, updated_at)
             VALUES (?1, ?2, 'groceries', 300.0, 0, NULL, ?3, ?3)",
            rusqlite::params![new_id(), pid, now],
        )
        .unwrap();

        let s = close_summary(&conn, "2026-06").unwrap();
        assert_eq!(s.income_total, 2000.0);
        assert_eq!(s.expense_total, 1400.0); // rent + groceries (review/unknown excluded)
        assert_eq!(s.fixed_cost_total, 1000.0);
        assert_eq!(s.variable_spending_total, 400.0);
        assert_eq!(s.leftover_amount, 600.0);
        assert_eq!(s.review_transaction_count, 1);
        assert!(s.uncategorized_amount >= 60.0);
        assert!(!s.is_closed);
        // groceries over budget (400 spent vs 300).
        assert!(s.over_budget.iter().any(|o| o.category_id == "groceries" && (o.over_by - 100.0).abs() < 1e-9));
        // warnings: review + large uncategorized (income present so no missing-income).
        assert!(s.warnings.iter().any(|w| w.contains("need review")));
        assert!(s.warnings.iter().any(|w| w.contains("uncategorized")));
        assert!(!s.warnings.iter().any(|w| w.contains("Income appears missing")));
    }

    #[test]
    fn close_and_reopen() {
        let conn = fresh_db();
        add_tx(&conn, "2026-06-01", 2000.0, Some("salary"), 0);
        add_tx(&conn, "2026-06-02", -500.0, Some("rent"), 0);

        // Snapshot via the real command core; idempotent upsert.
        let s = close_month_core(&conn, "2026-06").unwrap();
        assert!(s.is_closed);
        assert!(s.closed_at.is_some());
        // Closing again updates in place (no duplicate row).
        close_month_core(&conn, "2026-06").unwrap();
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM monthly_closes", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);

        reopen_month_core(&conn, "2026-06").unwrap();
        assert!(!close_summary(&conn, "2026-06").unwrap().is_closed);
    }

    #[test]
    fn planning_action_lifecycle() {
        let conn = fresh_db();
        assert!(create_planning_action_core(&conn, "2026-06", "  ").is_err());
        create_planning_action_core(&conn, "2026-06", "Reduce eating out").unwrap();
        create_planning_action_core(&conn, "2026-07", "Save more").unwrap();

        let june = list_planning_actions_core(&conn, "2026-06").unwrap();
        assert_eq!(june.len(), 1);
        assert_eq!(june[0].title, "Reduce eating out");
        assert_eq!(june[0].month, "2026-06");

        let open = list_open_actions_core(&conn).unwrap();
        assert_eq!(open.len(), 2);

        // Mark one done; it leaves the open list.
        let id = june[0].id.clone();
        assert!(set_planning_action_status_core(&conn, &id, "bogus").is_err());
        set_planning_action_status_core(&conn, &id, "done").unwrap();
        assert_eq!(list_open_actions_core(&conn).unwrap().len(), 1);
        assert!(set_planning_action_status_core(&conn, "ghost", "done").is_err());
    }
}
