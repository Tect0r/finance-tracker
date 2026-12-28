//! Reporting & dashboard aggregates — Phase 7.
//!
//! Reporting rules (per the spec):
//! - Amounts are signed: positive = income, negative = expense.
//! - Expense totals/charts include only categories with `counts_as_expense`;
//!   income totals/charts include only categories with `counts_as_income`.
//!   Ignored transactions, internal transfers, and review categories therefore
//!   never distort income/expense/net/savings.
//! - savings_rate = net / income * 100; `None` (N/A) when income is 0.

use crate::AppState;
use chrono::{Datelike, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use tauri::State;

use crate::db::db_err;

/// Predicate (SQL fragment) for transactions that count as **expenses**: not
/// ignored and assigned to a `counts_as_expense` category. Used with
/// `t.amount < 0` for expense breakdowns/charts.
const EFFECTIVE_EXPENSE: &str = "t.ignored = 0 AND acct_ok(t.account_id) AND t.id NOT IN (SELECT transaction_id FROM transfer_members) AND COALESCE(c.counts_as_expense, 0) = 1";

/// Predicate for transactions that count as a real income **or** expense (used
/// for net/balance trends where both sides matter).
const EFFECTIVE_NET: &str =
    "t.ignored = 0 AND acct_ok(t.account_id) AND t.id NOT IN (SELECT transaction_id FROM transfer_members) AND (COALESCE(c.counts_as_income, 0) = 1 OR COALESCE(c.counts_as_expense, 0) = 1)";

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthlyOverview {
    pub month: String,
    pub income: f64,
    pub expenses: f64, // positive
    pub net: f64,
    pub savings_rate: Option<f64>,
    pub transaction_count: i64,
    pub uncategorized_count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategorySpend {
    pub category_id: Option<String>,
    pub category_name: String,
    pub amount: f64, // positive spend
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryBreakdownRow {
    pub category_id: Option<String>,
    pub category_name: String,
    pub amount: f64,
    pub prev_amount: f64,
    pub percent_of_expenses: f64,
    pub budget: Option<f64>,
    pub remaining: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MerchantRow {
    pub description: String,
    pub total: f64,
    pub count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringRow {
    pub description: String,
    pub estimated_amount: f64, // positive
    pub occurrences: i64,
    pub months: i64,
    pub last_occurrence: String,
    pub frequency: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthNet {
    pub month: String,
    pub net: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthIncomeExpense {
    pub month: String,
    pub income: f64,
    pub expenses: f64, // positive
    pub balance: f64,
}

/// One slice of the monthly expense breakdown (top categories + "Other").
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseSlice {
    pub category_id: Option<String>,
    pub category_name: String,
    pub amount: f64, // positive spend
    pub percent: f64,
}

/// A single large expense, with its prediction provenance for the dashboard.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LargestTx {
    pub id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub category_name: Option<String>,
    pub prediction_source: String,
    pub is_user_confirmed: bool,
}

/// Review-queue health for the dashboard card (spec §35.10). Counts are global
/// (the review queue is not month-scoped).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewSummary {
    /// Size of the review queue (needs_review, not ignored).
    pub total: i64,
    /// In the `unknown` category — the engine couldn't categorize them.
    pub unknown: i64,
    /// No category yet (NULL or the `uncategorized` category).
    pub uncategorized: i64,
    /// Conflicting/low-confidence predictions, or the `correction_needed`
    /// category — i.e. categorized but not confidently.
    pub correction_needed: i64,
    /// Total absolute amount of transactions not confidently categorized.
    pub uncertain_amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthSavings {
    pub month: String,
    pub savings_rate: Option<f64>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTrendSeries {
    pub category_id: String,
    pub category_name: String,
    pub values: Vec<f64>, // positive spend, aligned to `months`
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTrend {
    pub months: Vec<String>,
    pub series: Vec<CategoryTrendSeries>,
}

/// A transaction whose amount is unusually high vs. its category's history.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnusualRow {
    pub id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub category_name: Option<String>,
    pub typical_amount: f64, // category's historical average (positive)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dashboard {
    pub overview: MonthlyOverview,
    pub top_categories: Vec<CategorySpend>,
    pub recurring: Vec<RecurringRow>,
    pub review: ReviewSummary,
    pub income_expense: Vec<MonthIncomeExpense>,
    pub expense_breakdown: Vec<ExpenseSlice>,
    pub largest: Vec<LargestTx>,
    pub planning: PlanningSummary,
}

/// Fixed-vs-variable + money-to-live-on summary (planning upgrade Phase 4).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanningSummary {
    pub fixed_cost_total: f64,
    pub variable_spending_total: f64,
    pub irregular_total: f64,
    /// Income used for planning (expected from the budget period if set, else
    /// the month's actual income).
    pub income_total: f64,
    /// True when `income_total` came from the budget period's expected income.
    pub income_is_estimated: bool,
    /// True when there is no usable income figure (planning numbers unreliable).
    pub income_incomplete: bool,
    /// fixed_cost_total / income * 100; None when income is 0.
    pub fixed_cost_ratio: Option<f64>,
    pub planned_savings: f64,
    /// income − fixed costs − planned savings.
    pub money_to_live_on: f64,
    pub weekly_available: f64,
    /// (money_to_live_on − variable spent so far) / days left this month;
    /// None for past months (no days remaining).
    pub daily_available: Option<f64>,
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

/// Previous calendar month for a "YYYY-MM" string.
fn prev_month(month: &str) -> String {
    let mut parts = month.split('-');
    let y: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let m: i32 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let (py, pm) = if m <= 1 { (y - 1, 12) } else { (y, m - 1) };
    format!("{:04}-{:02}", py, pm)
}

/// A reporting "period" is either a month ("YYYY-MM") or a whole year ("YYYY").
/// This returns how many leading characters of a date string to match against
/// it: 4 for a year, 7 for a month. So the same queries work for both.
fn period_len(period: &str) -> usize {
    if period.len() == 4 {
        4
    } else {
        7
    }
}

pub(crate) fn overview(conn: &Connection, period: &str) -> Result<MonthlyOverview, String> {
    let plen = period_len(period);
    let (income, expense_sum, count): (f64, f64, i64) = conn
        .query_row(
            &format!(
                "SELECT
                   COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_income, 0) = 1 AND t.amount > 0 THEN t.amount ELSE 0 END), 0),
                   COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_expense, 0) = 1 AND t.amount < 0 THEN t.amount ELSE 0 END), 0),
                   COUNT(*)
                 FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
                 WHERE substr(t.date, 1, {plen}) = ?1 AND {EFFECTIVE_NET}"
            ),
            [period],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(db_err)?;

    let expenses = -expense_sum;
    let net = income - expenses;
    let savings_rate = if income > 0.0 {
        Some(net / income * 100.0)
    } else {
        None
    };

    let unknown = unknown_category_id(conn);
    let uncategorized_count: i64 = conn
        .query_row(
            &format!(
                "SELECT COUNT(*) FROM transactions
                 WHERE substr(date, 1, {plen}) = ?1 AND ignored = 0 AND acct_ok(account_id)
                   AND (category_id IS NULL OR category_id = ?2)"
            ),
            rusqlite::params![period, unknown],
            |r| r.get(0),
        )
        .map_err(db_err)?;

    Ok(MonthlyOverview {
        month: period.to_string(),
        income,
        expenses,
        net,
        savings_rate,
        transaction_count: count,
        uncategorized_count,
    })
}

/// Spend (positive) by category for a period (month or year). Key None =
/// uncategorized/no row.
fn spend_by_category(
    conn: &Connection,
    period: &str,
) -> Result<HashMap<Option<String>, (String, f64)>, String> {
    let plen = period_len(period);
    let mut stmt = conn
        .prepare(&format!(
            "SELECT t.category_id, COALESCE(c.name, 'Uncategorized') AS name, -SUM(t.amount) AS spend
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, {plen}) = ?1 AND t.amount < 0 AND {EFFECTIVE_EXPENSE}
             GROUP BY t.category_id"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([period], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut map = HashMap::new();
    for (id, name, spend) in rows {
        map.insert(id, (name, spend));
    }
    Ok(map)
}

fn category_breakdown(
    conn: &Connection,
    month: &str,
) -> Result<Vec<CategoryBreakdownRow>, String> {
    let current = spend_by_category(conn, month)?;
    let previous = spend_by_category(conn, &prev_month(month))?;
    let total: f64 = current.values().map(|(_, s)| s).sum();

    // Categories with a budget, so we can show budget rows even with no spend.
    let mut budgets: HashMap<String, (String, f64)> = HashMap::new();
    {
        let mut stmt = conn
            .prepare(
                "SELECT id, name, monthly_budget FROM categories WHERE monthly_budget IS NOT NULL",
            )
            .map_err(db_err)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, f64>(2)?,
                ))
            })
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        for (id, name, budget) in rows {
            budgets.insert(id, (name, budget));
        }
    }

    // Union of keys: current-month categories + budgeted categories.
    let mut keys: Vec<Option<String>> = current.keys().cloned().collect();
    for id in budgets.keys() {
        let k = Some(id.clone());
        if !keys.contains(&k) {
            keys.push(k);
        }
    }

    let mut out: Vec<CategoryBreakdownRow> = keys
        .into_iter()
        .map(|key| {
            let (name, amount) = current
                .get(&key)
                .cloned()
                .or_else(|| {
                    key.as_ref()
                        .and_then(|id| budgets.get(id).map(|(n, _)| (n.clone(), 0.0)))
                })
                .unwrap_or_else(|| ("Uncategorized".to_string(), 0.0));
            let prev_amount = previous.get(&key).map(|(_, s)| *s).unwrap_or(0.0);
            let budget = key.as_ref().and_then(|id| budgets.get(id).map(|(_, b)| *b));
            let remaining = budget.map(|b| b - amount);
            let percent_of_expenses = if total > 0.0 { amount / total * 100.0 } else { 0.0 };
            CategoryBreakdownRow {
                category_id: key,
                category_name: name,
                amount,
                prev_amount,
                percent_of_expenses,
                budget,
                remaining,
            }
        })
        .collect();

    out.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap());
    Ok(out)
}

