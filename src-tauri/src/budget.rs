//! Monthly budgeting — Planning upgrade Phase 2.
//!
//! A `budget_period` is one calendar month (expected income, planned savings).
//! `category_budgets` set a monthly limit per *budgetable* subcategory; parent
//! totals are derived from their children. "Spent" counts only confirmed
//! (`needs_review = 0`), non-ignored transactions in `counts_as_expense`
//! categories for the month, so internal transfers, income, review categories,
//! and not-yet-reviewed rows never count against a budget.

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::{Datelike, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use crate::db::db_err;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetPeriod {
    /// Empty string when the month has no saved period yet (not persisted).
    pub id: String,
    pub year: i64,
    pub month: i64,
    pub name: String,
    pub expected_income: f64,
    pub planned_savings: f64,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetRow {
    pub category_id: String,
    pub category_name: String,
    pub parent_id: Option<String>,
    pub parent_name: Option<String>,
    /// None when no budget is set for this category this month.
    pub budget: Option<f64>,
    pub spent: f64,
    pub remaining: Option<f64>,
    pub percent_used: Option<f64>,
    pub rollover_enabled: bool,
    /// Planning cost_behavior (drives whether pace projection applies).
    pub cost_behavior: String,
    /// Pace-based expected spend by today (None when no budget).
    pub expected_by_now: Option<f64>,
    /// Projected month-end spend (None when no budget or no time elapsed).
    pub projected: Option<f64>,
    /// on_track | warning | over_budget (None when no budget set).
    pub status: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetParentRow {
    pub category_id: String,
    pub category_name: String,
    pub budget: f64,
    pub spent: f64,
    pub remaining: f64,
    pub percent_used: Option<f64>,
    pub projected: f64,
    /// on_track | warning | over_budget (over the rolled-up budget).
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetTotals {
    pub total_budget: f64,
    pub total_spent: f64,
    pub total_remaining: f64,
    pub expected_income: f64,
    pub planned_savings: f64,
}

/// Data-quality warning inputs (planning spec §1.3): unreviewed transactions in
/// the month make budget numbers incomplete.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetDataQuality {
    pub review_count: i64,
    pub review_amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BudgetView {
    pub period: BudgetPeriod,
    pub rows: Vec<BudgetRow>,
    pub parents: Vec<BudgetParentRow>,
    pub totals: BudgetTotals,
    pub data_quality: BudgetDataQuality,
}

const MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

/// Parse a "YYYY-MM" month string into (year, month). Month is 1–12.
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

fn month_label(year: i64, month: i64) -> String {
    let name = MONTH_NAMES.get((month - 1) as usize).copied().unwrap_or("");
    format!("{} {}", name, year)
}

/// Previous calendar month for (year, month).
fn prev_year_month(year: i64, month: i64) -> (i64, i64) {
    if month <= 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}

/// Number of days in (year, month).
fn days_in_month(year: i64, month: i64) -> i64 {
    let (ny, nm) = if month >= 12 { (year + 1, 1) } else { (year, month + 1) };
    let first = NaiveDate::from_ymd_opt(year as i32, month as u32, 1);
    let next = NaiveDate::from_ymd_opt(ny as i32, nm as u32, 1);
    match (first, next) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 30,
    }
}

/// Fraction of the (year, month) elapsed as of `today`: 1.0 for past months,
/// 0.0 for future months, day/days_in_month for the current month. Always > 0
/// for the current month (day ≥ 1), so projection is safe on the first day.
fn elapsed_ratio(year: i64, month: i64, today: NaiveDate) -> f64 {
    let (ty, tm) = (today.year() as i64, today.month() as i64);
    if (year, month) < (ty, tm) {
        1.0
    } else if (year, month) > (ty, tm) {
        0.0
    } else {
        today.day() as f64 / days_in_month(year, month) as f64
    }
}

/// Pace projection + status for a single budget (spec §10/§11). Pace-based
/// warning/projection applies only to `variable` categories; fixed/irregular
/// costs (e.g. rent paid on the 1st) are judged purely on spent vs budget so we
/// don't overreact to lumpy spending.
fn project(cost_behavior: &str, budget: f64, spent: f64, ratio: f64) -> (f64, f64, String) {
    let variable = cost_behavior == "variable" && ratio > 0.0;
    let expected_by_now = if variable { budget * ratio } else { budget };
    let projected = if variable { spent / ratio } else { spent };
    let status = if spent > budget {
        "over_budget"
    } else if variable && spent > expected_by_now * 1.10 {
        "warning"
    } else {
        "on_track"
    };
    (expected_by_now, projected, status.to_string())
}

/// Fetch the persisted budget period for (year, month), if any.
fn select_period(conn: &Connection, year: i64, month: i64) -> Result<Option<BudgetPeriod>, String> {
    conn.query_row(
        "SELECT id, year, month, name, expected_income, planned_savings, notes
         FROM budget_periods WHERE year = ?1 AND month = ?2",
        rusqlite::params![year, month],
        |r| {
            Ok(BudgetPeriod {
                id: r.get(0)?,
                year: r.get(1)?,
                month: r.get(2)?,
                name: r.get(3)?,
                expected_income: r.get(4)?,
                planned_savings: r.get(5)?,
                notes: r.get(6)?,
            })
        },
    )
    .optional()
    .map_err(db_err)
}

/// Get the persisted period or create it (used by mutations).
fn get_or_create_period(conn: &Connection, year: i64, month: i64) -> Result<BudgetPeriod, String> {
    if let Some(p) = select_period(conn, year, month)? {
        return Ok(p);
    }
    let now = now_iso();
    conn.execute(
        "INSERT INTO budget_periods (id, year, month, name, expected_income, planned_savings, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, 0, NULL, ?5, ?5)",
        rusqlite::params![new_id(), year, month, month_label(year, month), now],
    )
    .map_err(db_err)?;
    select_period(conn, year, month)?
        .ok_or_else(|| "Failed to create budget period.".to_string())
}

/// Build the full budget view for a month (read-only; does not create a period).
/// `today` drives the pace projection (passed in for deterministic testing).
pub(crate) fn budget_view(conn: &Connection, month: &str, today: NaiveDate) -> Result<BudgetView, String> {
    let (year, mon) = parse_month(month)?;
    let ratio = elapsed_ratio(year, mon, today);
    let period = select_period(conn, year, mon)?.unwrap_or_else(|| BudgetPeriod {
        id: String::new(),
        year,
        month: mon,
        name: month_label(year, mon),
        expected_income: 0.0,
        planned_savings: 0.0,
        notes: None,
    });

    // Every budgetable, active category with its (optional) budget for this
    // period and confirmed spend for the month.
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.name, c.parent_id, p.name AS parent_name,
                    cb.amount AS budget, COALESCE(cb.rollover_enabled, 0) AS rollover,
                    c.cost_behavior,
                    COALESCE((
                        SELECT SUM(ABS(t.amount)) FROM transactions t
                        WHERE t.category_id = c.id AND t.ignored = 0 AND t.needs_review = 0
                          AND substr(t.date, 1, 7) = ?1
                          AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
                    ), 0) AS spent
             FROM categories c
             LEFT JOIN categories p ON p.id = c.parent_id
             LEFT JOIN category_budgets cb
                    ON cb.category_id = c.id AND cb.budget_period_id = ?2
             WHERE c.is_budgetable = 1 AND c.active = 1
             ORDER BY c.sort_order, c.name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let rows: Vec<BudgetRow> = stmt
        .query_map(rusqlite::params![month, period.id], |r| {
            let budget: Option<f64> = r.get(4)?;
            let rollover: i64 = r.get(5)?;
            let cost_behavior: String = r.get(6)?;
            let spent: f64 = r.get(7)?;
            let (remaining, percent_used, expected_by_now, projected, status) = match budget {
                Some(b) => {
                    let (expected, proj, st) = project(&cost_behavior, b, spent, ratio);
                    (
                        Some(b - spent),
                        if b > 0.0 { Some(spent / b * 100.0) } else { None },
                        Some(expected),
                        Some(proj),
                        Some(st),
                    )
                }
                None => (None, None, None, None, None),
            };
            Ok(BudgetRow {
                category_id: r.get(0)?,
                category_name: r.get(1)?,
                parent_id: r.get(2)?,
                parent_name: r.get(3)?,
                budget,
                spent,
                remaining,
                percent_used,
                rollover_enabled: rollover != 0,
                cost_behavior,
                expected_by_now,
                projected,
                status,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    // Parent rollups: sum child budgets + spend per parent (preserving order).
    let mut parents: Vec<BudgetParentRow> = Vec::new();
    for row in &rows {
        let (pid, pname) = match (&row.parent_id, &row.parent_name) {
            (Some(id), Some(name)) => (id.clone(), name.clone()),
            // Top-level budgetable category: it is its own group.
            _ => (row.category_id.clone(), row.category_name.clone()),
        };
        let entry = match parents.iter_mut().find(|p| p.category_id == pid) {
            Some(p) => p,
            None => {
                parents.push(BudgetParentRow {
                    category_id: pid.clone(),
                    category_name: pname,
                    budget: 0.0,
                    spent: 0.0,
                    remaining: 0.0,
                    percent_used: None,
                    projected: 0.0,
                    status: "on_track".to_string(),
                });
                parents.last_mut().unwrap()
            }
        };
        entry.budget += row.budget.unwrap_or(0.0);
        entry.spent += row.spent;
        // Sum child projections (projected falls back to spent when no budget).
        entry.projected += row.projected.unwrap_or(row.spent);
    }
    for p in &mut parents {
        p.remaining = p.budget - p.spent;
        p.percent_used = if p.budget > 0.0 {
            Some(p.spent / p.budget * 100.0)
        } else {
            None
        };
        // Rollup status: over if spent exceeds the rolled-up budget; warning if
        // the projection points over budget; else on track.
        p.status = if p.budget > 0.0 && p.spent > p.budget {
            "over_budget".to_string()
        } else if p.budget > 0.0 && p.projected > p.budget {
            "warning".to_string()
        } else {
            "on_track".to_string()
        };
    }

    let total_budget: f64 = rows.iter().filter_map(|r| r.budget).sum();
    let total_spent: f64 = rows.iter().map(|r| r.spent).sum();
    let totals = BudgetTotals {
        total_budget,
        total_spent,
        total_remaining: total_budget - total_spent,
        expected_income: period.expected_income,
        planned_savings: period.planned_savings,
    };

    let (review_count, review_amount): (i64, f64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(ABS(amount)), 0)
             FROM transactions
             WHERE needs_review = 1 AND ignored = 0 AND substr(date, 1, 7) = ?1",
            [month],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_err)?;

    Ok(BudgetView {
        period,
        rows,
        parents,
        totals,
        data_quality: BudgetDataQuality {
            review_count,
            review_amount,
        },
    })
}

/// Load the budget view for a month ("YYYY-MM").
#[tauri::command]
pub fn get_budget(state: State<AppState>, month: String) -> Result<BudgetView, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    budget_view(&conn, &month, Local::now().date_naive())
}

/// Create or update a month's budget period (expected income / planned savings).
#[tauri::command]
pub fn save_budget_period(
    state: State<AppState>,
    month: String,
    expected_income: f64,
    planned_savings: f64,
    notes: Option<String>,
) -> Result<BudgetPeriod, String> {
    if expected_income < 0.0 || planned_savings < 0.0 {
        return Err("Income and savings must not be negative.".to_string());
    }
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let (year, mon) = parse_month(&month)?;
    save_budget_period_core(&conn, year, mon, expected_income, planned_savings, notes)
}

fn save_budget_period_core(
    conn: &Connection,
    year: i64,
    mon: i64,
    expected_income: f64,
    planned_savings: f64,
    notes: Option<String>,
) -> Result<BudgetPeriod, String> {
    let now = now_iso();
    conn.execute(
        "INSERT INTO budget_periods (id, year, month, name, expected_income, planned_savings, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
         ON CONFLICT(year, month) DO UPDATE SET
            expected_income = excluded.expected_income,
            planned_savings = excluded.planned_savings,
            notes = excluded.notes,
            updated_at = excluded.updated_at",
        rusqlite::params![
            new_id(),
            year,
            mon,
            month_label(year, mon),
            expected_income,
            planned_savings,
            notes,
            now
        ],
    )
    .map_err(db_err)?;
    select_period(conn, year, mon)?
        .ok_or_else(|| "Failed to save budget period.".to_string())
}

/// Set (or clear, when amount <= 0) the monthly budget for a category.
#[tauri::command]
pub fn set_category_budget(
    state: State<AppState>,
    month: String,
    category_id: String,
    amount: f64,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_category_budget_core(&conn, &month, &category_id, amount)
}

fn set_category_budget_core(
    conn: &Connection,
    month: &str,
    category_id: &str,
    amount: f64,
) -> Result<(), String> {
    let (year, mon) = parse_month(month)?;
    let period = get_or_create_period(conn, year, mon)?;

    if amount <= 0.0 {
        conn.execute(
            "DELETE FROM category_budgets WHERE budget_period_id = ?1 AND category_id = ?2",
            rusqlite::params![period.id, category_id],
        )
        .map_err(db_err)?;
        return Ok(());
    }

    let category_ok: bool = conn
        .query_row("SELECT 1 FROM categories WHERE id = ?1", [category_id], |_| Ok(true))
        .optional()
        .map_err(db_err)?
        .unwrap_or(false);
    if !category_ok {
        return Err("That category does not exist.".to_string());
    }

    let now = now_iso();
    conn.execute(
        "INSERT INTO category_budgets (id, budget_period_id, category_id, amount, rollover_enabled, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, NULL, ?5, ?5)
         ON CONFLICT(budget_period_id, category_id) DO UPDATE SET
            amount = excluded.amount,
            updated_at = excluded.updated_at",
        rusqlite::params![new_id(), period.id, category_id, amount, now],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Copy the previous month's category budgets into the selected month, without
/// overwriting budgets already set there. Returns the number copied.
#[tauri::command]
pub fn copy_previous_month_budgets(state: State<AppState>, month: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    copy_previous_month_budgets_core(&conn, &month)
}

fn copy_previous_month_budgets_core(conn: &Connection, month: &str) -> Result<usize, String> {
    let (year, mon) = parse_month(month)?;
    let (py, pm) = prev_year_month(year, mon);
    let Some(prev) = select_period(conn, py, pm)? else {
        return Ok(0);
    };
    let target = get_or_create_period(conn, year, mon)?;
    let now = now_iso();

    let mut stmt = conn
        .prepare("SELECT category_id, amount, rollover_enabled FROM category_budgets WHERE budget_period_id = ?1")
        .map_err(db_err)?;
    let prev_budgets: Vec<(String, f64, i64)> = stmt
        .query_map([&prev.id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut copied = 0usize;
    for (category_id, amount, rollover) in prev_budgets {
        let changed = conn
            .execute(
                "INSERT OR IGNORE INTO category_budgets
                    (id, budget_period_id, category_id, amount, rollover_enabled, notes, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?6)",
                rusqlite::params![new_id(), target.id, category_id, amount, rollover, now],
            )
            .map_err(db_err)?;
        copied += changed;
    }
    Ok(copied)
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

    /// Mid-June 2026: day 15 of 30 → elapsed ratio 0.5.
    fn mid_june() -> NaiveDate {
        NaiveDate::from_ymd_opt(2026, 6, 15).unwrap()
    }

    fn add_tx(
        conn: &Connection,
        date: &str,
        amount: f64,
        category: &str,
        needs_review: i64,
        ignored: i64,
    ) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, 'x', ?3, 'expense', ?4, ?5, ?6, ?7, ?8, ?8)",
            rusqlite::params![new_id(), date, amount, category, new_id(), needs_review, ignored, now],
        )
        .unwrap();
    }

    #[test]
    fn no_period_returns_default_view() {
        let conn = fresh_db();
        let v = budget_view(&conn, "2026-06", mid_june()).unwrap();
        assert_eq!(v.period.id, ""); // not persisted
        assert_eq!(v.period.name, "June 2026");
        assert!(v.rows.iter().all(|r| r.budget.is_none()));
        assert_eq!(v.totals.total_budget, 0.0);
    }

    #[test]
    fn spent_excludes_review_internal_and_ignored() {
        let conn = fresh_db();
        set_category_budget_core(&conn, "2026-06", "groceries", 300.0).unwrap();
        add_tx(&conn, "2026-06-02", -120.0, "groceries", 0, 0); // counts
        add_tx(&conn, "2026-06-03", -50.0, "groceries", 1, 0); // needs review → excluded
        add_tx(&conn, "2026-06-04", -30.0, "groceries", 0, 1); // ignored → excluded
        add_tx(&conn, "2026-06-05", -500.0, "savings", 0, 0); // internal, not budgetable
        add_tx(&conn, "2026-05-30", -90.0, "groceries", 0, 0); // other month

        let v = budget_view(&conn, "2026-06", mid_june()).unwrap();
        let groceries = v.rows.iter().find(|r| r.category_id == "groceries").unwrap();
        assert_eq!(groceries.budget, Some(300.0));
        assert_eq!(groceries.spent, 120.0);
        assert_eq!(groceries.remaining, Some(180.0));
        assert!((groceries.percent_used.unwrap() - 40.0).abs() < 1e-9);

        // Parent rollup for Food & Groceries reflects the child spend.
        let parent = v
            .parents
            .iter()
            .find(|p| p.category_id == "food_groceries")
            .unwrap();
        assert_eq!(parent.budget, 300.0);
        assert_eq!(parent.spent, 120.0);
    }

    #[test]
    fn setting_zero_clears_budget() {
        let conn = fresh_db();
        set_category_budget_core(&conn, "2026-06", "groceries", 300.0).unwrap();
        set_category_budget_core(&conn, "2026-06", "groceries", 0.0).unwrap();
        let v = budget_view(&conn, "2026-06", mid_june()).unwrap();
        let groceries = v.rows.iter().find(|r| r.category_id == "groceries").unwrap();
        assert_eq!(groceries.budget, None);
    }

    #[test]
    fn copy_previous_month_copies_without_overwriting() {
        let conn = fresh_db();
        set_category_budget_core(&conn, "2026-05", "groceries", 300.0).unwrap();
        set_category_budget_core(&conn, "2026-05", "eating_out", 80.0).unwrap();
        // Pre-existing budget in June must not be overwritten.
        set_category_budget_core(&conn, "2026-06", "groceries", 250.0).unwrap();

        let copied = copy_previous_month_budgets_core(&conn, "2026-06").unwrap();
        assert_eq!(copied, 1); // only eating_out (groceries already set)

        let v = budget_view(&conn, "2026-06", mid_june()).unwrap();
        let groceries = v.rows.iter().find(|r| r.category_id == "groceries").unwrap();
        let eating = v.rows.iter().find(|r| r.category_id == "eating_out").unwrap();
        assert_eq!(groceries.budget, Some(250.0)); // preserved
        assert_eq!(eating.budget, Some(80.0)); // copied
    }

    #[test]
    fn projection_and_status_follow_pace() {
        let conn = fresh_db();
        // Day 12 of 30 → ratio 0.4 (the spec's worked example).
        let today = NaiveDate::from_ymd_opt(2026, 6, 12).unwrap();

        // Variable category, spending ahead of pace → warning, projected 240.
        set_category_budget_core(&conn, "2026-06", "eating_out", 120.0).unwrap();
        add_tx(&conn, "2026-06-05", -96.0, "eating_out", 0, 0);
        // Variable category, under pace → on_track.
        set_category_budget_core(&conn, "2026-06", "groceries", 300.0).unwrap();
        add_tx(&conn, "2026-06-04", -40.0, "groceries", 0, 0);
        // Over budget regardless of pace.
        set_category_budget_core(&conn, "2026-06", "gaming", 20.0).unwrap();
        add_tx(&conn, "2026-06-04", -35.0, "gaming", 0, 0);
        // Fixed cost paid early in full → on_track (no pace overreaction).
        set_category_budget_core(&conn, "2026-06", "rent", 1000.0).unwrap();
        add_tx(&conn, "2026-06-01", -1000.0, "rent", 0, 0);

        let v = budget_view(&conn, "2026-06", today).unwrap();
        let row = |id: &str| v.rows.iter().find(|r| r.category_id == id).unwrap();

        let eat = row("eating_out");
        assert_eq!(eat.status.as_deref(), Some("warning"));
        assert!((eat.expected_by_now.unwrap() - 48.0).abs() < 1e-6); // 120*0.4
        assert!((eat.projected.unwrap() - 240.0).abs() < 1e-6); // 96/0.4

        assert_eq!(row("groceries").status.as_deref(), Some("on_track"));
        assert_eq!(row("gaming").status.as_deref(), Some("over_budget"));

        // Fixed: full amount on day 1 is fine; projection = spent, not scaled.
        let rent = row("rent");
        assert_eq!(rent.status.as_deref(), Some("on_track"));
        assert!((rent.projected.unwrap() - 1000.0).abs() < 1e-6);
    }

    #[test]
    fn past_month_uses_full_elapsed_ratio() {
        let conn = fresh_db();
        set_category_budget_core(&conn, "2026-05", "groceries", 300.0).unwrap();
        add_tx(&conn, "2026-05-10", -250.0, "groceries", 0, 0);
        // "Today" is in June, so May is fully elapsed (ratio 1.0).
        let today = NaiveDate::from_ymd_opt(2026, 6, 12).unwrap();
        let v = budget_view(&conn, "2026-05", today).unwrap();
        let g = v.rows.iter().find(|r| r.category_id == "groceries").unwrap();
        assert_eq!(g.status.as_deref(), Some("on_track")); // 250 <= 300
        assert!((g.projected.unwrap() - 250.0).abs() < 1e-6); // 250/1.0
    }

    #[test]
    fn data_quality_counts_review_transactions() {
        let conn = fresh_db();
        add_tx(&conn, "2026-06-02", -120.0, "groceries", 0, 0);
        add_tx(&conn, "2026-06-03", -45.0, "unknown", 1, 0);
        let v = budget_view(&conn, "2026-06", mid_june()).unwrap();
        assert_eq!(v.data_quality.review_count, 1);
        assert!((v.data_quality.review_amount - 45.0).abs() < 1e-9);
    }
}
