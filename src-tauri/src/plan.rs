//! Top-down monthly planning (budget redesign).
//!
//! A month's plan hangs off a `budget_period` (the "monthly plan"):
//!   expected_income
//!   − fixed commitments      (predictable obligations)
//!   − planned savings        (savings/investment allocations)
//!   = flexible money         (free to use)
//!       − flexible envelopes (soft spending targets, incl. a Buffer)
//!
//! Categories still classify transactions; *plan items* plan the month. An
//! envelope may link to one or more categories. "Spent" for envelopes/fixed
//! commitments counts only confirmed (`needs_review = 0`), non-ignored expenses
//! in the linked categories for the month.

use crate::db::{new_id, now_iso};
use crate::payments::{self, PaymentCloseRow, PlannedPayment};
use crate::{reports, AppState};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use crate::db::db_err;

const VALID_FREQUENCIES: &[&str] = &["monthly", "quarterly", "yearly", "irregular"];
const MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanPeriod {
    pub id: String,
    pub year: i64,
    pub month: i64,
    pub name: String,
    pub expected_income: f64,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedCommitment {
    pub id: String,
    pub name: String,
    pub linked_category_id: Option<String>,
    pub linked_category_name: Option<String>,
    /// All linked categories (several allowed); linked_category_* is the first.
    pub category_ids: Vec<String>,
    pub category_names: Vec<String>,
    pub planned_amount: f64,
    pub due_day: Option<i64>,
    pub frequency: String,
    pub is_active: bool,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsAllocation {
    pub id: String,
    pub name: String,
    pub linked_goal_id: Option<String>,
    pub linked_goal_name: Option<String>,
    pub linked_category_id: Option<String>,
    pub linked_category_name: Option<String>,
    pub category_ids: Vec<String>,
    pub category_names: Vec<String>,
    pub planned_amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Envelope {
    pub id: String,
    pub name: String,
    pub planned_amount: f64,
    pub sort_order: i64,
    pub is_buffer: bool,
    pub notes: Option<String>,
    pub category_ids: Vec<String>,
    pub category_names: Vec<String>,
    pub tag_names: Vec<String>,
    /// Empty = all accounts.
    pub account_ids: Vec<String>,
    pub account_names: Vec<String>,
    /// True when every linked category is an income category: the budget tracks
    /// inflow, so its amount is a target, not money taken from flexible money.
    pub is_income: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthPlan {
    pub period: PlanPeriod,
    pub fixed_commitments: Vec<FixedCommitment>,
    pub savings: Vec<SavingsAllocation>,
    pub envelopes: Vec<Envelope>,
    /// Planned irregular payments falling due this month (reduce flexible money).
    pub planned_payments: Vec<PlannedPayment>,
    pub fixed_total: f64,
    pub savings_total: f64,
    pub envelope_total: f64,
    pub planned_irregular_total: f64,
    pub flexible_money: f64,
    pub unassigned_flexible: f64,
    pub warnings: Vec<String>,
}

// Monthly-close (plan vs actual) review.

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FixedCloseRow {
    pub id: String,
    pub name: String,
    pub linked_category_id: Option<String>,
    pub linked_category_name: Option<String>,
    pub planned: f64,
    pub actual: f64,
    pub difference: f64,
    pub usage_percent: Option<f64>,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavingsCloseRow {
    pub id: String,
    pub name: String,
    pub linked_goal_name: Option<String>,
    pub planned: f64,
    pub actual: f64,
    pub difference: f64,
    pub usage_percent: Option<f64>,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvelopeCloseRow {
    pub id: String,
    pub name: String,
    pub is_buffer: bool,
    pub category_names: Vec<String>,
    pub planned: f64,
    pub spent: f64,
    /// Inflow from linked income categories (never counted as spent).
    pub received: f64,
    pub is_income: bool,
    pub remaining: f64,
    pub usage_percent: Option<f64>,
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnplannedRow {
    pub category_id: Option<String>,
    pub category_name: String,
    pub amount: f64,
    pub transaction_count: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseSummary {
    pub expected_income: f64,
    pub actual_income: f64,
    pub income_difference: f64,
    pub planned_fixed: f64,
    pub actual_fixed: f64,
    pub fixed_difference: f64,
    pub planned_savings: f64,
    pub actual_savings: f64,
    pub savings_difference: f64,
    pub planned_irregular: f64,
    pub actual_irregular: f64,
    pub irregular_difference: f64,
    pub flexible_planned: f64,
    pub flexible_spent: f64,
    pub flexible_remaining: f64,
    pub total_planned: f64,
    pub total_actual: f64,
    pub month_result: f64,
    /// Neutral framing of the flexible total (spec §14).
    pub flexible_message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CloseReview {
    pub month: String,
    pub period_name: String,
    pub summary: CloseSummary,
    pub fixed: Vec<FixedCloseRow>,
    pub savings: Vec<SavingsCloseRow>,
    pub envelopes: Vec<EnvelopeCloseRow>,
    pub planned_payments: Vec<PaymentCloseRow>,
    pub unplanned: Vec<UnplannedRow>,
    pub review_transaction_count: i64,
    pub review_amount: f64,
    pub warnings: Vec<String>,
    pub close_notes: Option<String>,
    pub is_closed: bool,
    pub closed_at: Option<String>,
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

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
    format!(
        "{} {}",
        MONTH_NAMES.get((month - 1) as usize).copied().unwrap_or(""),
        year
    )
}

fn prev_year_month(year: i64, month: i64) -> (i64, i64) {
    if month <= 1 {
        (year - 1, 12)
    } else {
        (year, month - 1)
    }
}

/// Fetch a month's budget_period id without creating it.
fn select_period_id(conn: &Connection, year: i64, month: i64) -> Result<Option<String>, String> {
    conn.query_row(
        "SELECT id FROM budget_periods WHERE year = ?1 AND month = ?2",
        rusqlite::params![year, month],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .map_err(db_err)
}

/// Get (or create) a month's budget_period id (used by mutations).
fn get_or_create_period_id(conn: &Connection, month: &str) -> Result<String, String> {
    let (year, mon) = parse_month(month)?;
    if let Some(id) = select_period_id(conn, year, mon)? {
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

/// Keep `budget_periods.planned_savings` in sync with the sum of savings
/// allocations, so the dashboard / safe-to-spend (which read that column) stay
/// correct under the new model.
fn sync_planned_savings_cache(conn: &Connection, period_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE budget_periods SET planned_savings =
            (SELECT COALESCE(SUM(planned_amount), 0) FROM savings_allocations WHERE budget_period_id = ?1),
            updated_at = ?2
         WHERE id = ?1",
        rusqlite::params![period_id, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Confirmed expense spend across an envelope's linked categories. Envelopes
/// link to *parent* categories (high-level areas), but transactions are
/// assigned to leaf subcategories, so a transaction counts when its category —
/// or its category's parent — is linked to the envelope.
pub(crate) fn envelope_spent(conn: &Connection, month: &str, envelope_id: &str) -> Result<f64, String> {
    conn.query_row(
        &format!("SELECT COALESCE(SUM(ABS(t.amount)), 0) {}", envelope_match(false)),
        rusqlite::params![envelope_id, month],
        |r| r.get(0),
    )
    .map_err(db_err)
}

/// FROM/WHERE shared by the totals and the drill-down list, so they can never
/// disagree. ?1 = envelope id, ?2 = month. A transaction matches by its
/// category link OR a tag link (OR semantics) and is counted once (no joins
/// that could multiply rows). Scope: the envelope's accounts when set (empty =
/// all), internal transfers excluded. `income = false`: expenses (amount < 0,
/// consumption); `income = true`: inflow (amount > 0 in income categories).
fn envelope_match(income: bool) -> String {
    let direction = if income {
        "t.amount > 0 AND c.id IS NOT NULL AND c.type = 'income' AND c.counts_as_income = 1"
    } else {
        "t.amount < 0 AND COALESCE(c.counts_as_expense, 1) = 1"
    };
    format!(
        "FROM transactions t
         LEFT JOIN categories c ON c.id = t.category_id
         WHERE substr(t.date, 1, 7) = ?2
           AND {direction} AND t.ignored = 0 AND t.needs_review = 0
           AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
           AND (
             NOT EXISTS (SELECT 1 FROM flexible_envelope_accounts a WHERE a.flexible_envelope_id = ?1)
             OR t.account_id IN (SELECT account_id FROM flexible_envelope_accounts WHERE flexible_envelope_id = ?1)
           )
           AND (
             (c.id IS NOT NULL AND (
               c.id IN (SELECT category_id FROM flexible_envelope_categories WHERE flexible_envelope_id = ?1)
               OR c.parent_id IN (SELECT category_id FROM flexible_envelope_categories WHERE flexible_envelope_id = ?1)))
             OR EXISTS (
               SELECT 1 FROM transaction_tags tt
               JOIN flexible_envelope_tags et ON et.tag_id = tt.tag_id
               WHERE tt.transaction_id = t.id AND et.flexible_envelope_id = ?1)
           )"
    )
}

/// Income received (inflow) on an envelope's linked income categories. Not
/// consumption: it never counts as "spent" and never makes an envelope "over".
pub(crate) fn envelope_received(conn: &Connection, month: &str, envelope_id: &str) -> Result<f64, String> {
    conn.query_row(
        &format!("SELECT COALESCE(SUM(t.amount), 0) {}", envelope_match(true)),
        rusqlite::params![envelope_id, month],
        |r| r.get(0),
    )
    .map_err(db_err)
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnvelopeTx {
    pub id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub account_name: Option<String>,
    pub category_name: Option<String>,
    /// "category" | "tag" | "both" — why the transaction counts here.
    pub matched_by: String,
    /// "expense" (consumption) | "income" (inflow).
    pub direction: String,
}

pub(crate) fn envelope_transactions_core(conn: &Connection, month: &str, envelope_id: &str) -> Result<Vec<EnvelopeTx>, String> {
    let mut out = Vec::new();
    for income in [false, true] {
        let mut stmt = conn
            .prepare(&format!(
                "SELECT t.id, t.date, t.description, t.amount,
                        (SELECT a.name FROM accounts a WHERE a.id = t.account_id), c.name,
                        (c.id IS NOT NULL AND (
                           c.id IN (SELECT category_id FROM flexible_envelope_categories WHERE flexible_envelope_id = ?1)
                           OR c.parent_id IN (SELECT category_id FROM flexible_envelope_categories WHERE flexible_envelope_id = ?1))),
                        EXISTS (SELECT 1 FROM transaction_tags tt
                                JOIN flexible_envelope_tags et ON et.tag_id = tt.tag_id
                                WHERE tt.transaction_id = t.id AND et.flexible_envelope_id = ?1)
                 {} ORDER BY t.date DESC, t.amount",
                envelope_match(income)
            ))
            .map_err(db_err)?;
        let rows = stmt
            .query_map(rusqlite::params![envelope_id, month], |r| {
                let by_cat = r.get::<_, i64>(6)? != 0;
                let by_tag = r.get::<_, i64>(7)? != 0;
                Ok(EnvelopeTx {
                    id: r.get(0)?,
                    date: r.get(1)?,
                    description: r.get(2)?,
                    amount: r.get(3)?,
                    account_name: r.get(4)?,
                    category_name: r.get(5)?,
                    matched_by: match (by_cat, by_tag) {
                        (true, true) => "both",
                        (true, false) => "category",
                        _ => "tag",
                    }
                    .to_string(),
                    direction: if income { "income" } else { "expense" }.to_string(),
                })
            })
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        out.extend(rows);
    }
    out.sort_by(|a, b| b.date.cmp(&a.date));
    Ok(out)
}

#[tauri::command]
pub fn envelope_transactions(state: State<AppState>, month: String, envelope_id: String) -> Result<Vec<EnvelopeTx>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    envelope_transactions_core(&conn, &month, &envelope_id)
}

// ---------------------------------------------------------------------------
// Read: month plan + close review
// ---------------------------------------------------------------------------

fn load_fixed(conn: &Connection, period_id: &str) -> Result<Vec<FixedCommitment>, String> {
    let mut stmt = conn
        .prepare(
            &format!(
                "SELECT f.id, f.name, f.linked_category_id, c.name, f.planned_amount,
                        f.due_day, f.frequency, f.is_active, f.notes,
                        {}, {}
                 FROM fixed_commitments f
                 LEFT JOIN categories c ON c.id = f.linked_category_id
                 WHERE f.budget_period_id = ?1
                 ORDER BY f.created_at",
                crate::multicat::ids_expr("fixed", "f.id", "f.linked_category_id"),
                crate::multicat::names_expr("fixed", "f.id", "c.name"),
            ),
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([period_id], |r| {
            Ok(FixedCommitment {
                id: r.get(0)?,
                name: r.get(1)?,
                linked_category_id: r.get(2)?,
                linked_category_name: r.get(3)?,
                planned_amount: r.get(4)?,
                due_day: r.get(5)?,
                frequency: r.get(6)?,
                is_active: r.get::<_, i64>(7)? != 0,
                notes: r.get(8)?,
                category_ids: crate::multicat::split(r.get(9)?),
                category_names: crate::multicat::split(r.get(10)?),
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn load_savings(conn: &Connection, period_id: &str) -> Result<Vec<SavingsAllocation>, String> {
    let mut stmt = conn
        .prepare(
            &format!(
                "SELECT s.id, s.name, s.linked_goal_id, g.name, s.linked_category_id, c.name, s.planned_amount,
                        {}, {}
                 FROM savings_allocations s
                 LEFT JOIN financial_goals g ON g.id = s.linked_goal_id
                 LEFT JOIN categories c ON c.id = s.linked_category_id
                 WHERE s.budget_period_id = ?1
                 ORDER BY s.created_at",
                crate::multicat::ids_expr("savings", "s.id", "s.linked_category_id"),
                crate::multicat::names_expr("savings", "s.id", "c.name"),
            ),
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([period_id], |r| {
            Ok(SavingsAllocation {
                id: r.get(0)?,
                name: r.get(1)?,
                linked_goal_id: r.get(2)?,
                linked_goal_name: r.get(3)?,
                linked_category_id: r.get(4)?,
                linked_category_name: r.get(5)?,
                planned_amount: r.get(6)?,
                category_ids: crate::multicat::split(r.get(7)?),
                category_names: crate::multicat::split(r.get(8)?),
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

fn envelope_categories(conn: &Connection, envelope_id: &str) -> Result<(Vec<String>, Vec<String>), String> {
    let mut stmt = conn
        .prepare(
            "SELECT fec.category_id, COALESCE(c.name, fec.category_id)
             FROM flexible_envelope_categories fec
             LEFT JOIN categories c ON c.id = fec.category_id
             WHERE fec.flexible_envelope_id = ?1
             ORDER BY c.sort_order, c.name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let pairs = stmt
        .query_map([envelope_id], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    let ids = pairs.iter().map(|(id, _)| id.clone()).collect();
    let names = pairs.into_iter().map(|(_, n)| n).collect();
    Ok((ids, names))
}

fn envelope_scope(conn: &Connection, envelope_id: &str) -> Result<(Vec<String>, Vec<String>, Vec<String>), String> {
    let tags: Vec<String> = conn
        .prepare("SELECT g.name FROM flexible_envelope_tags et JOIN tags g ON g.id = et.tag_id WHERE et.flexible_envelope_id = ?1 ORDER BY g.name COLLATE NOCASE")
        .map_err(db_err)?
        .query_map([envelope_id], |r| r.get(0))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    let accts: Vec<(String, String)> = conn
        .prepare("SELECT a.id, a.name FROM flexible_envelope_accounts ea JOIN accounts a ON a.id = ea.account_id WHERE ea.flexible_envelope_id = ?1 ORDER BY a.name COLLATE NOCASE")
        .map_err(db_err)?
        .query_map([envelope_id], |r| Ok((r.get(0)?, r.get(1)?)))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok((tags, accts.iter().map(|a| a.0.clone()).collect(), accts.into_iter().map(|a| a.1).collect()))
}

fn load_envelopes(conn: &Connection, period_id: &str) -> Result<Vec<Envelope>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, planned_amount, sort_order, is_buffer, notes
             FROM flexible_envelopes WHERE budget_period_id = ?1
             ORDER BY is_buffer, sort_order, name COLLATE NOCASE",
        )
        .map_err(db_err)?;
    let base = stmt
        .query_map([period_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)? != 0,
                r.get::<_, Option<String>>(5)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut out = Vec::with_capacity(base.len());
    for (id, name, planned, sort_order, is_buffer, notes) in base {
        let (category_ids, category_names) = envelope_categories(conn, &id)?;
        let (tag_names, account_ids, account_names) = envelope_scope(conn, &id)?;
        let is_income: bool = conn
            .query_row(
                "SELECT COUNT(*) > 0 AND SUM(c.type = 'income') = COUNT(*)
                 FROM flexible_envelope_categories fec JOIN categories c ON c.id = fec.category_id
                 WHERE fec.flexible_envelope_id = ?1",
                [&id],
                |r| r.get::<_, Option<i64>>(0),
            )
            .map_err(db_err)?
            .unwrap_or(0)
            != 0;
        out.push(Envelope {
            id,
            name,
            planned_amount: planned,
            sort_order,
            is_buffer,
            notes,
            category_ids,
            category_names,
            tag_names,
            account_ids,
            account_names,
            is_income,
        });
    }
    Ok(out)
}

fn month_plan(conn: &Connection, month: &str) -> Result<MonthPlan, String> {
    let (year, mon) = parse_month(month)?;
    let period = match select_period_id(conn, year, mon)? {
        Some(id) => conn
            .query_row(
                "SELECT id, year, month, name, expected_income, notes FROM budget_periods WHERE id = ?1",
                [&id],
                |r| {
                    Ok(PlanPeriod {
                        id: r.get(0)?,
                        year: r.get(1)?,
                        month: r.get(2)?,
                        name: r.get(3)?,
                        expected_income: r.get(4)?,
                        notes: r.get(5)?,
                    })
                },
            )
            .map_err(db_err)?,
        None => PlanPeriod {
            id: String::new(),
            year,
            month: mon,
            name: month_label(year, mon),
            expected_income: 0.0,
            notes: None,
        },
    };

    let (fixed_commitments, savings, envelopes) = if period.id.is_empty() {
        (Vec::new(), Vec::new(), Vec::new())
    } else {
        (
            load_fixed(conn, &period.id)?,
            load_savings(conn, &period.id)?,
            load_envelopes(conn, &period.id)?,
        )
    };

    // Planned irregular payments due this month reduce flexible money.
    let planned_payments = payments::due_in_month(conn, year as i32, mon as u32, true)?
        .into_iter()
        .filter(|p| p.include_in_planning)
        .collect::<Vec<_>>();
    let planned_irregular_total: f64 = planned_payments.iter().map(|p| p.planned_amount).sum();

    let fixed_total: f64 = fixed_commitments
        .iter()
        .filter(|f| f.is_active)
        .map(|f| f.planned_amount)
        .sum();
    let savings_total: f64 = savings.iter().map(|s| s.planned_amount).sum();
    let envelope_total: f64 = envelopes.iter().filter(|e| !e.is_income).map(|e| e.planned_amount).sum();
    let flexible_money =
        period.expected_income - fixed_total - savings_total - planned_irregular_total;
    let unassigned_flexible = flexible_money - envelope_total;

    let mut warnings = Vec::new();
    if flexible_money < 0.0 {
        warnings.push(
            "Your fixed commitments and planned savings exceed your expected income.".to_string(),
        );
    }
    if envelope_total > flexible_money {
        warnings.push(format!(
            "Your flexible envelopes exceed your available flexible money by {:.2}.",
            envelope_total - flexible_money
        ));
    }

    Ok(MonthPlan {
        period,
        fixed_commitments,
        savings,
        envelopes,
        planned_payments,
        fixed_total,
        savings_total,
        envelope_total,
        planned_irregular_total,
        flexible_money,
        unassigned_flexible,
        warnings,
    })
}

fn close_review(conn: &Connection, month: &str) -> Result<CloseReview, String> {
    let plan = month_plan(conn, month)?;
    let ov = reports::overview(conn, month)?;

    // Fixed commitments: planned vs actual (linked-category spend).
    let mut fixed = Vec::with_capacity(plan.fixed_commitments.len());
    for f in &plan.fixed_commitments {
        if !f.is_active {
            continue;
        }
        let actual = crate::multicat::spent(conn, month, &f.category_ids, true)?;
        let planned = f.planned_amount;
        fixed.push(FixedCloseRow {
            id: f.id.clone(),
            name: f.name.clone(),
            linked_category_id: f.linked_category_id.clone(),
            linked_category_name: if f.category_names.is_empty() { f.linked_category_name.clone() } else { Some(f.category_names.join(", ")) },
            planned,
            actual,
            difference: planned - actual,
            usage_percent: if planned > 0.0 { Some(actual / planned * 100.0) } else { None },
            status: if actual > planned + 0.005 { "over" } else { "ok" }.to_string(),
        });
    }

    // Savings: planned vs actual (linked-category transfers).
    let mut savings = Vec::with_capacity(plan.savings.len());
    for s in &plan.savings {
        let actual = crate::multicat::spent(conn, month, &s.category_ids, false)?;
        let planned = s.planned_amount;
        savings.push(SavingsCloseRow {
            id: s.id.clone(),
            name: s.name.clone(),
            linked_goal_name: s.linked_goal_name.clone(),
            planned,
            actual,
            difference: actual - planned,
            usage_percent: if planned > 0.0 { Some(actual / planned * 100.0) } else { None },
            status: if actual + 0.005 < planned { "under" } else { "ok" }.to_string(),
        });
    }

    // Flexible envelopes: planned vs spent.
    let mut envelopes = Vec::with_capacity(plan.envelopes.len());
    let mut any_envelope_over = false;
    for e in &plan.envelopes {
        let spent = envelope_spent(conn, month, &e.id)?;
        let planned = e.planned_amount;
        let received = envelope_received(conn, month, &e.id)?;
        let over = !e.is_income && spent > planned + 0.005;
        if over {
            any_envelope_over = true;
        }
        envelopes.push(EnvelopeCloseRow {
            id: e.id.clone(),
            name: e.name.clone(),
            is_buffer: e.is_buffer,
            category_names: e.category_names.iter().cloned().chain(e.tag_names.iter().map(|n| format!("#{n}"))).collect(),
            planned,
            spent,
            received,
            is_income: e.is_income,
            remaining: planned - spent,
            usage_percent: if planned > 0.0 { Some(spent / planned * 100.0) } else { None },
            status: if over { "over" } else { "ok" }.to_string(),
        });
    }

    // Planned irregular payments: planned vs actual (matched transactions).
    let planned_payments = payments::close_rows(conn, month)?;

    // Summary totals.
    let planned_fixed = plan.fixed_total;
    let actual_fixed: f64 = fixed.iter().map(|f| f.actual).sum();
    let planned_savings = plan.savings_total;
    let actual_savings: f64 = savings.iter().map(|s| s.actual).sum();
    let planned_irregular: f64 = planned_payments.iter().map(|p| p.planned).sum();
    let actual_irregular: f64 = planned_payments.iter().map(|p| p.actual).sum();
    let flexible_planned = plan.envelope_total;
    let flexible_spent: f64 = envelopes.iter().filter(|e| !e.is_income).map(|e| e.spent).sum();
    let total_planned = planned_fixed + planned_savings + planned_irregular + flexible_planned;
    let total_actual = actual_fixed + actual_savings + actual_irregular + flexible_spent;

    let flexible_message = if flexible_spent > flexible_planned + 0.005 {
        format!(
            "Flexible spending exceeded the plan by {:.2}.",
            flexible_spent - flexible_planned
        )
    } else if any_envelope_over {
        "Some envelopes exceeded their targets, but total flexible spending stayed within plan."
            .to_string()
    } else {
        "Flexible spending stayed within plan.".to_string()
    };

    let summary = CloseSummary {
        expected_income: plan.period.expected_income,
        actual_income: ov.income,
        income_difference: ov.income - plan.period.expected_income,
        planned_fixed,
        actual_fixed,
        fixed_difference: planned_fixed - actual_fixed,
        planned_savings,
        actual_savings,
        savings_difference: actual_savings - planned_savings,
        planned_irregular,
        actual_irregular,
        irregular_difference: planned_irregular - actual_irregular,
        flexible_planned,
        flexible_spent,
        flexible_remaining: flexible_planned - flexible_spent,
        total_planned,
        total_actual,
        month_result: ov.income - total_actual,
        flexible_message,
    };

    // Unplanned spending: confirmed expense categories not covered by any plan
    // item (envelope link, fixed commitment, or savings allocation).
    let unplanned = unplanned_spending(conn, month, &plan)?;

    let (review_transaction_count, review_amount): (i64, f64) = conn
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(ABS(amount)), 0) FROM transactions
             WHERE needs_review = 1 AND ignored = 0 AND substr(date, 1, 7) = ?1",
            [month],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_err)?;

    let mut warnings = Vec::new();
    if review_transaction_count > 0 {
        warnings.push(format!(
            "{} transaction{} still need review. Unreviewed amount: {:.2}. Monthly close may be inaccurate.",
            review_transaction_count,
            if review_transaction_count == 1 { "" } else { "s" },
            review_amount
        ));
    } else {
        warnings.push("All transactions for this month are reviewed.".to_string());
    }
    if ov.income <= 0.0 {
        warnings.push("Income appears missing for this month.".to_string());
    }

    let (year, mon) = parse_month(month)?;
    let close_notes: Option<String> = select_period_id(conn, year, mon)?
        .and_then(|id| {
            conn.query_row(
                "SELECT close_notes FROM budget_periods WHERE id = ?1",
                [&id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()
            .ok()
            .flatten()
        })
        .flatten();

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

    Ok(CloseReview {
        month: month.to_string(),
        period_name: plan.period.name,
        summary,
        fixed,
        savings,
        envelopes,
        planned_payments,
        unplanned,
        review_transaction_count,
        review_amount,
        warnings,
        close_notes,
        is_closed: closed_at.is_some(),
        closed_at,
    })
}

fn unplanned_spending(conn: &Connection, month: &str, plan: &MonthPlan) -> Result<Vec<UnplannedRow>, String> {
    // Categories already covered by the plan.
    let mut planned: std::collections::HashSet<String> = std::collections::HashSet::new();
    for e in &plan.envelopes {
        planned.extend(e.category_ids.iter().cloned());
    }
    for f in &plan.fixed_commitments {
        planned.extend(f.category_ids.iter().cloned());
    }
    for s in &plan.savings {
        planned.extend(s.category_ids.iter().cloned());
    }

    let mut stmt = conn
        .prepare(
            "SELECT t.category_id, COALESCE(c.name, '(uncategorized)'), c.parent_id,
                    COALESCE(SUM(ABS(t.amount)), 0), COUNT(*)
             FROM transactions t
             LEFT JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.amount < 0
               AND t.ignored = 0 AND t.needs_review = 0
               AND COALESCE(c.counts_as_expense, 0) = 1
               AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
             GROUP BY t.category_id
             ORDER BY SUM(ABS(t.amount)) DESC",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([month], |r| {
            Ok((
                r.get::<_, Option<String>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<String>>(2)?,
                r.get::<_, f64>(3)?,
                r.get::<_, i64>(4)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    // A row is covered if its category — or its parent — is linked to a plan
    // item (envelopes link parents; fixed/savings may link either).
    Ok(rows
        .into_iter()
        .filter(|(cid, _, parent, _, _)| {
            let by_self = cid.as_ref().is_some_and(|id| planned.contains(id));
            let by_parent = parent.as_ref().is_some_and(|p| planned.contains(p));
            !by_self && !by_parent
        })
        .map(|(category_id, category_name, _parent, amount, transaction_count)| UnplannedRow {
            category_id,
            category_name,
            amount,
            transaction_count,
        })
        .collect())
}

// ---------------------------------------------------------------------------
// Commands: reads
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn get_month_plan(state: State<AppState>, month: String) -> Result<MonthPlan, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    month_plan(&conn, &month)
}

#[tauri::command]
pub fn get_close_review(state: State<AppState>, month: String) -> Result<CloseReview, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    close_review(&conn, &month)
}

// ---------------------------------------------------------------------------
// Commands: expected income + close notes
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn save_expected_income(
    state: State<AppState>,
    month: String,
    expected_income: f64,
    notes: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    save_expected_income_core(&conn, &month, expected_income, notes)
}

fn save_expected_income_core(
    conn: &Connection,
    month: &str,
    expected_income: f64,
    notes: Option<String>,
) -> Result<(), String> {
    if expected_income < 0.0 {
        return Err("Expected income must not be negative.".to_string());
    }
    let period_id = get_or_create_period_id(conn, month)?;
    conn.execute(
        "UPDATE budget_periods SET expected_income = ?2, notes = ?3, updated_at = ?4 WHERE id = ?1",
        rusqlite::params![period_id, expected_income, notes, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

#[tauri::command]
pub fn save_close_notes(state: State<AppState>, month: String, notes: Option<String>) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    save_close_notes_core(&conn, &month, notes)
}

fn save_close_notes_core(conn: &Connection, month: &str, notes: Option<String>) -> Result<(), String> {
    let period_id = get_or_create_period_id(conn, month)?;
    let cleaned = notes.filter(|n| !n.trim().is_empty());
    conn.execute(
        "UPDATE budget_periods SET close_notes = ?2, updated_at = ?3 WHERE id = ?1",
        rusqlite::params![period_id, cleaned, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Commands: fixed commitments
// ---------------------------------------------------------------------------

fn validate_fixed(name: &str, amount: f64, due_day: Option<i64>, frequency: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if amount < 0.0 {
        return Err("Planned amount must not be negative.".to_string());
    }
    if let Some(d) = due_day {
        if !(1..=31).contains(&d) {
            return Err("Due day must be between 1 and 31.".to_string());
        }
    }
    if !VALID_FREQUENCIES.contains(&frequency) {
        return Err("Invalid frequency.".to_string());
    }
    Ok(())
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn create_fixed_commitment(
    state: State<AppState>,
    month: String,
    name: String,
    linked_category_id: Option<String>,
    planned_amount: f64,
    due_day: Option<i64>,
    frequency: String,
    notes: Option<String>,
) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_fixed_commitment_core(
        &conn,
        &month,
        &name,
        linked_category_id,
        planned_amount,
        due_day,
        &frequency,
        notes,
    )
}

#[allow(clippy::too_many_arguments)]
fn create_fixed_commitment_core(
    conn: &Connection,
    month: &str,
    name: &str,
    linked_category_id: Option<String>,
    planned_amount: f64,
    due_day: Option<i64>,
    frequency: &str,
    notes: Option<String>,
) -> Result<String, String> {
    validate_fixed(name, planned_amount, due_day, frequency)?;
    let period_id = get_or_create_period_id(conn, month)?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO fixed_commitments
            (id, budget_period_id, name, linked_category_id, planned_amount, due_day, frequency, is_active, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?9)",
        rusqlite::params![id, period_id, name.trim(), linked_category_id, planned_amount, due_day, frequency, notes, now],
    )
    .map_err(db_err)?;
    Ok(id)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_fixed_commitment(
    state: State<AppState>,
    id: String,
    name: String,
    linked_category_id: Option<String>,
    planned_amount: f64,
    due_day: Option<i64>,
    frequency: String,
    is_active: bool,
    notes: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_fixed_commitment_core(
        &conn,
        &id,
        &name,
        linked_category_id,
        planned_amount,
        due_day,
        &frequency,
        is_active,
        notes,
    )
}

#[allow(clippy::too_many_arguments)]
fn update_fixed_commitment_core(
    conn: &Connection,
    id: &str,
    name: &str,
    linked_category_id: Option<String>,
    planned_amount: f64,
    due_day: Option<i64>,
    frequency: &str,
    is_active: bool,
    notes: Option<String>,
) -> Result<(), String> {
    validate_fixed(name, planned_amount, due_day, frequency)?;
    let changed = conn
        .execute(
            "UPDATE fixed_commitments SET name = ?2, linked_category_id = ?3, planned_amount = ?4,
                due_day = ?5, frequency = ?6, is_active = ?7, notes = ?8, updated_at = ?9
             WHERE id = ?1",
            rusqlite::params![id, name.trim(), linked_category_id, planned_amount, due_day, frequency, is_active as i64, notes, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Fixed commitment not found.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn delete_fixed_commitment(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_fixed_commitment_core(&conn, &id)
}

fn delete_fixed_commitment_core(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM item_categories WHERE kind = 'fixed' AND item_id = ?1", [id]).map_err(db_err)?;
    conn.execute("DELETE FROM fixed_commitments WHERE id = ?1", [id])
        .map_err(db_err)?;
    Ok(())
}

/// Copy the previous month's active fixed commitments into this month (no
/// duplicates by name). Returns the number copied.
#[tauri::command]
pub fn copy_fixed_commitments_from_previous(state: State<AppState>, month: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    copy_fixed_commitments_from_previous_core(&conn, &month)
}

fn copy_fixed_commitments_from_previous_core(conn: &Connection, month: &str) -> Result<usize, String> {
    let (year, mon) = parse_month(month)?;
    let (py, pm) = prev_year_month(year, mon);
    let Some(prev_id) = select_period_id(conn, py, pm)? else {
        return Ok(0);
    };
    let target_id = get_or_create_period_id(conn, month)?;
    let now = now_iso();

    let mut stmt = conn
        .prepare(
            "SELECT name, linked_category_id, planned_amount, due_day, frequency, notes, id
             FROM fixed_commitments WHERE budget_period_id = ?1 AND is_active = 1",
        )
        .map_err(db_err)?;
    let prev: Vec<(String, Option<String>, f64, Option<i64>, String, Option<String>, String)> = stmt
        .query_map([&prev_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut copied = 0usize;
    for (name, cat, amount, due_day, frequency, notes, prev_item_id) in prev {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM fixed_commitments WHERE budget_period_id = ?1 AND name = ?2",
                rusqlite::params![target_id, name],
                |_| Ok(true),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or(false);
        if exists {
            continue;
        }
        let new_item = new_id();
        conn.execute(
            "INSERT INTO fixed_commitments
                (id, budget_period_id, name, linked_category_id, planned_amount, due_day, frequency, is_active, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 1, ?8, ?9, ?9)",
            rusqlite::params![new_item, target_id, name, cat, amount, due_day, frequency, notes, now],
        )
        .map_err(db_err)?;
        crate::multicat::copy_item(conn, "fixed", &prev_item_id, &new_item)?;
        copied += 1;
    }
    Ok(copied)
}

// ---------------------------------------------------------------------------
// Commands: savings allocations
// ---------------------------------------------------------------------------

fn validate_savings(name: &str, amount: f64) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if amount < 0.0 {
        return Err("Planned amount must not be negative.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn create_savings_allocation(
    state: State<AppState>,
    month: String,
    name: String,
    linked_goal_id: Option<String>,
    linked_category_id: Option<String>,
    planned_amount: f64,
) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_savings_allocation_core(&conn, &month, &name, linked_goal_id, linked_category_id, planned_amount)
}

fn create_savings_allocation_core(
    conn: &Connection,
    month: &str,
    name: &str,
    linked_goal_id: Option<String>,
    linked_category_id: Option<String>,
    planned_amount: f64,
) -> Result<String, String> {
    validate_savings(name, planned_amount)?;
    let period_id = get_or_create_period_id(conn, month)?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO savings_allocations
            (id, budget_period_id, name, linked_goal_id, linked_category_id, planned_amount, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)",
        rusqlite::params![id, period_id, name.trim(), linked_goal_id, linked_category_id, planned_amount, now],
    )
    .map_err(db_err)?;
    sync_planned_savings_cache(conn, &period_id)?;
    Ok(id)
}

#[tauri::command]
pub fn update_savings_allocation(
    state: State<AppState>,
    id: String,
    name: String,
    linked_goal_id: Option<String>,
    linked_category_id: Option<String>,
    planned_amount: f64,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_savings_allocation_core(&conn, &id, &name, linked_goal_id, linked_category_id, planned_amount)
}

fn update_savings_allocation_core(
    conn: &Connection,
    id: &str,
    name: &str,
    linked_goal_id: Option<String>,
    linked_category_id: Option<String>,
    planned_amount: f64,
) -> Result<(), String> {
    validate_savings(name, planned_amount)?;
    let period_id: Option<String> = conn
        .query_row(
            "SELECT budget_period_id FROM savings_allocations WHERE id = ?1",
            [&id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    let Some(period_id) = period_id else {
        return Err("Savings allocation not found.".to_string());
    };
    conn.execute(
        "UPDATE savings_allocations SET name = ?2, linked_goal_id = ?3, linked_category_id = ?4,
            planned_amount = ?5, updated_at = ?6 WHERE id = ?1",
        rusqlite::params![id, name.trim(), linked_goal_id, linked_category_id, planned_amount, now_iso()],
    )
    .map_err(db_err)?;
    sync_planned_savings_cache(conn, &period_id)?;
    Ok(())
}

#[tauri::command]
pub fn delete_savings_allocation(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_savings_allocation_core(&conn, &id)
}

fn delete_savings_allocation_core(conn: &Connection, id: &str) -> Result<(), String> {
    let period_id: Option<String> = conn
        .query_row(
            "SELECT budget_period_id FROM savings_allocations WHERE id = ?1",
            [id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    conn.execute("DELETE FROM item_categories WHERE kind = 'savings' AND item_id = ?1", [id]).map_err(db_err)?;
    conn.execute("DELETE FROM savings_allocations WHERE id = ?1", [id])
        .map_err(db_err)?;
    if let Some(pid) = period_id {
        sync_planned_savings_cache(conn, &pid)?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Commands: flexible envelopes
// ---------------------------------------------------------------------------

fn set_envelope_categories(conn: &Connection, envelope_id: &str, category_ids: &[String]) -> Result<(), String> {
    conn.execute(
        "DELETE FROM flexible_envelope_categories WHERE flexible_envelope_id = ?1",
        [envelope_id],
    )
    .map_err(db_err)?;
    let now = now_iso();
    for cid in category_ids {
        conn.execute(
            "INSERT OR IGNORE INTO flexible_envelope_categories
                (id, flexible_envelope_id, category_id, created_at)
             VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![new_id(), envelope_id, cid, now],
        )
        .map_err(db_err)?;
    }
    Ok(())
}

#[tauri::command]
pub fn create_envelope(
    state: State<AppState>,
    month: String,
    name: String,
    planned_amount: f64,
    is_buffer: bool,
    notes: Option<String>,
    category_ids: Vec<String>,
) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_envelope_core(&conn, &month, &name, planned_amount, is_buffer, notes, &category_ids)
}

#[allow(clippy::too_many_arguments)]
fn create_envelope_core(
    conn: &Connection,
    month: &str,
    name: &str,
    planned_amount: f64,
    is_buffer: bool,
    notes: Option<String>,
    category_ids: &[String],
) -> Result<String, String> {
    if name.trim().is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if planned_amount < 0.0 {
        return Err("Planned amount must not be negative.".to_string());
    }
    let period_id = get_or_create_period_id(conn, month)?;
    // Append after existing envelopes.
    let next_sort: i64 = conn
        .query_row(
            "SELECT COALESCE(MAX(sort_order), -1) + 1 FROM flexible_envelopes WHERE budget_period_id = ?1",
            [&period_id],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO flexible_envelopes
            (id, budget_period_id, name, planned_amount, sort_order, is_buffer, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
        rusqlite::params![id, period_id, name.trim(), planned_amount, next_sort, is_buffer as i64, notes, now],
    )
    .map_err(db_err)?;
    set_envelope_categories(conn, &id, category_ids)?;
    Ok(id)
}

#[tauri::command]
pub fn update_envelope(
    state: State<AppState>,
    id: String,
    name: String,
    planned_amount: f64,
    is_buffer: bool,
    notes: Option<String>,
    category_ids: Vec<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_envelope_core(&conn, &id, &name, planned_amount, is_buffer, notes, &category_ids)
}

#[allow(clippy::too_many_arguments)]
fn update_envelope_core(
    conn: &Connection,
    id: &str,
    name: &str,
    planned_amount: f64,
    is_buffer: bool,
    notes: Option<String>,
    category_ids: &[String],
) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if planned_amount < 0.0 {
        return Err("Planned amount must not be negative.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE flexible_envelopes SET name = ?2, planned_amount = ?3, is_buffer = ?4, notes = ?5, updated_at = ?6
             WHERE id = ?1",
            rusqlite::params![id, name.trim(), planned_amount, is_buffer as i64, notes, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Envelope not found.".to_string());
    }
    set_envelope_categories(conn, id, category_ids)?;
    Ok(())
}

#[tauri::command]
pub fn delete_envelope(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_envelope_core(&conn, &id)
}

fn delete_envelope_core(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM flexible_envelopes WHERE id = ?1", [id])
        .map_err(db_err)?;
    Ok(())
}

/// Copy the previous month's envelopes (and their category links) into this
/// month, skipping envelopes whose name already exists. Returns the count.
#[tauri::command]
pub fn copy_envelopes_from_previous(state: State<AppState>, month: String) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    copy_envelopes_from_previous_core(&conn, &month)
}

fn copy_envelopes_from_previous_core(conn: &Connection, month: &str) -> Result<usize, String> {
    let (year, mon) = parse_month(month)?;
    let (py, pm) = prev_year_month(year, mon);
    let Some(prev_id) = select_period_id(conn, py, pm)? else {
        return Ok(0);
    };
    let target_id = get_or_create_period_id(conn, month)?;
    let prev = load_envelopes(conn, &prev_id)?;
    let now = now_iso();

    let mut copied = 0usize;
    for e in prev {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM flexible_envelopes WHERE budget_period_id = ?1 AND name = ?2",
                rusqlite::params![target_id, e.name],
                |_| Ok(true),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or(false);
        if exists {
            continue;
        }
        let new_env_id = new_id();
        conn.execute(
            "INSERT INTO flexible_envelopes
                (id, budget_period_id, name, planned_amount, sort_order, is_buffer, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
            rusqlite::params![new_env_id, target_id, e.name, e.planned_amount, e.sort_order, e.is_buffer as i64, e.notes, now],
        )
        .map_err(db_err)?;
        set_envelope_categories(conn, &new_env_id, &e.category_ids)?;
        crate::tags::set_envelope_scope_core(conn, &new_env_id, &e.tag_names, &e.account_ids)?;
        copied += 1;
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

    fn add_tx(conn: &Connection, date: &str, amount: f64, category: &str, needs_review: i64) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, 'x', ?3, 'expense', ?4, ?5, ?6, 0, ?7, ?7)",
            rusqlite::params![new_id(), date, amount, category, new_id(), needs_review, now],
        )
        .unwrap();
    }

    fn pid(conn: &Connection, month: &str) -> String {
        get_or_create_period_id(conn, month).unwrap()
    }

    #[test]
    fn flexible_money_subtracts_fixed_and_savings() {
        let conn = fresh_db();
        set_income(&conn, "2026-06", 2100.0);
        add_fixed(&conn, "2026-06", "Rent", Some("rent"), 650.0);
        add_fixed(&conn, "2026-06", "Internet", None, 270.0);
        add_savings(&conn, "2026-06", "Emergency", Some("emergency_fund"), 250.0);
        add_envelope(&conn, "2026-06", "Groceries", 300.0, &["groceries"]);

        let plan = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan.fixed_total, 920.0);
        assert_eq!(plan.savings_total, 250.0);
        assert_eq!(plan.envelope_total, 300.0);
        assert_eq!(plan.flexible_money, 930.0); // 2100 - 920 - 250
        assert_eq!(plan.unassigned_flexible, 630.0); // 930 - 300

        // planned_savings cache mirrors savings allocations (dashboard reads it).
        let cached: f64 = conn
            .query_row(
                "SELECT planned_savings FROM budget_periods WHERE id = ?1",
                [pid(&conn, "2026-06")],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cached, 250.0);
    }

    #[test]
    fn envelope_warns_when_over_flexible_money() {
        let conn = fresh_db();
        set_income(&conn, "2026-06", 1000.0);
        add_envelope(&conn, "2026-06", "Groceries", 800.0, &["groceries"]);
        add_envelope(&conn, "2026-06", "Lifestyle", 400.0, &["eating_out"]);
        let plan = month_plan(&conn, "2026-06").unwrap();
        assert!(plan.warnings.iter().any(|w| w.contains("exceed your available flexible money")));
    }

    #[test]
    fn close_review_compares_planned_vs_actual() {
        let conn = fresh_db();
        set_income(&conn, "2026-06", 2000.0);
        add_tx(&conn, "2026-06-01", 1980.0, "salary", 0); // actual income

        // Fixed: rent planned 650, actual 650.
        add_fixed(&conn, "2026-06", "Rent", Some("rent"), 650.0);
        add_tx(&conn, "2026-06-01", -650.0, "rent", 0);

        // Savings: emergency planned 150, actual 100 (under).
        add_savings(&conn, "2026-06", "Emergency", Some("emergency_fund"), 150.0);
        add_tx(&conn, "2026-06-02", -100.0, "emergency_fund", 0);

        // Envelope: groceries planned 300, spent 320 (over).
        add_envelope(&conn, "2026-06", "Groceries", 300.0, &["groceries"]);
        add_tx(&conn, "2026-06-03", -320.0, "groceries", 0);

        // Unplanned: gaming spend with no plan item.
        add_tx(&conn, "2026-06-04", -40.0, "gaming", 0);
        // Needs-review tx is excluded from actuals.
        add_tx(&conn, "2026-06-05", -90.0, "groceries", 1);

        let r = close_review(&conn, "2026-06").unwrap();
        assert_eq!(r.summary.expected_income, 2000.0);
        assert_eq!(r.summary.actual_income, 1980.0);
        assert_eq!(r.summary.income_difference, -20.0);

        let rent = r.fixed.iter().find(|f| f.name == "Rent").unwrap();
        assert_eq!(rent.actual, 650.0);
        assert_eq!(rent.status, "ok");

        let em = r.savings.iter().find(|s| s.name == "Emergency").unwrap();
        assert_eq!(em.actual, 100.0);
        assert_eq!(em.status, "under");

        let groc = r.envelopes.iter().find(|e| e.name == "Groceries").unwrap();
        assert_eq!(groc.spent, 320.0); // review tx excluded
        assert_eq!(groc.status, "over");

        // Unplanned shows gaming, not the planned groceries.
        assert!(r.unplanned.iter().any(|u| u.category_name.eq_ignore_ascii_case("gaming")));
        assert!(r.unplanned.iter().all(|u| u.category_id.as_deref() != Some("groceries")));

        assert_eq!(r.review_transaction_count, 1);
        assert!(r.warnings.iter().any(|w| w.contains("need review")));
    }

    #[test]
    fn envelope_linked_to_parent_sums_child_spend() {
        let conn = fresh_db();
        set_income(&conn, "2026-06", 2000.0);
        // One envelope linked to the *parent* food_groceries.
        add_envelope(&conn, "2026-06", "Food", 400.0, &["food_groceries"]);
        add_tx(&conn, "2026-06-02", -120.0, "groceries", 0); // child
        add_tx(&conn, "2026-06-03", -60.0, "eating_out", 0); // child
        add_tx(&conn, "2026-06-04", -50.0, "gaming", 0); // unrelated parent

        let r = close_review(&conn, "2026-06").unwrap();
        let food = r.envelopes.iter().find(|e| e.name == "Food").unwrap();
        assert_eq!(food.spent, 180.0); // groceries + eating_out, not gaming
        assert_eq!(food.status, "ok");

        // The covered children are not also shown as unplanned; gaming is.
        assert!(r.unplanned.iter().all(|u| u.category_id.as_deref() != Some("groceries")));
        assert!(r.unplanned.iter().all(|u| u.category_id.as_deref() != Some("eating_out")));
        assert!(r.unplanned.iter().any(|u| u.category_id.as_deref() == Some("gaming")));
    }

    #[test]
    fn migration_turns_category_budgets_into_envelopes() {
        let conn = fresh_db();
        crate::db::seed_default_settings(&conn).unwrap();
        let period = pid(&conn, "2026-06");
        let now = now_iso();
        conn.execute(
            "INSERT INTO category_budgets (id, budget_period_id, category_id, amount, rollover_enabled, notes, created_at, updated_at)
             VALUES (?1, ?2, 'groceries', 300.0, 0, NULL, ?3, ?3)",
            rusqlite::params![new_id(), period, now],
        )
        .unwrap();

        crate::db::migrate_category_budgets_to_envelopes(&conn).unwrap();
        let plan = month_plan(&conn, "2026-06").unwrap();
        let env = plan.envelopes.iter().find(|e| e.planned_amount == 300.0).unwrap();
        assert!(env.category_ids.iter().any(|c| c == "groceries"));

        // Idempotent: a second run does not duplicate.
        crate::db::migrate_category_budgets_to_envelopes(&conn).unwrap();
        let plan2 = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan2.envelopes.len(), 1);
    }

    // --- test helpers delegating to the real command cores ---

    fn set_income(conn: &Connection, month: &str, income: f64) {
        save_expected_income_core(conn, month, income, None).unwrap();
    }

    fn add_fixed(conn: &Connection, month: &str, name: &str, cat: Option<&str>, amount: f64) {
        create_fixed_commitment_core(
            conn,
            month,
            name,
            cat.map(|c| c.to_string()),
            amount,
            None,
            "monthly",
            None,
        )
        .unwrap();
    }

    fn add_savings(conn: &Connection, month: &str, name: &str, cat: Option<&str>, amount: f64) {
        create_savings_allocation_core(
            conn,
            month,
            name,
            None,
            cat.map(|c| c.to_string()),
            amount,
        )
        .unwrap();
    }

    fn add_envelope(conn: &Connection, month: &str, name: &str, amount: f64, cats: &[&str]) {
        let owned: Vec<String> = cats.iter().map(|c| c.to_string()).collect();
        create_envelope_core(conn, month, name, amount, false, None, &owned).unwrap();
    }

    #[test]
    fn fixed_commitment_crud_and_validation() {
        let conn = fresh_db();
        // Validation failures.
        assert!(create_fixed_commitment_core(&conn, "2026-06", "  ", None, 10.0, None, "monthly", None).is_err());
        assert!(create_fixed_commitment_core(&conn, "2026-06", "X", None, -1.0, None, "monthly", None).is_err());
        assert!(create_fixed_commitment_core(&conn, "2026-06", "X", None, 10.0, Some(40), "monthly", None).is_err());
        assert!(create_fixed_commitment_core(&conn, "2026-06", "X", None, 10.0, None, "weekly", None).is_err());

        let id = create_fixed_commitment_core(
            &conn, "2026-06", "Rent", Some("rent".into()), 650.0, Some(1), "monthly", None,
        )
        .unwrap();
        let plan = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan.fixed_commitments.len(), 1);
        assert_eq!(plan.fixed_total, 650.0);

        update_fixed_commitment_core(
            &conn, &id, "Rent+", Some("rent".into()), 700.0, Some(2), "monthly", true, Some("note".into()),
        )
        .unwrap();
        let plan2 = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan2.fixed_commitments[0].name, "Rent+");
        assert_eq!(plan2.fixed_total, 700.0);

        // Deactivating drops it from the active total.
        update_fixed_commitment_core(
            &conn, &id, "Rent+", Some("rent".into()), 700.0, None, "monthly", false, None,
        )
        .unwrap();
        assert_eq!(month_plan(&conn, "2026-06").unwrap().fixed_total, 0.0);

        // Update missing errors; delete removes the row.
        assert!(update_fixed_commitment_core(&conn, "ghost", "X", None, 1.0, None, "monthly", true, None).is_err());
        delete_fixed_commitment_core(&conn, &id).unwrap();
        assert!(month_plan(&conn, "2026-06").unwrap().fixed_commitments.is_empty());
    }

    #[test]
    fn savings_crud_syncs_cache() {
        let conn = fresh_db();
        assert!(create_savings_allocation_core(&conn, "2026-06", " ", None, None, 10.0).is_err());
        assert!(create_savings_allocation_core(&conn, "2026-06", "X", None, None, -1.0).is_err());

        let id = create_savings_allocation_core(
            &conn, "2026-06", "Emergency", None, Some("emergency_fund".into()), 200.0,
        )
        .unwrap();
        let cached = |c: &Connection| -> f64 {
            c.query_row(
                "SELECT planned_savings FROM budget_periods WHERE year = 2026 AND month = 6",
                [],
                |r| r.get(0),
            )
            .unwrap()
        };
        assert_eq!(cached(&conn), 200.0);

        update_savings_allocation_core(&conn, &id, "Emergency", None, Some("emergency_fund".into()), 300.0).unwrap();
        assert_eq!(cached(&conn), 300.0);
        assert!(update_savings_allocation_core(&conn, "ghost", "X", None, None, 1.0).is_err());

        delete_savings_allocation_core(&conn, &id).unwrap();
        assert_eq!(cached(&conn), 0.0);
    }

    #[test]
    fn envelope_crud_and_categories() {
        let conn = fresh_db();
        assert!(create_envelope_core(&conn, "2026-06", " ", 10.0, false, None, &[]).is_err());
        assert!(create_envelope_core(&conn, "2026-06", "X", -1.0, false, None, &[]).is_err());

        let id = create_envelope_core(
            &conn, "2026-06", "Groceries", 300.0, false, None, &["groceries".to_string()],
        )
        .unwrap();
        let plan = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan.envelopes.len(), 1);
        assert_eq!(plan.envelopes[0].category_ids, vec!["groceries".to_string()]);

        update_envelope_core(
            &conn, &id, "Food", 350.0, false, None, &["groceries".to_string(), "eating_out".to_string()],
        )
        .unwrap();
        let plan2 = month_plan(&conn, "2026-06").unwrap();
        assert_eq!(plan2.envelopes[0].name, "Food");
        assert_eq!(plan2.envelopes[0].planned_amount, 350.0);
        assert_eq!(plan2.envelopes[0].category_ids.len(), 2);

        assert!(update_envelope_core(&conn, "ghost", "X", 1.0, false, None, &[]).is_err());
        delete_envelope_core(&conn, &id).unwrap();
        assert!(month_plan(&conn, "2026-06").unwrap().envelopes.is_empty());
    }

    #[test]
    fn save_income_and_notes_and_copy_from_previous() {
        let conn = fresh_db();
        assert!(save_expected_income_core(&conn, "2026-06", -5.0, None).is_err());
        save_expected_income_core(&conn, "2026-06", 2000.0, Some("plan".into())).unwrap();
        assert_eq!(month_plan(&conn, "2026-06").unwrap().period.expected_income, 2000.0);

        save_close_notes_core(&conn, "2026-06", Some("done".into())).unwrap();
        let notes: Option<String> = conn
            .query_row(
                "SELECT close_notes FROM budget_periods WHERE year = 2026 AND month = 6",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(notes.as_deref(), Some("done"));
        // Blank notes are stored as NULL.
        save_close_notes_core(&conn, "2026-06", Some("   ".into())).unwrap();
        let cleared: Option<String> = conn
            .query_row(
                "SELECT close_notes FROM budget_periods WHERE year = 2026 AND month = 6",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cleared, None);

        // Set up June with plan items, then copy into July.
        add_fixed(&conn, "2026-06", "Rent", Some("rent"), 650.0);
        add_envelope(&conn, "2026-06", "Groceries", 300.0, &["groceries"]);
        assert_eq!(copy_fixed_commitments_from_previous_core(&conn, "2026-07").unwrap(), 1);
        assert_eq!(copy_envelopes_from_previous_core(&conn, "2026-07").unwrap(), 1);
        // Idempotent: copying again skips duplicates by name.
        assert_eq!(copy_fixed_commitments_from_previous_core(&conn, "2026-07").unwrap(), 0);
        assert_eq!(copy_envelopes_from_previous_core(&conn, "2026-07").unwrap(), 0);

        let july = month_plan(&conn, "2026-07").unwrap();
        assert_eq!(july.fixed_commitments.len(), 1);
        assert_eq!(july.envelopes.len(), 1);
        assert_eq!(july.envelopes[0].category_ids, vec!["groceries".to_string()]);

        // No previous month → nothing copied.
        assert_eq!(copy_fixed_commitments_from_previous_core(&conn, "2030-01").unwrap(), 0);
    }
}