pub(crate) fn top_categories(conn: &Connection, period: &str, limit: usize) -> Result<Vec<CategorySpend>, String> {
    let mut v: Vec<CategorySpend> = spend_by_category(conn, period)?
        .into_iter()
        .map(|(id, (name, amount))| CategorySpend {
            category_id: id,
            category_name: name,
            amount,
        })
        .collect();
    v.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap());
    v.truncate(limit);
    Ok(v)
}

/// Monthly expense breakdown for a single month: top `top_n` categories by
/// spend, with the remainder grouped into "Other", each with a percentage of
/// total expenses. Income categories are already excluded by `spend_by_category`
/// (it only sums negative amounts under the EFFECTIVE predicate).
fn expense_breakdown(conn: &Connection, period: &str, top_n: usize) -> Result<Vec<ExpenseSlice>, String> {
    let mut cats: Vec<CategorySpend> = spend_by_category(conn, period)?
        .into_iter()
        .map(|(id, (name, amount))| CategorySpend {
            category_id: id,
            category_name: name,
            amount,
        })
        .collect();
    cats.sort_by(|a, b| b.amount.partial_cmp(&a.amount).unwrap());

    let total: f64 = cats.iter().map(|c| c.amount).sum();
    let pct = |a: f64| if total > 0.0 { a / total * 100.0 } else { 0.0 };

    let mut out: Vec<ExpenseSlice> = cats
        .iter()
        .take(top_n)
        .map(|c| ExpenseSlice {
            category_id: c.category_id.clone(),
            category_name: c.category_name.clone(),
            amount: c.amount,
            percent: pct(c.amount),
        })
        .collect();

    if cats.len() > top_n {
        let other: f64 = cats[top_n..].iter().map(|c| c.amount).sum();
        if other > 0.0 {
            out.push(ExpenseSlice {
                category_id: None,
                category_name: "Other".to_string(),
                amount: other,
                percent: pct(other),
            });
        }
    }
    Ok(out)
}

