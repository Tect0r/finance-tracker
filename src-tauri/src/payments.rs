//! Planned (irregular) payments — known future expenses that aren't normal
//! monthly costs: yearly insurance, annual licenses, quarterly bills, car tax,
//! memberships, one-off planned expenses.
//!
//! Distinct from Fixed Commitments (normal monthly obligations) and Flexible
//! Envelopes (soft targets). Planned irregular payments reduce flexible money in
//! the month they fall due and surface on the dashboard as an early warning.
//! Recurring occurrences are computed dynamically from `due_date` + `frequency`
//! (no duplicate rows).

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::{Datelike, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use tauri::State;

use crate::db::db_err;

const VALID_FREQUENCIES: &[&str] = &["once", "monthly", "quarterly", "yearly", "custom"];
const VALID_PAYMENT_TYPES: &[&str] = &[
    "irregular", "insurance", "subscription", "tax", "membership", "software",
    "car", "health", "education", "savings", "other",
];
const VALID_STATUSES: &[&str] = &["planned", "paid", "skipped", "cancelled"];
const VALID_MATCH_SOURCES: &[&str] = &["manual", "auto", "suggested"];

const AMOUNT_TOLERANCE: f64 = 5.0;
const DATE_WINDOW_DAYS: i64 = 7;

const MONTH_NAMES: [&str; 12] = [
    "January", "February", "March", "April", "May", "June", "July", "August",
    "September", "October", "November", "December",
];

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlannedPayment {
    pub id: String,
    pub name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    /// All linked categories (several allowed); category_* is the first.
    pub category_ids: Vec<String>,
    pub category_names: Vec<String>,
    pub planned_amount: f64,
    pub due_date: String,
    pub frequency: String,
    pub payment_type: String,
    pub include_in_planning: bool,
    pub status: String,
    pub notes: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingItem {
    pub id: String,
    pub name: String,
    pub planned_amount: f64,
    pub payment_type: String,
    pub category_name: Option<String>,
    pub occurrence_date: String,
    pub days_until: i64,
    pub severity: String, // overdue | urgent | soon | normal
    pub status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingMonthGroup {
    pub month: String, // YYYY-MM
    pub label: String,
    pub total: f64,
    pub items: Vec<UpcomingItem>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingSummary {
    pub next_month_total: f64,
    pub next_month_count: i64,
    pub next3_months_total: f64,
    pub items: Vec<UpcomingItem>,
    pub by_month: Vec<UpcomingMonthGroup>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaymentCloseRow {
    pub id: String,
    pub name: String,
    pub category_name: Option<String>,
    pub planned: f64,
    pub actual: f64,
    pub due_date: String,
    pub difference: f64,
    pub status: String,
    pub matched_count: i64,
    pub found: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MatchCandidate {
    pub transaction_id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub category_name: Option<String>,
    pub already_matched: bool,
}

// ---------------------------------------------------------------------------
// Date / occurrence helpers
// ---------------------------------------------------------------------------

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

fn add_months(d: NaiveDate, n: u32) -> NaiveDate {
    let m0 = d.month0() + n;
    let year = d.year() + (m0 / 12) as i32;
    let month = m0 % 12 + 1;
    let day = (d.day() as i64).min(days_in_month(year, month)) as u32;
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or(d)
}

/// Recurrence period in months, or None for non-recurring (once/custom).
fn period_months(frequency: &str) -> Option<u32> {
    match frequency {
        "monthly" => Some(1),
        "quarterly" => Some(3),
        "yearly" => Some(12),
        _ => None,
    }
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

fn month_label(year: i32, month: u32) -> String {
    format!(
        "{} {}",
        MONTH_NAMES.get((month - 1) as usize).copied().unwrap_or(""),
        year
    )
}

/// True if the payment has an occurrence in calendar (year, month), recurring
/// from its due_date by its frequency. Month-level (day ignored).
fn occurs_in_month(due: NaiveDate, frequency: &str, year: i32, month: u32) -> bool {
    let diff = (year - due.year()) * 12 + (month as i32 - due.month() as i32);
    match period_months(frequency) {
        None => diff == 0, // once / custom
        Some(p) => diff >= 0 && diff % p as i32 == 0,
    }
}

/// Relevant occurrence dates for the dashboard preview: recently-overdue (within
/// 31 days) plus everything up to `to`. For once/custom, the single due_date if
/// it's not after the window (overdue of any age is still shown).
fn dashboard_occurrences(due: NaiveDate, frequency: &str, today: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    match period_months(frequency) {
        None => {
            if due <= to {
                vec![due]
            } else {
                vec![]
            }
        }
        Some(p) => {
            let lookback = today - chrono::Duration::days(31);
            let mut occ = due;
            // Skip occurrences older than the lookback window.
            let mut guard = 0;
            while occ < lookback && guard < 1000 {
                occ = add_months(occ, p);
                guard += 1;
            }
            let mut out = Vec::new();
            let mut guard2 = 0;
            while occ <= to && guard2 < 1000 {
                out.push(occ);
                occ = add_months(occ, p);
                guard2 += 1;
            }
            out
        }
    }
}

fn severity(days_until: i64) -> &'static str {
    if days_until < 0 {
        "overdue"
    } else if days_until <= 7 {
        "urgent"
    } else if days_until <= 30 {
        "soon"
    } else {
        "normal"
    }
}

// ---------------------------------------------------------------------------
// Loading
// ---------------------------------------------------------------------------

fn select_sql() -> String {
    format!(
        "SELECT p.id, p.name, p.category_id, c.name, p.planned_amount, p.due_date,
            p.frequency, p.payment_type, p.include_in_planning, p.status, p.notes,
            {}, {}
         FROM planned_payments p LEFT JOIN categories c ON c.id = p.category_id",
        crate::multicat::ids_expr("payment", "p.id", "p.category_id"),
        crate::multicat::names_expr("payment", "p.id", "c.name"),
    )
}

fn row_to_payment(r: &rusqlite::Row) -> rusqlite::Result<PlannedPayment> {
    Ok(PlannedPayment {
        id: r.get(0)?,
        name: r.get(1)?,
        category_id: r.get(2)?,
        category_name: r.get(3)?,
        planned_amount: r.get(4)?,
        due_date: r.get(5)?,
        frequency: r.get(6)?,
        payment_type: r.get(7)?,
        include_in_planning: r.get::<_, i64>(8)? != 0,
        status: r.get(9)?,
        notes: r.get(10)?,
        category_ids: crate::multicat::split(r.get(11)?),
        category_names: crate::multicat::split(r.get(12)?),
    })
}

fn load_all(conn: &Connection) -> Result<Vec<PlannedPayment>, String> {
    let mut stmt = conn
        .prepare(&format!("{} ORDER BY p.due_date", select_sql()))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_payment)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Budget / close integration (called from plan.rs)
// ---------------------------------------------------------------------------

/// Planned irregular payments due in (year, month) — include_in_planning + not
/// cancelled. `planned_only` keeps just status='planned' (for the flexible-money
/// reduction); false keeps planned/paid/skipped (for monthly-close display).
pub(crate) fn due_in_month(
    conn: &Connection,
    year: i32,
    month: u32,
    planned_only: bool,
) -> Result<Vec<PlannedPayment>, String> {
    let all = load_all(conn)?;
    Ok(all
        .into_iter()
        .filter(|p| p.status != "cancelled")
        .filter(|p| !planned_only || p.status == "planned")
        .filter(|p| parse_date(&p.due_date).is_some_and(|d| occurs_in_month(d, &p.frequency, year, month)))
        .collect())
}

/// Actual paid amount matched to a planned payment within (year, month):
/// sum of |amount| of its matched transactions dated that month.
fn matched_actual(conn: &Connection, payment_id: &str, month: &str) -> Result<(f64, i64), String> {
    conn.query_row(
        "SELECT COALESCE(SUM(ABS(t.amount)), 0), COUNT(*)
         FROM planned_payment_matches m
         JOIN transactions t ON t.id = m.transaction_id
         WHERE m.planned_payment_id = ?1 AND substr(t.date, 1, 7) = ?2",
        rusqlite::params![payment_id, month],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .map_err(db_err)
}

/// Planned-vs-actual rows for the monthly close (payments due that month).
pub(crate) fn close_rows(conn: &Connection, month: &str) -> Result<Vec<PaymentCloseRow>, String> {
    let (year, mon) = parse_year_month(month)?;
    let due = due_in_month(conn, year, mon, false)?;
    let mut out = Vec::with_capacity(due.len());
    for p in due {
        let (actual, matched_count) = matched_actual(conn, &p.id, month)?;
        out.push(PaymentCloseRow {
            id: p.id.clone(),
            name: p.name,
            category_name: if p.category_names.is_empty() { p.category_name } else { Some(p.category_names.join(", ")) },
            planned: p.planned_amount,
            actual,
            due_date: p.due_date,
            difference: p.planned_amount - actual,
            status: p.status,
            matched_count,
            found: matched_count > 0,
        });
    }
    Ok(out)
}

fn parse_year_month(month: &str) -> Result<(i32, u32), String> {
    let mut parts = month.split('-');
    let y: i32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    let m: u32 = parts
        .next()
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| "Invalid month (expected YYYY-MM).".to_string())?;
    if !(1..=12).contains(&m) {
        return Err("Invalid month (expected YYYY-MM).".to_string());
    }
    Ok((y, m))
}

// ---------------------------------------------------------------------------
// Dashboard preview
// ---------------------------------------------------------------------------

fn upcoming_summary(conn: &Connection, today: NaiveDate, months_ahead: u32) -> Result<UpcomingSummary, String> {
    let to = add_months(today, months_ahead);
    let next_month_year = if today.month() == 12 { today.year() + 1 } else { today.year() };
    let next_month = if today.month() == 12 { 1 } else { today.month() + 1 };

    let payments = load_all(conn)?;
    let mut items: Vec<UpcomingItem> = Vec::new();
    for p in &payments {
        // Dashboard focuses on irregular payments only: skip monthly, paid,
        // skipped, cancelled, and not-in-planning items.
        if !p.include_in_planning
            || p.status != "planned"
            || p.frequency == "monthly"
        {
            continue;
        }
        let Some(due) = parse_date(&p.due_date) else { continue };
        for occ in dashboard_occurrences(due, &p.frequency, today, to) {
            let days_until = (occ - today).num_days();
            items.push(UpcomingItem {
                id: p.id.clone(),
                name: p.name.clone(),
                planned_amount: p.planned_amount,
                payment_type: p.payment_type.clone(),
                category_name: if p.category_names.is_empty() { p.category_name.clone() } else { Some(p.category_names.join(", ")) },
                occurrence_date: occ.format("%Y-%m-%d").to_string(),
                days_until,
                severity: severity(days_until).to_string(),
                status: p.status.clone(),
            });
        }
    }
    items.sort_by(|a, b| a.occurrence_date.cmp(&b.occurrence_date));

    // Totals (future occurrences only, in range).
    let mut next_month_total = 0.0;
    let mut next_month_count = 0i64;
    let mut next3_months_total = 0.0;
    for it in &items {
        let occ = parse_date(&it.occurrence_date).unwrap_or(today);
        if occ >= today {
            next3_months_total += it.planned_amount;
        }
        if occ.year() == next_month_year && occ.month() == next_month {
            next_month_total += it.planned_amount;
            next_month_count += 1;
        }
    }

    // Group by occurrence month.
    let mut by_month: Vec<UpcomingMonthGroup> = Vec::new();
    for it in &items {
        let occ = parse_date(&it.occurrence_date).unwrap_or(today);
        let key = format!("{:04}-{:02}", occ.year(), occ.month());
        match by_month.iter_mut().find(|g| g.month == key) {
            Some(g) => {
                g.total += it.planned_amount;
                g.items.push(clone_item(it));
            }
            None => by_month.push(UpcomingMonthGroup {
                month: key,
                label: month_label(occ.year(), occ.month()),
                total: it.planned_amount,
                items: vec![clone_item(it)],
            }),
        }
    }

    Ok(UpcomingSummary {
        next_month_total,
        next_month_count,
        next3_months_total,
        items,
        by_month,
    })
}

fn clone_item(it: &UpcomingItem) -> UpcomingItem {
    UpcomingItem {
        id: it.id.clone(),
        name: it.name.clone(),
        planned_amount: it.planned_amount,
        payment_type: it.payment_type.clone(),
        category_name: it.category_name.clone(),
        occurrence_date: it.occurrence_date.clone(),
        days_until: it.days_until,
        severity: it.severity.clone(),
        status: it.status.clone(),
    }
}

// ---------------------------------------------------------------------------
// Commands: CRUD
// ---------------------------------------------------------------------------

fn validate(name: &str, amount: f64, due_date: &str, frequency: &str, payment_type: &str, status: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    if amount < 0.0 {
        return Err("Amount must not be negative.".to_string());
    }
    if parse_date(due_date).is_none() {
        return Err("Due date must be a valid date (YYYY-MM-DD).".to_string());
    }
    if !VALID_FREQUENCIES.contains(&frequency) {
        return Err("Invalid frequency.".to_string());
    }
    if !VALID_PAYMENT_TYPES.contains(&payment_type) {
        return Err("Invalid payment type.".to_string());
    }
    if !VALID_STATUSES.contains(&status) {
        return Err("Invalid status.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn list_planned_payments(state: State<AppState>) -> Result<Vec<PlannedPayment>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    load_all(&conn)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn create_planned_payment(
    state: State<AppState>,
    name: String,
    category_id: Option<String>,
    planned_amount: f64,
    due_date: String,
    frequency: String,
    payment_type: String,
    include_in_planning: bool,
    notes: Option<String>,
) -> Result<String, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_planned_payment_core(
        &conn, &name, category_id, planned_amount, &due_date, &frequency, &payment_type, include_in_planning, notes,
    )
}

#[allow(clippy::too_many_arguments)]
fn create_planned_payment_core(
    conn: &Connection,
    name: &str,
    category_id: Option<String>,
    planned_amount: f64,
    due_date: &str,
    frequency: &str,
    payment_type: &str,
    include_in_planning: bool,
    notes: Option<String>,
) -> Result<String, String> {
    validate(name, planned_amount, due_date, frequency, payment_type, "planned")?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO planned_payments
            (id, name, category_id, planned_amount, due_date, frequency, payment_type, include_in_planning, status, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'planned', ?9, ?10, ?10)",
        rusqlite::params![id, name.trim(), category_id, planned_amount, due_date, frequency, payment_type, include_in_planning as i64, notes, now],
    )
    .map_err(db_err)?;
    Ok(id)
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub fn update_planned_payment(
    state: State<AppState>,
    id: String,
    name: String,
    category_id: Option<String>,
    planned_amount: f64,
    due_date: String,
    frequency: String,
    payment_type: String,
    include_in_planning: bool,
    status: String,
    notes: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_planned_payment_core(
        &conn, &id, &name, category_id, planned_amount, &due_date, &frequency, &payment_type, include_in_planning, &status, notes,
    )
}

#[allow(clippy::too_many_arguments)]
fn update_planned_payment_core(
    conn: &Connection,
    id: &str,
    name: &str,
    category_id: Option<String>,
    planned_amount: f64,
    due_date: &str,
    frequency: &str,
    payment_type: &str,
    include_in_planning: bool,
    status: &str,
    notes: Option<String>,
) -> Result<(), String> {
    validate(name, planned_amount, due_date, frequency, payment_type, status)?;
    let changed = conn
        .execute(
            "UPDATE planned_payments SET name = ?2, category_id = ?3, planned_amount = ?4,
                due_date = ?5, frequency = ?6, payment_type = ?7, include_in_planning = ?8,
                status = ?9, notes = ?10, updated_at = ?11
             WHERE id = ?1",
            rusqlite::params![id, name.trim(), category_id, planned_amount, due_date, frequency, payment_type, include_in_planning as i64, status, notes, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Planned payment not found.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn delete_planned_payment(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_planned_payment_core(&conn, &id)
}

fn delete_planned_payment_core(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute("DELETE FROM item_categories WHERE kind = 'payment' AND item_id = ?1", [id])
        .map_err(db_err)?;
    conn.execute("DELETE FROM planned_payments WHERE id = ?1", [id])
        .map_err(db_err)?;
    Ok(())
}

#[tauri::command]
pub fn set_planned_payment_status(state: State<AppState>, id: String, status: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_planned_payment_status_core(&conn, &id, &status)
}

fn set_planned_payment_status_core(conn: &Connection, id: &str, status: &str) -> Result<(), String> {
    if !VALID_STATUSES.contains(&status) {
        return Err("Invalid status.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE planned_payments SET status = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, status, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Planned payment not found.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn get_upcoming_irregular_payments(state: State<AppState>, months_ahead: Option<u32>) -> Result<UpcomingSummary, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    upcoming_summary(&conn, Local::now().date_naive(), months_ahead.unwrap_or(3))
}

// ---------------------------------------------------------------------------
// Commands: matching
// ---------------------------------------------------------------------------

/// Candidate transactions for a planned payment: amount within tolerance, date
/// within the due-date window, and (if the payment has a category) same
/// category. Confirmed-or-not is fine; ignored transactions are excluded.
#[tauri::command]
pub fn list_payment_match_candidates(state: State<AppState>, planned_payment_id: String) -> Result<Vec<MatchCandidate>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_payment_match_candidates_core(&conn, &planned_payment_id)
}

fn list_payment_match_candidates_core(conn: &Connection, planned_payment_id: &str) -> Result<Vec<MatchCandidate>, String> {
    let payment = conn
        .query_row(&format!("{} WHERE p.id = ?1", select_sql()), [&planned_payment_id], row_to_payment)
        .optional()
        .map_err(db_err)?
        .ok_or_else(|| "Planned payment not found.".to_string())?;
    let Some(due) = parse_date(&payment.due_date) else {
        return Ok(Vec::new());
    };
    let from = (due - chrono::Duration::days(DATE_WINDOW_DAYS)).format("%Y-%m-%d").to_string();
    let to = (due + chrono::Duration::days(DATE_WINDOW_DAYS)).format("%Y-%m-%d").to_string();
    let lo = payment.planned_amount - AMOUNT_TOLERANCE;
    let hi = payment.planned_amount + AMOUNT_TOLERANCE;

    let mut sql = String::from(
        "SELECT t.id, t.date, t.description, t.amount, c.name,
                EXISTS(SELECT 1 FROM planned_payment_matches m WHERE m.transaction_id = t.id AND m.planned_payment_id = ?4)
         FROM transactions t LEFT JOIN categories c ON c.id = t.category_id
         WHERE t.ignored = 0 AND t.amount < 0
           AND t.id NOT IN (SELECT transaction_id FROM transfer_members)
           AND ABS(t.amount) BETWEEN ?1 AND ?2
           AND t.date BETWEEN ?3 AND ?5",
    );
    // Category filter over every linked category (a category or its parent).
    let cat_ids = &payment.category_ids;
    if !cat_ids.is_empty() {
        let list = (0..cat_ids.len()).map(|i| format!("?{}", 6 + i)).collect::<Vec<_>>().join(",");
        sql.push_str(&format!(
            " AND (t.category_id IN ({list}) OR c.parent_id IN ({list}))"
        ));
    }
    sql.push_str(" ORDER BY t.date");

    let mut stmt = conn.prepare(&sql).map_err(db_err)?;
    let map = |r: &rusqlite::Row| {
        Ok(MatchCandidate {
            transaction_id: r.get(0)?,
            date: r.get(1)?,
            description: r.get(2)?,
            amount: r.get(3)?,
            category_name: r.get(4)?,
            already_matched: r.get::<_, i64>(5)? != 0,
        })
    };
    let mut params: Vec<&dyn rusqlite::ToSql> = vec![&lo, &hi, &from, &planned_payment_id, &to];
    for id in cat_ids {
        params.push(id);
    }
    let rows = stmt
        .query_map(params.as_slice(), map)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
    .map_err(db_err)?;
    Ok(rows)
}

/// Link a transaction to a planned payment and mark it paid.
#[tauri::command]
pub fn confirm_payment_match(
    state: State<AppState>,
    planned_payment_id: String,
    transaction_id: String,
    match_source: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    confirm_payment_match_core(&conn, &planned_payment_id, &transaction_id, match_source)
}

fn confirm_payment_match_core(
    conn: &Connection,
    planned_payment_id: &str,
    transaction_id: &str,
    match_source: Option<String>,
) -> Result<(), String> {
    let source = match_source.unwrap_or_else(|| "manual".to_string());
    if !VALID_MATCH_SOURCES.contains(&source.as_str()) {
        return Err("Invalid match source.".to_string());
    }
    let now = now_iso();
    conn.execute(
        "INSERT OR IGNORE INTO planned_payment_matches
            (id, planned_payment_id, transaction_id, match_confidence, match_source, created_at)
         VALUES (?1, ?2, ?3, 1.0, ?4, ?5)",
        rusqlite::params![new_id(), planned_payment_id, transaction_id, source, now],
    )
    .map_err(db_err)?;
    conn.execute(
        "UPDATE planned_payments SET status = 'paid', updated_at = ?2 WHERE id = ?1",
        rusqlite::params![planned_payment_id, now],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Remove a transaction match (does not change payment status).
#[tauri::command]
pub fn unmatch_payment(state: State<AppState>, planned_payment_id: String, transaction_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    unmatch_payment_core(&conn, &planned_payment_id, &transaction_id)
}

fn unmatch_payment_core(conn: &Connection, planned_payment_id: &str, transaction_id: &str) -> Result<(), String> {
    conn.execute(
        "DELETE FROM planned_payment_matches WHERE planned_payment_id = ?1 AND transaction_id = ?2",
        rusqlite::params![planned_payment_id, transaction_id],
    )
    .map_err(db_err)?;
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

    fn add_payment(conn: &Connection, name: &str, cat: Option<&str>, amount: f64, due: &str, freq: &str) -> String {
        let id = new_id();
        let now = now_iso();
        conn.execute(
            "INSERT INTO planned_payments
                (id, name, category_id, planned_amount, due_date, frequency, payment_type, include_in_planning, status, notes, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'irregular', 1, 'planned', NULL, ?7, ?7)",
            rusqlite::params![id, name, cat, amount, due, freq, now],
        )
        .unwrap();
        id
    }

    #[test]
    fn occurs_in_month_handles_frequencies() {
        let due = NaiveDate::from_ymd_opt(2026, 7, 15).unwrap();
        assert!(occurs_in_month(due, "once", 2026, 7));
        assert!(!occurs_in_month(due, "once", 2026, 8));
        // yearly recurs every July from 2026 on.
        assert!(occurs_in_month(due, "yearly", 2027, 7));
        assert!(!occurs_in_month(due, "yearly", 2027, 8));
        assert!(!occurs_in_month(due, "yearly", 2025, 7)); // before start
        // quarterly: Jul, Oct, Jan, Apr...
        assert!(occurs_in_month(due, "quarterly", 2026, 10));
        assert!(occurs_in_month(due, "quarterly", 2027, 1));
        assert!(!occurs_in_month(due, "quarterly", 2026, 9));
    }

    #[test]
    fn due_in_month_sums_month_occurrences() {
        let conn = fresh_db();
        add_payment(&conn, "Car Insurance", Some("insurance"), 420.0, "2026-07-15", "yearly");
        add_payment(&conn, "Domain", None, 18.0, "2026-07-02", "yearly");
        add_payment(&conn, "Other month", None, 99.0, "2026-08-05", "once");

        let total = |y, m| {
            due_in_month(&conn, y, m, true)
                .unwrap()
                .iter()
                .filter(|p| p.include_in_planning)
                .map(|p| p.planned_amount)
                .sum::<f64>()
        };
        assert_eq!(total(2026, 7), 438.0);
        assert_eq!(total(2026, 8), 99.0);
        // Yearly recurs next July.
        assert_eq!(total(2027, 7), 438.0);
    }

    #[test]
    fn dashboard_preview_totals_and_severity() {
        let conn = fresh_db();
        let today = NaiveDate::from_ymd_opt(2026, 6, 19).unwrap();
        add_payment(&conn, "Car Insurance", None, 420.0, "2026-07-15", "yearly"); // 26 days
        add_payment(&conn, "Membership", None, 60.0, "2026-08-30", "once"); // ~72 days
        add_payment(&conn, "Monthly thing", None, 30.0, "2026-07-01", "monthly"); // excluded

        let s = upcoming_summary(&conn, today, 3).unwrap();
        // next month (July): only car insurance.
        assert_eq!(s.next_month_total, 420.0);
        assert_eq!(s.next_month_count, 1);
        // next 3 months: car insurance + membership (monthly excluded).
        assert_eq!(s.next3_months_total, 480.0);
        let car = s.items.iter().find(|i| i.name == "Car Insurance").unwrap();
        assert_eq!(car.days_until, 26);
        assert_eq!(car.severity, "soon");
        assert!(s.items.iter().all(|i| i.name != "Monthly thing"));
        // grouped by month.
        assert!(s.by_month.iter().any(|g| g.month == "2026-07" && (g.total - 420.0).abs() < 1e-9));
    }

    #[test]
    fn close_rows_match_actual_from_transactions() {
        let conn = fresh_db();
        let pid = add_payment(&conn, "Car Insurance", Some("insurance"), 420.0, "2026-07-15", "yearly");
        // A matching transaction in July.
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES ('tx1', '2026-07-16', 'HUK', -421.30, 'expense', 'insurance', 'h1', 0, 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO planned_payment_matches (id, planned_payment_id, transaction_id, match_confidence, match_source, created_at)
             VALUES (?1, ?2, 'tx1', 1.0, 'manual', ?3)",
            rusqlite::params![new_id(), pid, now],
        )
        .unwrap();

        let rows = close_rows(&conn, "2026-07").unwrap();
        let car = rows.iter().find(|r| r.name == "Car Insurance").unwrap();
        assert!((car.actual - 421.30).abs() < 1e-9);
        assert!(car.found);
        assert!((car.difference - (420.0 - 421.30)).abs() < 1e-9);

        // No match in a month with no transaction → not found, actual 0.
        let rows_aug = close_rows(&conn, "2027-07").unwrap();
        let car2 = rows_aug.iter().find(|r| r.name == "Car Insurance").unwrap();
        assert_eq!(car2.actual, 0.0);
        assert!(!car2.found);
    }

    #[test]
    fn match_candidates_respect_tolerance_and_window() {
        let conn = fresh_db();
        let pid = add_payment(&conn, "Car Insurance", Some("insurance"), 420.0, "2026-07-15", "yearly");
        let now = now_iso();
        // In window + tolerance + category → candidate.
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES ('ok', '2026-07-16', 'HUK', -421.30, 'expense', 'insurance', 'h1', 0, 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        // Out of date window.
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES ('faraway', '2026-09-01', 'HUK', -420.00, 'expense', 'insurance', 'h2', 0, 0, ?1, ?1)",
            [&now],
        )
        .unwrap();
        // Amount too far off.
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES ('toobig', '2026-07-15', 'HUK', -900.00, 'expense', 'insurance', 'h3', 0, 0, ?1, ?1)",
            [&now],
        )
        .unwrap();

        let cands = list_payment_match_candidates_core(&conn, &pid).unwrap();
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].transaction_id, "ok");
    }

    #[test]
    fn crud_validation_and_status() {
        let conn = fresh_db();
        // Validation failures.
        assert!(create_planned_payment_core(&conn, " ", None, 10.0, "2026-07-01", "yearly", "insurance", true, None).is_err());
        assert!(create_planned_payment_core(&conn, "X", None, -1.0, "2026-07-01", "yearly", "insurance", true, None).is_err());
        assert!(create_planned_payment_core(&conn, "X", None, 10.0, "nope", "yearly", "insurance", true, None).is_err());
        assert!(create_planned_payment_core(&conn, "X", None, 10.0, "2026-07-01", "weekly", "insurance", true, None).is_err());
        assert!(create_planned_payment_core(&conn, "X", None, 10.0, "2026-07-01", "yearly", "bogus", true, None).is_err());

        let id = create_planned_payment_core(
            &conn, "Insurance", Some("insurance".into()), 420.0, "2026-07-15", "yearly", "insurance", true, Some("car".into()),
        )
        .unwrap();
        let all = load_all(&conn).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].name, "Insurance");

        update_planned_payment_core(
            &conn, &id, "Insurance+", Some("insurance".into()), 450.0, "2026-07-20", "yearly", "insurance", true, "planned", None,
        )
        .unwrap();
        let updated = load_all(&conn).unwrap();
        assert_eq!(updated[0].name, "Insurance+");
        assert_eq!(updated[0].planned_amount, 450.0);

        // Bad status on update + status setter.
        assert!(update_planned_payment_core(&conn, &id, "X", None, 1.0, "2026-07-20", "yearly", "insurance", true, "weird", None).is_err());
        assert!(update_planned_payment_core(&conn, "ghost", "X", None, 1.0, "2026-07-20", "yearly", "insurance", true, "planned", None).is_err());

        set_planned_payment_status_core(&conn, &id, "paid").unwrap();
        assert_eq!(load_all(&conn).unwrap()[0].status, "paid");
        assert!(set_planned_payment_status_core(&conn, &id, "bogus").is_err());
        assert!(set_planned_payment_status_core(&conn, "ghost", "paid").is_err());

        delete_planned_payment_core(&conn, &id).unwrap();
        assert!(load_all(&conn).unwrap().is_empty());
    }

    #[test]
    fn confirm_and_unmatch_payment() {
        let conn = fresh_db();
        let pid = add_payment(&conn, "Insurance", Some("insurance"), 420.0, "2026-07-15", "yearly");
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES ('tx1', '2026-07-16', 'HUK', -421.30, 'expense', 'insurance', 'h1', 0, 0, ?1, ?1)",
            [&now],
        )
        .unwrap();

        assert!(confirm_payment_match_core(&conn, &pid, "tx1", Some("bogus".into())).is_err());
        confirm_payment_match_core(&conn, &pid, "tx1", None).unwrap();
        // Payment marked paid + match recorded.
        let (actual, count) = matched_actual(&conn, &pid, "2026-07").unwrap();
        assert!((actual - 421.30).abs() < 1e-9);
        assert_eq!(count, 1);
        assert_eq!(load_all(&conn).unwrap()[0].status, "paid");

        unmatch_payment_core(&conn, &pid, "tx1").unwrap();
        let (_, count2) = matched_actual(&conn, &pid, "2026-07").unwrap();
        assert_eq!(count2, 0);
    }
}