/// Income / expenses / balance for each of the last `limit` months, oldest
/// first (chronological, for charting).
fn income_expense_by_month(conn: &Connection, limit: usize) -> Result<Vec<MonthIncomeExpense>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT substr(t.date, 1, 7) AS m,
                    COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_income, 0) = 1 AND t.amount > 0 THEN t.amount ELSE 0 END), 0) AS income,
                    COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_expense, 0) = 1 AND t.amount < 0 THEN t.amount ELSE 0 END), 0) AS expense_sum
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE {EFFECTIVE_NET}
             GROUP BY m ORDER BY m DESC LIMIT ?1"
        ))
        .map_err(db_err)?;
    let mut rows = stmt
        .query_map([limit as i64], |r| {
            let income: f64 = r.get(1)?;
            let expense_sum: f64 = r.get(2)?;
            let expenses = -expense_sum;
            Ok(MonthIncomeExpense {
                month: r.get(0)?,
                income,
                expenses,
                balance: income - expenses,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    rows.reverse();
    Ok(rows)
}

/// Income / expenses / balance for each month of a given year ("YYYY") that has
/// transactions, oldest first (chronological, for charting).
fn income_expense_for_year(conn: &Connection, year: &str) -> Result<Vec<MonthIncomeExpense>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT substr(t.date, 1, 7) AS m,
                    COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_income, 0) = 1 AND t.amount > 0 THEN t.amount ELSE 0 END), 0) AS income,
                    COALESCE(SUM(CASE WHEN COALESCE(c.counts_as_expense, 0) = 1 AND t.amount < 0 THEN t.amount ELSE 0 END), 0) AS expense_sum
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 4) = ?1 AND {EFFECTIVE_NET}
             GROUP BY m ORDER BY m ASC"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([year], |r| {
            let income: f64 = r.get(1)?;
            let expense_sum: f64 = r.get(2)?;
            let expenses = -expense_sum;
            Ok(MonthIncomeExpense {
                month: r.get(0)?,
                income,
                expenses,
                balance: income - expenses,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// The last `limit` months that have any transactions, oldest first.
fn recent_months(conn: &Connection, limit: usize) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT DISTINCT substr(date, 1, 7) AS m FROM transactions WHERE acct_ok(account_id) ORDER BY m DESC LIMIT ?1")
        .map_err(db_err)?;
    let mut months = stmt
        .query_map([limit as i64], |r| r.get::<_, String>(0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<String>>>()
        .map_err(db_err)?;
    months.reverse();
    Ok(months)
}

/// Savings-rate per month for the last `limit` months (chronological). Uses the
/// same definition as the overview: (income - expenses) / income * 100, None
/// when income is zero.
fn savings_rate_trend(conn: &Connection, limit: usize) -> Result<Vec<MonthSavings>, String> {
    let rows = income_expense_by_month(conn, limit)?;
    Ok(rows
        .into_iter()
        .map(|m| MonthSavings {
            month: m.month,
            savings_rate: if m.income > 0.0 {
                Some((m.income - m.expenses) / m.income * 100.0)
            } else {
                None
            },
        })
        .collect())
}

/// Expense totals per month for each selected category, over the last `months`
/// months. Values are aligned to the returned `months` vector (0 where there
/// was no spend).
fn category_trend(
    conn: &Connection,
    category_ids: &[String],
    months_back: usize,
) -> Result<CategoryTrend, String> {
    let months = recent_months(conn, months_back)?;
    let month_index: HashMap<&str, usize> =
        months.iter().enumerate().map(|(i, m)| (m.as_str(), i)).collect();

    let mut series = Vec::new();
    for cid in category_ids {
        let name: Option<String> = conn
            .query_row("SELECT name FROM categories WHERE id = ?1", [cid], |r| r.get(0))
            .optional()
            .map_err(db_err)?;
        let name = match name {
            Some(n) => n,
            None => continue,
        };
        let mut values = vec![0.0f64; months.len()];
        let mut stmt = conn
            .prepare(&format!(
                "SELECT substr(t.date, 1, 7) AS m, -SUM(t.amount) AS spend
                 FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
                 WHERE t.category_id = ?1 AND t.amount < 0 AND {EFFECTIVE_EXPENSE}
                 GROUP BY m"
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map([cid], |r| Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?)))
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        for (m, spend) in rows {
            if let Some(&i) = month_index.get(m.as_str()) {
                values[i] = spend;
            }
        }
        series.push(CategoryTrendSeries {
            category_id: cid.clone(),
            category_name: name,
            values,
        });
    }
    Ok(CategoryTrend { months, series })
}

/// Unusual spending in `month`: expenses far above their category's historical
/// average (from earlier months). Deliberately conservative so it does not spam
/// the user — needs ≥5 prior transactions in the category, ≥2× the average, an
/// absolute gap of ≥20, and at most 5 alerts.
fn unusual_spending(conn: &Connection, month: &str) -> Result<Vec<UnusualRow>, String> {
    // Category history (average absolute expense + count) strictly before `month`.
    let mut hist_stmt = conn
        .prepare(&format!(
            "SELECT t.category_id, AVG(-t.amount) AS avg_amt, COUNT(*) AS n
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE t.amount < 0 AND {EFFECTIVE_EXPENSE} AND t.category_id IS NOT NULL
               AND substr(t.date, 1, 7) < ?1
             GROUP BY t.category_id"
        ))
        .map_err(db_err)?;
    let history: HashMap<String, (f64, i64)> = hist_stmt
        .query_map([month], |r| {
            Ok((r.get::<_, String>(0)?, (r.get::<_, f64>(1)?, r.get::<_, i64>(2)?)))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?
        .into_iter()
        .collect();

    let mut this_month = conn
        .prepare(&format!(
            "SELECT t.id, t.date, t.description, t.amount, t.category_id, c.name
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.amount < 0 AND {EFFECTIVE_EXPENSE}
               AND t.category_id IS NOT NULL"
        ))
        .map_err(db_err)?;
    let candidates = this_month
        .query_map([month], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut out: Vec<(f64, UnusualRow)> = Vec::new();
    for (id, date, description, amount, cat_id, cat_name) in candidates {
        if let Some(&(avg, n)) = history.get(&cat_id) {
            let spent = -amount;
            if n >= 5 && avg > 0.0 && spent >= avg * 2.0 && (spent - avg) >= 20.0 {
                let ratio = spent / avg;
                out.push((
                    ratio,
                    UnusualRow {
                        id,
                        date,
                        description,
                        amount,
                        category_name: cat_name,
                        typical_amount: avg,
                    },
                ));
            }
        }
    }
    out.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
    Ok(out.into_iter().take(5).map(|(_, r)| r).collect())
}

/// Expense filter for a month-level outflow query. By default only categories
/// that count as an expense; with `include_internal`, also internal-type
/// categories (transfers/savings) so the drill-down can opt them in.
fn expense_predicate(include_internal: bool) -> &'static str {
    if include_internal {
        "t.ignored = 0 AND acct_ok(t.account_id) AND t.id NOT IN (SELECT transaction_id FROM transfer_members) AND (COALESCE(c.counts_as_expense, 0) = 1 OR c.type = 'internal')"
    } else {
        EFFECTIVE_EXPENSE
    }
}

/// The largest expenses in a month (top `limit`), with prediction provenance.
/// Optionally narrowed to a single category (`category_id`) or to all
/// subcategories of a parent (`parent_id`); `category_id` takes precedence.
fn largest_transactions(
    conn: &Connection,
    period: &str,
    parent_id: Option<&str>,
    category_id: Option<&str>,
    include_internal: bool,
    limit: usize,
) -> Result<Vec<LargestTx>, String> {
    let pred = expense_predicate(include_internal);
    let plen = period_len(period);
    let month = period;
    // Show the description per the user's "Description source" setting (PayPal
    // enriched vs original bank text), so the drill-down matches the other tables.
    let desc = crate::settings::display_description_sql(conn);
    let mut sql = format!(
        "SELECT t.id, t.date, {desc} AS display_description, t.amount, c.name,
                t.prediction_source, t.is_user_confirmed
         FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
         WHERE substr(t.date, 1, {plen}) = :month AND t.amount < 0 AND {pred}"
    );
    if category_id.is_some() {
        sql.push_str(" AND c.id = :category_id");
    } else if parent_id.is_some() {
        sql.push_str(" AND c.parent_id = :parent_id");
    }
    sql.push_str(" ORDER BY t.amount ASC LIMIT :limit");

    let limit = limit as i64;
    let mut named: Vec<(&str, &dyn rusqlite::ToSql)> =
        vec![(":month", &month), (":limit", &limit)];
    if category_id.is_some() {
        named.push((":category_id", &category_id));
    } else if parent_id.is_some() {
        named.push((":parent_id", &parent_id));
    }

    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let rows = stmt
        .query_map(named.as_slice(), |r| {
            Ok(LargestTx {
                id: r.get(0)?,
                date: r.get(1)?,
                description: r.get(2)?,
                amount: r.get(3)?,
                category_name: r.get(4)?,
                prediction_source: r.get(5)?,
                is_user_confirmed: r.get::<_, i64>(6)? != 0,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Largest expenses for a month, optionally limited to one parent category's
/// subcategories, or to a single category (Dashboard expense drill-down).
#[tauri::command]
pub fn report_largest_expenses(
    state: State<AppState>, account_id: Option<String>,
    month: String,
    parent_id: Option<String>,
    category_id: Option<String>,
    include_internal: Option<bool>,
    limit: usize,
) -> Result<Vec<LargestTx>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    largest_transactions(
        &conn,
        &month,
        parent_id.as_deref(),
        category_id.as_deref(),
        include_internal.unwrap_or(false),
        limit,
    )
}

/// One row of the expense drill-down (a parent group at the top level, or a
/// child category one level down).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExpenseGroupRow {
    pub category_id: String,
    pub category_name: String,
    pub amount: f64,
    pub count: i64,
    /// True when this row drills into child categories (a parent); false when it
    /// drills straight to transactions (a leaf).
    pub has_children: bool,
}

fn expense_groups(
    conn: &Connection,
    period: &str,
    parent_id: Option<&str>,
    include_internal: bool,
) -> Result<Vec<ExpenseGroupRow>, String> {
    let pred = expense_predicate(include_internal);
    let plen = period_len(period);
    let (sql, is_level_one) = match parent_id {
        // Level 1: group leaf spend under its parent (top-level leaves form
        // their own group). `has_children` flags real parent groups.
        None => (
            format!(
                "SELECT COALESCE(c.parent_id, c.id) AS gid,
                        COALESCE(p.name, c.name) AS gname,
                        COALESCE(SUM(ABS(t.amount)), 0) AS spend,
                        COUNT(t.id) AS cnt,
                        MAX(CASE WHEN c.parent_id IS NOT NULL THEN 1 ELSE 0 END) AS is_parent
                 FROM transactions t
                 JOIN categories c ON c.id = t.category_id
                 LEFT JOIN categories p ON p.id = c.parent_id
                 WHERE substr(t.date, 1, {plen}) = ?1 AND t.amount < 0 AND {pred}
                 GROUP BY gid
                 ORDER BY spend DESC"
            ),
            true,
        ),
        // Level 2: child categories of the chosen parent.
        Some(_) => (
            format!(
                "SELECT c.id, c.name, COALESCE(SUM(ABS(t.amount)), 0) AS spend,
                        COUNT(t.id) AS cnt, 0 AS is_parent
                 FROM transactions t
                 JOIN categories c ON c.id = t.category_id
                 WHERE substr(t.date, 1, {plen}) = ?1 AND t.amount < 0 AND {pred}
                   AND c.parent_id = ?2
                 GROUP BY c.id
                 ORDER BY spend DESC"
            ),
            false,
        ),
    };

    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let map = |r: &rusqlite::Row| {
        Ok(ExpenseGroupRow {
            category_id: r.get(0)?,
            category_name: r.get(1)?,
            amount: r.get(2)?,
            count: r.get(3)?,
            has_children: r.get::<_, i64>(4)? != 0,
        })
    };
    let rows = if is_level_one {
        stmt.query_map([period], map)
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
    } else {
        stmt.query_map(rusqlite::params![period, parent_id.unwrap()], map)
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
    }
    .map_err(db_err)?;
    Ok(rows)
}

/// Expense drill-down for a month: parent-group overview (`parent_id` = None) or
/// the child categories of a parent (`parent_id` = Some).
#[tauri::command]
pub fn report_expense_groups(
    state: State<AppState>, account_id: Option<String>,
    month: String,
    parent_id: Option<String>,
    include_internal: Option<bool>,
) -> Result<Vec<ExpenseGroupRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    expense_groups(&conn, &month, parent_id.as_deref(), include_internal.unwrap_or(false))
}

/// Spend per child category of a parent for a month, ranked high→low. Every
/// child of the parent is included (zero-spend ones sort to the bottom) so the
/// dashboard's parent ranking shows the full set of subcategories.
fn category_spend_ranking(
    conn: &Connection,
    month: &str,
    parent_id: &str,
) -> Result<Vec<CategorySpend>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.id, c.name, COALESCE(SUM(ABS(t.amount)), 0) AS spend
             FROM categories c
             LEFT JOIN transactions t
               ON t.category_id = c.id
                  AND substr(t.date, 1, 7) = ?2
                  AND t.amount < 0 AND t.ignored = 0 AND acct_ok(t.account_id)
                  AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
             WHERE c.parent_id = ?1 AND COALESCE(c.counts_as_expense, 0) = 1
             GROUP BY c.id
             ORDER BY spend DESC, c.name ASC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![parent_id, month], |r| {
            Ok(CategorySpend {
                category_id: r.get(0)?,
                category_name: r.get(1)?,
                amount: r.get(2)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Ranks a parent category's subcategories by spend for a month.
#[tauri::command]
pub fn report_category_spend_ranking(
    state: State<AppState>, account_id: Option<String>,
    month: String,
    parent_id: String,
) -> Result<Vec<CategorySpend>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    category_spend_ranking(&conn, &month, &parent_id)
}

/// Global review summary (excludes ignored transactions), itemized by the
/// spec's review categories: `unknown`, `uncategorized`, and `correction_needed`
/// (conflicting/low-confidence predictions), plus the total uncertain amount.
/// Counts key off the stable review-category ids that the seed guarantees.
fn review_summary(conn: &Connection) -> Result<ReviewSummary, String> {
    conn.query_row(
        "SELECT
            COALESCE(SUM(CASE WHEN needs_review = 1 THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category_id = 'unknown' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category_id IS NULL OR category_id = 'uncategorized' THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN category_id = 'correction_needed'
                          OR (needs_review = 1 AND prediction_source IN ('rule', 'learned_rule', 'ml_model'))
                         THEN 1 ELSE 0 END), 0),
            COALESCE(SUM(CASE WHEN needs_review = 1 THEN ABS(amount) ELSE 0 END), 0)
         FROM transactions WHERE ignored = 0 AND acct_ok(account_id)",
        [],
        |r| {
            Ok(ReviewSummary {
                total: r.get(0)?,
                unknown: r.get(1)?,
                uncategorized: r.get(2)?,
                correction_needed: r.get(3)?,
                uncertain_amount: r.get(4)?,
            })
        },
    )
    .map_err(db_err)
}

/// Recurring-payment detection for the dashboard (spec §35.8). Charges are
/// grouped by **merchant identity** ([`crate::recurring::merchant_key`]) — bank
/// exports embed a unique per-transaction code in every PayPal/Amazon line, so
/// grouping on the raw description used to surface almost nothing. A group counts
/// as recurring when it spans ≥ 2 distinct months and most occurrences cluster
/// near the median charge (tolerating the odd off-amount month).
fn recurring(conn: &Connection, limit: usize) -> Result<Vec<RecurringRow>, String> {
    struct Row {
        date: String,
        amount: f64,
        description: String,
        merchant_name: Option<String>,
        extracted: Option<String>,
    }
    let mut stmt = conn
        .prepare(
            "SELECT date, amount, description, merchant_name, extracted_bank_merchant
             FROM transactions
             WHERE ignored = 0 AND acct_ok(account_id) AND amount < 0
               AND id NOT IN (SELECT transaction_id FROM transfer_members)
             ORDER BY date",
        )
        .map_err(db_err)?;
    let txns: Vec<Row> = stmt
        .query_map([], |r| {
            Ok(Row {
                date: r.get(0)?,
                amount: r.get(1)?,
                description: r.get(2)?,
                merchant_name: r.get(3)?,
                extracted: r.get(4)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut groups: HashMap<String, Vec<Row>> = HashMap::new();
    for tx in txns {
        if let Some(key) = crate::recurring::merchant_key(
            tx.merchant_name.as_deref(),
            tx.extracted.as_deref(),
            &tx.description,
        ) {
            groups.entry(key).or_default().push(tx);
        }
    }

    let mut out: Vec<RecurringRow> = Vec::new();
    for group in groups.into_values() {
        let months: std::collections::HashSet<&str> = group.iter().map(|t| &t.date[..7]).collect();
        let months = months.len() as i64;
        if months < 2 {
            continue;
        }
        let mut amounts: Vec<f64> = group.iter().map(|t| t.amount.abs()).collect();
        amounts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let n = amounts.len();
        let med = if n % 2 == 1 {
            amounts[n / 2]
        } else {
            (amounts[n / 2 - 1] + amounts[n / 2]) / 2.0
        };
        let tol = (0.15 * med).max(2.0);
        let near: Vec<f64> = amounts.iter().copied().filter(|a| (a - med).abs() <= tol).collect();
        if near.len() < (((n as f64) * 0.6).ceil() as usize).max(2) {
            continue;
        }
        let avg = near.iter().sum::<f64>() / near.len() as f64;
        // group is in date order (loaded ORDER BY date); take the latest for display.
        let latest = group.last().unwrap();
        let description = latest
            .merchant_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| crate::recurring::pretty_fallback_name(&latest.description));
        out.push(RecurringRow {
            description,
            estimated_amount: avg,
            occurrences: n as i64,
            months,
            last_occurrence: latest.date.clone(),
            frequency: if months >= 3 { "monthly" } else { "occasional" }.to_string(),
        });
    }
    out.sort_by(|a, b| {
        b.months
            .cmp(&a.months)
            .then(b.occurrences.cmp(&a.occurrences))
            .then(a.description.cmp(&b.description))
    });
    out.truncate(limit);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn monthly_overview(state: State<AppState>, account_id: Option<String>, month: String) -> Result<MonthlyOverview, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    overview(&conn, &month)
}

/// Days in (year, month).
fn days_in_month(year: i32, month: u32) -> i64 {
    let (ny, nm) = if month >= 12 { (year + 1, 1) } else { (year, month + 1) };
    match (
        NaiveDate::from_ymd_opt(year, month, 1),
        NaiveDate::from_ymd_opt(ny, nm, 1),
    ) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 30,
    }
}

/// Days remaining in (year, month) as of `today`, inclusive of today. Full
/// month for a future month; 0 for a past month.
fn days_left_in_month(year: i32, month: u32, today: NaiveDate) -> i64 {
    let (ty, tm) = (today.year(), today.month());
    if (year, month) < (ty, tm) {
        0
    } else if (year, month) > (ty, tm) {
        days_in_month(year, month)
    } else {
        days_in_month(year, month) - today.day() as i64 + 1
    }
}

/// Sum of confirmed-or-not, non-ignored expense for a cost_behavior in a month.
fn spend_by_cost_behavior(conn: &Connection, month: &str) -> Result<HashMap<String, f64>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT c.cost_behavior, COALESCE(SUM(ABS(t.amount)), 0)
             FROM transactions t JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.amount < 0
               AND t.ignored = 0 AND acct_ok(t.account_id) AND c.counts_as_expense = 1
               AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
             GROUP BY c.cost_behavior",
        )
        .map_err(db_err)?;
    let map = stmt
        .query_map([month], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, f64>(1)?))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<HashMap<_, _>>>()
        .map_err(db_err)?;
    Ok(map)
}

/// Build the fixed-vs-variable / money-to-live-on summary for a month.
pub(crate) fn planning_summary(conn: &Connection, month: &str, today: NaiveDate) -> Result<PlanningSummary, String> {
    let by_behavior = spend_by_cost_behavior(conn, month)?;
    let fixed_cost_total = *by_behavior.get("fixed").unwrap_or(&0.0);
    let variable_spending_total = *by_behavior.get("variable").unwrap_or(&0.0);
    let irregular_total = *by_behavior.get("irregular").unwrap_or(&0.0);

    // Actual income this month (counts_as_income, positive, not ignored).
    let actual_income: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(t.amount), 0)
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.amount > 0
               AND t.ignored = 0 AND acct_ok(t.account_id) AND COALESCE(c.counts_as_income, 0) = 1
               AND t.id NOT IN (SELECT transaction_id FROM transfer_members)",
            [month],
            |r| r.get(0),
        )
        .map_err(db_err)?;

    // Budget period (expected income + planned savings), if any.
    let (year, mon) = parse_year_month(month)?;
    let (expected_income, planned_savings): (f64, f64) = conn
        .query_row(
            "SELECT expected_income, planned_savings FROM budget_periods WHERE year = ?1 AND month = ?2",
            rusqlite::params![year, mon],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_err)?
        .unwrap_or((0.0, 0.0));

    // Prefer the budget's expected income; fall back to actual.
    let (income_total, income_is_estimated) = if expected_income > 0.0 {
        (expected_income, true)
    } else {
        (actual_income, false)
    };
    let income_incomplete = income_total <= 0.0;

    let fixed_cost_ratio = if income_total > 0.0 {
        Some(fixed_cost_total / income_total * 100.0)
    } else {
        None
    };
    let money_to_live_on = income_total - fixed_cost_total - planned_savings;
    let weekly_available = money_to_live_on / 4.33;

    let days_left = days_left_in_month(year as i32, mon as u32, today);
    let daily_available = if days_left > 0 {
        Some((money_to_live_on - variable_spending_total) / days_left as f64)
    } else {
        None
    };

    Ok(PlanningSummary {
        fixed_cost_total,
        variable_spending_total,
        irregular_total,
        income_total,
        income_is_estimated,
        income_incomplete,
        fixed_cost_ratio,
        planned_savings,
        money_to_live_on,
        weekly_available,
        daily_available,
    })
}

/// Parse "YYYY-MM" into (year, month) integers.
fn parse_year_month(month: &str) -> Result<(i64, i64), String> {
    let mut parts = month.split('-');
    let y: i64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    let m: i64 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    Ok((y, m))
}

#[tauri::command]
pub fn dashboard(state: State<AppState>, account_id: Option<String>, month: String) -> Result<Dashboard, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    dashboard_core(&conn, &month, Local::now().date_naive())
}

fn dashboard_core(conn: &Connection, month: &str, today: NaiveDate) -> Result<Dashboard, String> {
    Ok(Dashboard {
        overview: overview(conn, month)?,
        top_categories: top_categories(conn, month, 5)?,
        recurring: recurring(conn, 5)?,
        review: review_summary(conn)?,
        income_expense: income_expense_by_month(conn, 6)?,
        expense_breakdown: expense_breakdown(conn, month, 8)?,
        largest: largest_transactions(conn, month, None, None, false, 10)?,
        planning: planning_summary(conn, month, today)?,
    })
}

/// Whole-year dashboard: the year-meaningful subset of the dashboard (totals,
/// breakdown, largest expenses, and a month-by-month chart). Month-specific
/// planning (money-to-live-on, safe-to-spend, daily pace) is intentionally
/// omitted — those only make sense for a single month.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct YearDashboard {
    /// Year totals (the `month` field carries the "YYYY" string).
    pub overview: MonthlyOverview,
    pub review: ReviewSummary,
    pub top_categories: Vec<CategorySpend>,
    pub income_expense: Vec<MonthIncomeExpense>,
    pub expense_breakdown: Vec<ExpenseSlice>,
    pub largest: Vec<LargestTx>,
}

#[tauri::command]
pub fn dashboard_year(state: State<AppState>, account_id: Option<String>, year: String) -> Result<YearDashboard, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    dashboard_year_core(&conn, &year)
}

fn dashboard_year_core(conn: &Connection, year: &str) -> Result<YearDashboard, String> {
    Ok(YearDashboard {
        overview: overview(conn, year)?,
        review: review_summary(conn)?,
        top_categories: top_categories(conn, year, 8)?,
        income_expense: income_expense_for_year(conn, year)?,
        expense_breakdown: expense_breakdown(conn, year, 8)?,
        largest: largest_transactions(conn, year, None, None, false, 15)?,
    })
}

#[tauri::command]
pub fn report_category_breakdown(
    state: State<AppState>, account_id: Option<String>,
    month: String,
) -> Result<Vec<CategoryBreakdownRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    category_breakdown(&conn, &month)
}

/// Top merchant descriptions by spend for a month. Note: `categories` also has
/// a `description` column, so every column here must be table-qualified.
fn top_descriptions(conn: &Connection, month: &str, limit: usize) -> Result<Vec<MerchantRow>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT t.description, -SUM(t.amount) AS total, COUNT(*) AS cnt
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.amount < 0 AND {EFFECTIVE_EXPENSE}
             GROUP BY LOWER(t.description)
             ORDER BY total DESC
             LIMIT ?2"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map(rusqlite::params![month, limit as i64], |r| {
            Ok(MerchantRow {
                description: r.get(0)?,
                total: r.get(1)?,
                count: r.get(2)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

#[tauri::command]
pub fn report_top_descriptions(
    state: State<AppState>, account_id: Option<String>,
    month: String,
    limit: usize,
) -> Result<Vec<MerchantRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    top_descriptions(&conn, &month, limit)
}

#[tauri::command]
pub fn report_recurring(state: State<AppState>, account_id: Option<String>, limit: usize) -> Result<Vec<RecurringRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    recurring(&conn, limit)
}

#[tauri::command]
pub fn report_savings_trend(state: State<AppState>, account_id: Option<String>, limit: usize) -> Result<Vec<MonthSavings>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    savings_rate_trend(&conn, limit)
}

#[tauri::command]
pub fn report_category_trend(
    state: State<AppState>, account_id: Option<String>,
    category_ids: Vec<String>,
    months: usize,
) -> Result<CategoryTrend, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    category_trend(&conn, &category_ids, months)
}

#[tauri::command]
pub fn report_unusual_spending(state: State<AppState>, account_id: Option<String>, month: String) -> Result<Vec<UnusualRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    unusual_spending(&conn, &month)
}

#[tauri::command]
pub fn report_net_by_month(state: State<AppState>, account_id: Option<String>, limit: usize) -> Result<Vec<MonthNet>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    let mut stmt = conn
        .prepare(&format!(
            "SELECT substr(t.date, 1, 7) AS m, COALESCE(SUM(t.amount), 0) AS net
             FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
             WHERE {EFFECTIVE_NET}
             GROUP BY m ORDER BY m DESC LIMIT ?1"
        ))
        .map_err(db_err)?;
    let mut rows = stmt
        .query_map([limit as i64], |r| {
            Ok(MonthNet {
                month: r.get(0)?,
                net: r.get(1)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    rows.reverse(); // chronological for charting
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::{new_id, now_iso};

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        conn
    }

    fn cat(conn: &Connection, name: &str) -> String {
        conn.query_row("SELECT id FROM categories WHERE name=?1", [name], |r| r.get(0))
            .unwrap()
    }

    fn tx(conn: &Connection, date: &str, desc: &str, amount: f64, category: Option<&str>, ignored: bool) {
        let now = now_iso();
        let c = category.map(|n| cat(conn, n));
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'x', ?5, NULL, NULL, ?6, NULL, ?7, ?8, ?8)",
            rusqlite::params![new_id(), date, desc, amount, c, new_id(), ignored as i64, now],
        )
        .unwrap();
    }

    #[test]
    fn overview_excludes_transfers_and_ignored() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "Salary", 2000.0, Some("Salary"), false);
        tx(&conn, "2026-06-02", "REWE", -200.0, Some("Groceries"), false);
        tx(&conn, "2026-06-03", "To savings", -500.0, Some("Savings"), false); // transfer: excluded
        tx(&conn, "2026-06-04", "Ignored fee", -50.0, Some("Groceries"), true); // ignored flag

        let o = overview(&conn, "2026-06").unwrap();
        assert_eq!(o.income, 2000.0);
        assert_eq!(o.expenses, 200.0); // transfer + ignored excluded
        assert_eq!(o.net, 1800.0);
        assert_eq!(o.savings_rate, Some(90.0));
    }

    #[test]
    fn account_scope_limits_reports_and_default_is_all() {
        let conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = new_id();
        conn.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance, created_at, updated_at)
             VALUES (?1, 'Zweitkonto', 'checking', 'EUR', 0, 0, ?2, ?2)",
            rusqlite::params![b, now_iso()],
        )
        .unwrap();
        tx(&conn, "2026-06-01", "Salary", 2000.0, Some("Salary"), false);
        tx(&conn, "2026-06-02", "REWE", -200.0, Some("Groceries"), false);
        tx(&conn, "2026-06-03", "ALDI", -50.0, Some("Groceries"), false);
        // Move the ALDI purchase to the second account.
        conn.execute("UPDATE transactions SET account_id = ?1 WHERE description = 'ALDI'", [&b]).unwrap();

        // Unscoped = Gesamtübersicht.
        assert_eq!(overview(&conn, "2026-06").unwrap().expenses, 250.0);
        {
            let _g = crate::scope::enter(Some(&a));
            let o = overview(&conn, "2026-06").unwrap();
            assert_eq!((o.income, o.expenses), (2000.0, 200.0));
            assert_eq!(review_summary(&conn).unwrap().total, 2); // rows default to needs_review
        }
        {
            let _g = crate::scope::enter(Some(&b));
            let o = overview(&conn, "2026-06").unwrap();
            assert_eq!((o.income, o.expenses), (0.0, 50.0));
            assert_eq!(top_categories(&conn, "2026-06", 5).unwrap().len(), 1);
            assert_eq!(review_summary(&conn).unwrap().total, 1);
        }
        assert_eq!(overview(&conn, "2026-06").unwrap().expenses, 250.0);
    }

    #[test]
    fn overview_aggregates_a_whole_year_period() {
        let conn = fresh_db();
        tx(&conn, "2026-01-15", "Salary", 2000.0, Some("Salary"), false);
        tx(&conn, "2026-02-15", "Salary", 2000.0, Some("Salary"), false);
        tx(&conn, "2026-03-10", "REWE", -300.0, Some("Groceries"), false);
        tx(&conn, "2025-12-10", "Last year", -999.0, Some("Groceries"), false); // other year

        // A 4-char period ("YYYY") aggregates the whole year; 2025 is excluded.
        let o = overview(&conn, "2026").unwrap();
        assert_eq!(o.income, 4000.0);
        assert_eq!(o.expenses, 300.0);
        assert_eq!(o.net, 3700.0);
        assert_eq!(o.month, "2026");
    }

    #[test]
    fn income_expense_for_year_lists_only_that_years_months() {
        let conn = fresh_db();
        tx(&conn, "2026-01-15", "Salary", 1000.0, Some("Salary"), false);
        tx(&conn, "2026-03-10", "REWE", -200.0, Some("Groceries"), false);
        tx(&conn, "2025-11-10", "Old", -50.0, Some("Groceries"), false);

        let rows = income_expense_for_year(&conn, "2026").unwrap();
        assert_eq!(rows.len(), 2); // Jan and Mar of 2026 only
        assert_eq!(rows[0].month, "2026-01"); // chronological
        assert_eq!(rows[1].month, "2026-03");
        assert_eq!(rows[1].expenses, 200.0);
    }

    #[test]
    fn largest_transactions_uses_description_source_setting() {
        let conn = fresh_db();
        let now = now_iso();
        // A PayPal-enriched expense: raw bank text + enriched merchant.
        conn.execute(
            "INSERT INTO transactions
                (id, date, description, original_description, enriched_description, merchant_name,
                 external_source, amount, type, category_id, source_row_hash, ignored, created_at, updated_at)
             VALUES (?1, '2026-06-05', ?2, ?2, 'Steam Games', 'Steam Games',
                 'paypal_csv', -40.0, 'expense', ?3, ?4, 0, ?5, ?5)",
            rusqlite::params![new_id(), "1049/PP.3573.PP/. Steam", cat(&conn, "Shopping"), new_id(), now],
        )
        .unwrap();

        // Default (enriched) → drill-down shows the readable merchant.
        let rows = largest_transactions(&conn, "2026-06", None, None, false, 10).unwrap();
        assert_eq!(rows[0].description, "Steam Games");

        // Switch to original → shows the raw bank Verwendungszweck.
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('descriptionSource', 'original')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )
        .unwrap();
        let rows2 = largest_transactions(&conn, "2026-06", None, None, false, 10).unwrap();
        assert!(rows2[0].description.contains("PP.3573"));
    }

    #[test]
    fn largest_transactions_respects_a_year_period() {
        let conn = fresh_db();
        tx(&conn, "2026-02-01", "Big", -800.0, Some("Groceries"), false);
        tx(&conn, "2026-09-01", "Small", -20.0, Some("Groceries"), false);
        tx(&conn, "2025-02-01", "Old big", -900.0, Some("Groceries"), false);

        let rows = largest_transactions(&conn, "2026", None, None, false, 10).unwrap();
        assert_eq!(rows.len(), 2); // both 2026 rows, 2025 excluded
        assert_eq!(rows[0].amount, -800.0); // largest expense first (most negative)
    }

    #[test]
    fn expense_total_uses_counts_as_expense_flag() {
        let conn = fresh_db();
        // Expense category counts; internal + review categories do not.
        tx(&conn, "2026-06-01", "REWE", -200.0, Some("Groceries"), false);
        tx(&conn, "2026-06-02", "To savings", -500.0, Some("Savings"), false); // internal
        tx(&conn, "2026-06-03", "Mystery", -75.0, Some("Unknown"), false); // review
        tx(&conn, "2026-06-04", "Refund", 50.0, Some("Refunds"), false); // income
        let o = overview(&conn, "2026-06").unwrap();
        assert_eq!(o.expenses, 200.0);
        assert_eq!(o.income, 50.0);
    }

    #[test]
    fn planning_summary_fixed_variable_money_to_live_on() {
        let conn = fresh_db();
        crate::db::seed_planning_metadata(&conn).unwrap();
        tx(&conn, "2026-06-01", "Salary", 2000.0, Some("Salary"), false);
        tx(&conn, "2026-06-02", "Rent", -1000.0, Some("Rent"), false); // fixed
        tx(&conn, "2026-06-03", "REWE", -300.0, Some("Groceries"), false); // variable
        tx(&conn, "2026-06-04", "Eat", -100.0, Some("Eating Out"), false); // variable
        tx(&conn, "2026-06-05", "ToSav", -500.0, Some("Savings"), false); // internal, excluded

        let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let p = planning_summary(&conn, "2026-06", today).unwrap();
        assert_eq!(p.fixed_cost_total, 1000.0);
        assert_eq!(p.variable_spending_total, 400.0);
        assert_eq!(p.income_total, 2000.0);
        assert!(!p.income_is_estimated);
        assert!(!p.income_incomplete);
        assert_eq!(p.fixed_cost_ratio, Some(50.0));
        assert_eq!(p.money_to_live_on, 1000.0);
        assert!((p.weekly_available - 1000.0 / 4.33).abs() < 1e-6);
        // days_left = 30 - 15 + 1 = 16; remaining = 1000 - 400 = 600; daily 37.5.
        assert!((p.daily_available.unwrap() - 37.5).abs() < 1e-6);
    }

    #[test]
    fn planning_prefers_expected_income_and_subtracts_savings() {
        let conn = fresh_db();
        crate::db::seed_planning_metadata(&conn).unwrap();
        let now = now_iso();
        conn.execute(
            "INSERT INTO budget_periods (id, year, month, name, expected_income, planned_savings, notes, created_at, updated_at)
             VALUES ('p', 2026, 6, 'June 2026', 2100, 200, NULL, ?1, ?1)",
            [&now],
        )
        .unwrap();
        tx(&conn, "2026-06-02", "Rent", -1000.0, Some("Rent"), false);

        let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let p = planning_summary(&conn, "2026-06", today).unwrap();
        assert!(p.income_is_estimated);
        assert_eq!(p.income_total, 2100.0);
        assert_eq!(p.planned_savings, 200.0);
        assert_eq!(p.money_to_live_on, 900.0); // 2100 - 1000 - 200
    }

    #[test]
    fn planning_flags_incomplete_income() {
        let conn = fresh_db();
        crate::db::seed_planning_metadata(&conn).unwrap();
        tx(&conn, "2026-06-02", "Rent", -1000.0, Some("Rent"), false);
        let today = chrono::NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let p = planning_summary(&conn, "2026-06", today).unwrap();
        assert!(p.income_incomplete);
        assert_eq!(p.fixed_cost_ratio, None);
    }

    #[test]
    fn savings_rate_na_when_no_income() {
        let conn = fresh_db();
        tx(&conn, "2026-06-02", "REWE", -200.0, Some("Groceries"), false);
        let o = overview(&conn, "2026-06").unwrap();
        assert_eq!(o.income, 0.0);
        assert_eq!(o.savings_rate, None);
    }

    #[test]
    fn breakdown_has_prev_month_and_budget() {
        let conn = fresh_db();
        // Give Groceries a budget of 300.
        conn.execute(
            "UPDATE categories SET monthly_budget = 300 WHERE name = 'Groceries'",
            [],
        )
        .unwrap();
        tx(&conn, "2026-05-20", "REWE", -100.0, Some("Groceries"), false); // prev month
        tx(&conn, "2026-06-10", "REWE", -120.0, Some("Groceries"), false);
        tx(&conn, "2026-06-11", "DB", -30.0, Some("Transport"), false);

        let rows = category_breakdown(&conn, "2026-06").unwrap();
        let groceries = rows.iter().find(|r| r.category_name == "Groceries").unwrap();
        assert_eq!(groceries.amount, 120.0);
        assert_eq!(groceries.prev_amount, 100.0);
        assert_eq!(groceries.budget, Some(300.0));
        assert_eq!(groceries.remaining, Some(180.0));
        // 120 of 150 total = 80%
        assert!((groceries.percent_of_expenses - 80.0).abs() < 0.01);
    }

    #[test]
    fn uncategorized_counted_in_overview() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "Mystery", -10.0, Some("Unknown"), false);
        tx(&conn, "2026-06-02", "NoCat", -10.0, None, false);
        tx(&conn, "2026-06-03", "REWE", -10.0, Some("Groceries"), false);
        let o = overview(&conn, "2026-06").unwrap();
        assert_eq!(o.uncategorized_count, 2);
    }

    #[test]
    fn prev_month_wraps_year() {
        assert_eq!(prev_month("2026-01"), "2025-12");
        assert_eq!(prev_month("2026-06"), "2026-05");
    }

    // ---- Phase 13: dashboard MVP aggregates ----

    #[test]
    fn expense_breakdown_excludes_income_and_groups_other() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "Salary", 2000.0, Some("Salary"), false); // income
        // 9 distinct expense categories so top-8 leaves one for "Other".
        for (i, (cat_name, amt)) in [
            ("Groceries", -90.0),
            ("Rent", -80.0),
            ("Transport", -70.0),
            ("Eating Out", -60.0),
            ("Shopping", -50.0),
            ("Gaming", -40.0),
            ("Clothing", -30.0),
            ("Pharmacy", -20.0),
            ("Household Items", -10.0),
        ]
        .iter()
        .enumerate()
        {
            tx(&conn, &format!("2026-06-0{}", i + 1), cat_name, *amt, Some(cat_name), false);
        }

        let slices = expense_breakdown(&conn, "2026-06", 8).unwrap();
        // 8 categories + "Other".
        assert_eq!(slices.len(), 9);
        assert_eq!(slices.last().unwrap().category_name, "Other");
        assert_eq!(slices.last().unwrap().amount, 10.0); // Household rolled into Other
        // No income category present.
        assert!(slices.iter().all(|s| s.category_name != "Salary"));
        // Percentages sum to ~100.
        let pct: f64 = slices.iter().map(|s| s.percent).sum();
        assert!((pct - 100.0).abs() < 0.01);
    }

    #[test]
    fn income_expense_by_month_is_chronological() {
        let conn = fresh_db();
        tx(&conn, "2026-05-10", "Salary", 1000.0, Some("Salary"), false);
        tx(&conn, "2026-05-11", "REWE", -300.0, Some("Groceries"), false);
        tx(&conn, "2026-06-10", "Salary", 1200.0, Some("Salary"), false);

        let rows = income_expense_by_month(&conn, 6).unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].month, "2026-05"); // oldest first
        assert_eq!(rows[0].income, 1000.0);
        assert_eq!(rows[0].expenses, 300.0);
        assert_eq!(rows[0].balance, 700.0);
        assert_eq!(rows[1].month, "2026-06");
    }

    #[test]
    fn largest_transactions_sorted_by_magnitude() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "Small", -10.0, Some("Groceries"), false);
        tx(&conn, "2026-06-02", "Big", -500.0, Some("Rent"), false);
        tx(&conn, "2026-06-03", "Medium", -100.0, Some("Shopping"), false);
        tx(&conn, "2026-06-04", "Income", 999.0, Some("Salary"), false); // excluded

        let rows = largest_transactions(&conn, "2026-06", None, None, false, 10).unwrap();
        assert_eq!(rows.len(), 3); // income excluded
        assert_eq!(rows[0].description, "Big");
        assert_eq!(rows[1].description, "Medium");
        assert_eq!(rows[2].description, "Small");
    }

    #[test]
    fn largest_transactions_filtered_by_parent() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "REWE", -120.0, Some("Groceries"), false); // food_groceries
        tx(&conn, "2026-06-02", "Eat", -40.0, Some("Eating Out"), false); // food_groceries
        tx(&conn, "2026-06-03", "Rent", -800.0, Some("Rent"), false); // housing

        let food =
            largest_transactions(&conn, "2026-06", Some("food_groceries"), None, false, 10).unwrap();
        assert_eq!(food.len(), 2);
        assert!(food.iter().all(|r| r.description != "Rent"));
        assert_eq!(food[0].description, "REWE"); // larger first

        let housing = largest_transactions(&conn, "2026-06", Some("housing"), None, false, 10).unwrap();
        assert_eq!(housing.len(), 1);
        assert_eq!(housing[0].description, "Rent");

        // A single-category drill-down ignores the parent and other siblings.
        let groceries_id = cat(&conn, "Groceries");
        let groceries =
            largest_transactions(&conn, "2026-06", None, Some(groceries_id.as_str()), false, 10).unwrap();
        assert_eq!(groceries.len(), 1);
        assert_eq!(groceries[0].description, "REWE");
    }

    #[test]
    fn expense_groups_drill_down_by_parent_then_child() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "REWE", -120.0, Some("Groceries"), false); // food_groceries
        tx(&conn, "2026-06-02", "ALDI", -30.0, Some("Groceries"), false); // food_groceries
        tx(&conn, "2026-06-03", "Eat", -40.0, Some("Eating Out"), false); // food_groceries
        tx(&conn, "2026-06-04", "Rent", -800.0, Some("Rent"), false); // housing

        // Level 1: parent groups with totals + counts.
        let groups = expense_groups(&conn, "2026-06", None, false).unwrap();
        let food = groups.iter().find(|g| g.category_id == "food_groceries").unwrap();
        assert_eq!(food.amount, 190.0); // 120 + 30 + 40
        assert_eq!(food.count, 3);
        assert!(food.has_children);
        // Housing first (800 > 190).
        assert_eq!(groups[0].category_id, "housing");

        // Level 2: children of Food & Groceries.
        let kids = expense_groups(&conn, "2026-06", Some("food_groceries"), false).unwrap();
        let groc = kids.iter().find(|g| g.category_id == "groceries").unwrap();
        assert_eq!(groc.amount, 150.0); // REWE + ALDI
        assert_eq!(groc.count, 2);
        assert!(!groc.has_children);
        assert!(kids.iter().any(|g| g.category_id == "eating_out"));
    }

    #[test]
    fn category_spend_ranking_orders_subcategories_by_spend() {
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "REWE", -120.0, Some("Groceries"), false);
        tx(&conn, "2026-06-05", "ALDI", -30.0, Some("Groceries"), false);
        tx(&conn, "2026-06-02", "Eat", -40.0, Some("Eating Out"), false);
        tx(&conn, "2026-06-03", "Rent", -800.0, Some("Rent"), false); // other parent

        let rank = category_spend_ranking(&conn, "2026-06", "food_groceries").unwrap();
        // Groceries (150) ranks above Eating Out (40); Rent's parent is excluded.
        assert_eq!(rank[0].category_name, "Groceries");
        assert_eq!(rank[0].amount, 150.0);
        let eating = rank.iter().find(|r| r.category_name == "Eating Out").unwrap();
        assert_eq!(eating.amount, 40.0);
        assert!(rank.iter().all(|r| r.category_name != "Rent"));
    }

    #[test]
    fn top_descriptions_groups_and_qualifies_columns() {
        // Regression: `categories.description` exists too, so the joined query
        // must qualify `description` or SQLite errors with "ambiguous column".
        let conn = fresh_db();
        tx(&conn, "2026-06-01", "REWE", -10.0, Some("Groceries"), false);
        tx(&conn, "2026-06-02", "REWE", -15.0, Some("Groceries"), false);
        tx(&conn, "2026-06-03", "ALDI", -5.0, Some("Groceries"), false);
        tx(&conn, "2026-06-04", "Salary", 2000.0, Some("Salary"), false); // income excluded

        let rows = top_descriptions(&conn, "2026-06", 10).unwrap();
        assert_eq!(rows.len(), 2); // REWE (grouped) + ALDI
        assert_eq!(rows[0].description, "REWE");
        assert_eq!(rows[0].total, 25.0);
        assert_eq!(rows[0].count, 2);
    }

    #[test]
    fn savings_trend_uses_overview_definition() {
        let conn = fresh_db();
        tx(&conn, "2026-05-01", "Salary", 1000.0, Some("Salary"), false);
        tx(&conn, "2026-05-02", "REWE", -250.0, Some("Groceries"), false);
        tx(&conn, "2026-06-01", "REWE", -50.0, Some("Groceries"), false); // no income

        let trend = savings_rate_trend(&conn, 6).unwrap();
        assert_eq!(trend.len(), 2);
        assert_eq!(trend[0].month, "2026-05");
        assert_eq!(trend[0].savings_rate, Some(75.0)); // (1000-250)/1000*100
        assert_eq!(trend[1].savings_rate, None); // June: no income
    }

    #[test]
    fn category_trend_aligns_selected_categories_to_months() {
        let conn = fresh_db();
        tx(&conn, "2026-05-10", "REWE", -100.0, Some("Groceries"), false);
        tx(&conn, "2026-06-10", "REWE", -120.0, Some("Groceries"), false);
        tx(&conn, "2026-06-11", "DB", -40.0, Some("Transport"), false);

        let groceries = cat(&conn, "Groceries");
        let transport = cat(&conn, "Transport");
        let t = category_trend(&conn, &[groceries.clone(), transport.clone()], 6).unwrap();
        assert_eq!(t.months, vec!["2026-05", "2026-06"]);
        let g = t.series.iter().find(|s| s.category_id == groceries).unwrap();
        assert_eq!(g.values, vec![100.0, 120.0]);
        let tr = t.series.iter().find(|s| s.category_id == transport).unwrap();
        assert_eq!(tr.values, vec![0.0, 40.0]); // no May spend
    }

    #[test]
    fn recurring_is_conservative_about_amount_and_cadence() {
        let conn = fresh_db();
        // Steady subscription: same amount, one per month → recurring.
        tx(&conn, "2026-04-05", "NETFLIX", -12.99, Some("Subscriptions"), false);
        tx(&conn, "2026-05-05", "NETFLIX", -12.99, Some("Subscriptions"), false);
        tx(&conn, "2026-06-05", "NETFLIX", -12.99, Some("Subscriptions"), false);
        // Same merchant, wildly varying amounts → NOT recurring.
        tx(&conn, "2026-05-01", "AMAZON", -9.0, Some("Shopping"), false);
        tx(&conn, "2026-06-01", "AMAZON", -90.0, Some("Shopping"), false);

        let rows = recurring(&conn, 10).unwrap();
        // No enriched merchant on these rows → the display name is the cleaned,
        // Title-Cased payee derived from the description.
        assert!(rows.iter().any(|r| r.description == "Netflix"));
        assert!(!rows.iter().any(|r| r.description.eq_ignore_ascii_case("amazon")));
    }

    #[test]
    fn unusual_spending_flags_only_big_outliers_with_history() {
        let conn = fresh_db();
        // Five small groceries in prior months → average 10.
        for d in ["2026-03-01", "2026-03-02", "2026-04-01", "2026-04-02", "2026-05-01"] {
            tx(&conn, d, "REWE", -10.0, Some("Groceries"), false);
        }
        // This month: one normal, one huge.
        tx(&conn, "2026-06-01", "REWE", -11.0, Some("Groceries"), false); // normal
        tx(&conn, "2026-06-02", "REWE XXL", -200.0, Some("Groceries"), false); // outlier

        let rows = unusual_spending(&conn, "2026-06").unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].description, "REWE XXL");
        assert!((rows[0].typical_amount - 10.0).abs() < 0.01);
    }

    #[test]
    fn unusual_spending_quiet_without_enough_history() {
        let conn = fresh_db();
        // Only 2 prior transactions → not enough history to alert.
        tx(&conn, "2026-05-01", "REWE", -10.0, Some("Groceries"), false);
        tx(&conn, "2026-05-02", "REWE", -10.0, Some("Groceries"), false);
        tx(&conn, "2026-06-02", "REWE XXL", -200.0, Some("Groceries"), false);
        assert!(unusual_spending(&conn, "2026-06").unwrap().is_empty());
    }

    #[test]
    fn review_summary_itemizes_review_categories() {
        let conn = fresh_db();
        // tx() leaves needs_review=1 / prediction_source='unknown' (defaults).
        tx(&conn, "2026-06-01", "A", -10.0, Some("Unknown"), false); // unknown category
        tx(&conn, "2026-06-02", "B", -10.0, None, false); // uncategorized (NULL)
        tx(&conn, "2026-06-03", "C", -30.0, Some("Groceries"), false); // predicted, flagged
        conn.execute(
            "UPDATE transactions SET prediction_source='rule', prediction_confidence=0.5
             WHERE description='C'",
            [],
        )
        .unwrap();
        // A confirmed, non-review transaction: must not appear anywhere.
        tx(&conn, "2026-06-04", "D", -40.0, Some("Rent"), false);
        conn.execute(
            "UPDATE transactions SET needs_review=0, is_user_confirmed=1, prediction_source='manual'
             WHERE description='D'",
            [],
        )
        .unwrap();

        let s = review_summary(&conn).unwrap();
        assert_eq!(s.total, 3); // A, B, C still need review
        assert_eq!(s.unknown, 1); // A
        assert_eq!(s.uncategorized, 1); // B
        assert_eq!(s.correction_needed, 1); // C (low-confidence rule prediction)
        assert!((s.uncertain_amount - 50.0).abs() < 1e-9); // |A|+|B|+|C|
    }
}
