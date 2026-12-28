//! Recurring payments & upcoming obligations — Planning upgrade Phase 5.
//!
//! Detection scans expense transactions for repeated, similarly-sized charges
//! at the same merchant and stores them as `recurring_payments` candidates the
//! user can confirm / ignore / mark ended. Confirmed payments generate
//! `upcoming_payments` (next due dates) used by planning views and, later,
//! safe-to-spend. Yearly/monthly cost is derived from the frequency multiplier.

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::{Datelike, Duration, Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use tauri::State;

use crate::db::db_err;

const VALID_RECURRING_STATUS: &[&str] = &["candidate", "confirmed", "ignored", "ended"];
const VALID_UPCOMING_STATUS: &[&str] = &["planned", "paid", "skipped", "ignored"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecurringPayment {
    pub id: String,
    pub merchant_name: String,
    pub normalized_description: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub average_amount: f64,
    pub frequency: String,
    pub next_expected_date: Option<String>,
    pub status: String,
    pub include_in_planning: bool,
    pub first_seen_date: Option<String>,
    pub last_seen_date: Option<String>,
    /// Derived monthly and yearly cost from the average amount + frequency.
    pub monthly_cost: f64,
    pub yearly_cost: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingPayment {
    pub id: String,
    pub recurring_payment_id: Option<String>,
    pub name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub expected_amount: f64,
    pub expected_date: String,
    pub status: String,
    pub account_id: Option<String>,
}

/// Times per year for a frequency (spec §17). `irregular` has no clean cadence.
fn yearly_multiplier(frequency: &str) -> f64 {
    match frequency {
        "weekly" => 52.0,
        "monthly" => 12.0,
        "quarterly" => 4.0,
        "yearly" => 1.0,
        _ => 0.0,
    }
}

/// Classify an average gap (in days) between occurrences into a frequency.
fn classify_frequency(avg_gap_days: f64) -> &'static str {
    if avg_gap_days <= 0.0 {
        "irregular"
    } else if avg_gap_days <= 10.0 {
        "weekly"
    } else if avg_gap_days <= 45.0 {
        "monthly"
    } else if avg_gap_days <= 135.0 {
        "quarterly"
    } else if avg_gap_days <= 400.0 {
        "yearly"
    } else {
        "irregular"
    }
}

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

/// Add `n` calendar months to a date, clamping the day to the month's length.
fn add_months(d: NaiveDate, n: u32) -> NaiveDate {
    let m0 = d.month0() + n;
    let year = d.year() + (m0 / 12) as i32;
    let month = m0 % 12 + 1;
    let day = (d.day() as i64).min(days_in_month(year, month)) as u32;
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or(d)
}

/// Next expected date after `last`, given a frequency and (for irregular) the
/// observed average gap.
fn next_date(last: NaiveDate, frequency: &str, avg_gap_days: f64) -> NaiveDate {
    match frequency {
        "weekly" => last + Duration::days(7),
        "monthly" => add_months(last, 1),
        "quarterly" => add_months(last, 3),
        "yearly" => add_months(last, 12),
        _ => last + Duration::days(avg_gap_days.max(1.0).round() as i64),
    }
}

fn parse_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s, "%Y-%m-%d").ok()
}

/// Normalize a merchant / description fragment into a stable grouping key:
/// letters only, lower-cased, single-spaced. Dropping digits and punctuation is
/// what lets bank lines that each carry a *unique* transaction code (PayPal:
/// `1051230456380/PP.3573.PP/. …`) or order id (Amazon) collapse onto a single
/// merchant instead of every row being its own group.
pub(crate) fn norm_merchant(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_space = true; // start "in space" so there is no leading space
    for ch in s.chars() {
        if ch.is_alphabetic() {
            out.extend(ch.to_lowercase());
            prev_space = false;
        } else if !prev_space {
            out.push(' ');
            prev_space = true;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

/// Volatile-noise-free identity for a transaction, used to group repeated charges
/// from the same payee. Prefers the merchant extracted at import (PayPal/Amazon),
/// then the Sparkasse PayPal Verwendungszweck merchant, and finally the raw bank
/// text for plain direct-debits (insurance, gym, utility Daueraufträge) that have
/// no enrichment. Returns None when there is too little signal to key on.
///
/// Note: `paypal_article_name` is deliberately *not* used — it is per-purchase
/// (often contains its own transaction id) and would fragment a merchant back
/// into one group per charge.
pub(crate) fn merchant_key(
    merchant_name: Option<&str>,
    extracted_bank_merchant: Option<&str>,
    description: &str,
) -> Option<String> {
    let source = merchant_name
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| extracted_bank_merchant.map(str::trim).filter(|s| !s.is_empty()))
        .map(str::to_string)
        .or_else(|| crate::paypal::extract_bank_merchant(description))
        .unwrap_or_else(|| description.to_string());
    let key = norm_merchant(&source);
    (key.len() >= 3).then_some(key)
}

/// A human-readable fallback name for a payee that carried no enriched merchant
/// (plain direct-debits: insurance, gym, utilities). Derived from the cleaned
/// merchant key — so it matches the grouping and drops the reference numbers,
/// dates and amounts that clutter the raw bank text — then Title-Cased. Falls
/// back to the trimmed raw text if nothing meaningful survives.
pub(crate) fn pretty_fallback_name(description: &str) -> String {
    const NOISE: &[&str] = &["eur", "usd", "gbp", "chf"];
    let mut words: Vec<String> = Vec::new();
    for w in norm_merchant(description).split_whitespace() {
        if NOISE.contains(&w) {
            continue;
        }
        let mut chars = w.chars();
        // norm_merchant yields non-empty, lowercase, letters-only tokens.
        let first = chars.next().unwrap();
        words.push(first.to_uppercase().chain(chars).collect::<String>());
    }
    let name = words.join(" ");
    if name.len() < 2 {
        description.trim().chars().take(60).collect()
    } else {
        name
    }
}

fn median_sorted(sorted: &[f64]) -> f64 {
    let n = sorted.len();
    if n == 0 {
        0.0
    } else if n % 2 == 1 {
        sorted[n / 2]
    } else {
        (sorted[n / 2 - 1] + sorted[n / 2]) / 2.0
    }
}

/// One transaction loaded for recurring detection.
struct DetectTx {
    date: String,
    amount: f64,
    description: String,
    merchant_name: Option<String>,
    extracted: Option<String>,
    category_id: Option<String>,
    account_id: Option<String>,
}

/// Detect recurring expense candidates and upsert them. Existing rows keep their
/// user-set `status` / `include_in_planning`; only the observed stats refresh.
/// Returns the number of candidate groups detected.
///
/// Charges are grouped by **merchant identity** (see [`merchant_key`]) rather
/// than the raw description — bank exports embed a unique per-transaction code in
/// every PayPal/Amazon line, so description grouping detected almost nothing.
fn detect(conn: &Connection, today: NaiveDate) -> Result<usize, String> {
    // Clear prior *candidate* rows so stale groups (e.g. a merchant whose key
    // changed) don't accumulate across re-runs. User decisions — confirmed /
    // ignored / ended — are preserved, as are candidates the user has renamed
    // (name_customized = 1); both are merely refreshed via the upsert below.
    conn.execute(
        "DELETE FROM recurring_payments WHERE status = 'candidate' AND name_customized = 0",
        [],
    )
    .map_err(db_err)?;

    let mut stmt = conn
        .prepare(
            "SELECT date, amount, description, merchant_name, extracted_bank_merchant, category_id, account_id
             FROM transactions
             WHERE ignored = 0 AND amount < 0
             ORDER BY date",
        )
        .map_err(db_err)?;
    let txns: Vec<DetectTx> = stmt
        .query_map([], |r| {
            Ok(DetectTx {
                date: r.get(0)?,
                amount: r.get(1)?,
                description: r.get(2)?,
                merchant_name: r.get(3)?,
                extracted: r.get(4)?,
                category_id: r.get(5)?,
                account_id: r.get(6)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let mut groups: HashMap<String, Vec<DetectTx>> = HashMap::new();
    for tx in txns {
        if let Some(key) =
            merchant_key(tx.merchant_name.as_deref(), tx.extracted.as_deref(), &tx.description)
        {
            groups.entry(key).or_default().push(tx);
        }
    }

    let now = now_iso();
    let mut detected = 0usize;
    for (key, mut group) in groups {
        // Must recur across at least two distinct calendar months (a repeating
        // charge, not a same-month burst of purchases at one shop).
        let months: HashSet<&str> = group.iter().map(|t| &t.date[..7]).collect();
        if months.len() < 2 {
            continue;
        }
        group.sort_by(|a, b| a.date.cmp(&b.date));

        // Amount-stability via the median charge: a genuine recurring payment has
        // most of its occurrences clustered near a typical amount. Using the
        // median (not min/max range) tolerates the odd off-amount month while
        // still rejecting merchants with wildly varying spend.
        let amounts_abs: Vec<f64> = group.iter().map(|t| t.amount.abs()).collect();
        let mut sorted = amounts_abs.clone();
        sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
        let med = median_sorted(&sorted);
        let tol = (0.15 * med).max(2.0);
        let near: Vec<f64> = amounts_abs
            .iter()
            .copied()
            .filter(|a| (a - med).abs() <= tol)
            .collect();
        let need = (((group.len() as f64) * 0.6).ceil() as usize).max(2);
        if near.len() < need {
            continue;
        }
        let avg = near.iter().sum::<f64>() / near.len() as f64;

        let first_date = group.first().unwrap().date.clone();
        let last_date = group.last().unwrap().date.clone();
        let (Some(first), Some(last)) = (parse_date(&first_date), parse_date(&last_date)) else {
            continue;
        };
        let span = (last - first).num_days();
        let avg_gap = if group.len() > 1 {
            span as f64 / (group.len() - 1) as f64
        } else {
            0.0
        };
        let frequency = classify_frequency(avg_gap);
        let next = next_date(last, frequency, avg_gap);

        // Human-readable name + category from the most recent occurrence.
        let latest = group.last().unwrap();
        let merchant = latest
            .merchant_name
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| latest.extracted.as_deref().map(str::trim).filter(|s| !s.is_empty()))
            .map(str::to_string)
            .unwrap_or_else(|| pretty_fallback_name(&latest.description));
        let category_id = group.iter().rev().find_map(|t| t.category_id.clone());
        let account_id = latest.account_id.clone();
        let _ = today; // (reserved for future "ended" auto-detection)

        conn.execute(
            "INSERT INTO recurring_payments
                (id, merchant_name, normalized_description, category_id, average_amount,
                 frequency, next_expected_date, status, include_in_planning,
                 first_seen_date, last_seen_date, created_at, updated_at, account_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'candidate', 1, ?8, ?9, ?10, ?10, ?11)
             ON CONFLICT(normalized_description) DO UPDATE SET
                merchant_name = CASE WHEN name_customized = 1
                                     THEN merchant_name ELSE excluded.merchant_name END,
                category_id = excluded.category_id,
                average_amount = excluded.average_amount,
                frequency = excluded.frequency,
                next_expected_date = excluded.next_expected_date,
                first_seen_date = excluded.first_seen_date,
                last_seen_date = excluded.last_seen_date,
                account_id = excluded.account_id,
                updated_at = excluded.updated_at",
            rusqlite::params![
                new_id(),
                merchant,
                key,
                category_id,
                -avg,
                frequency,
                next.format("%Y-%m-%d").to_string(),
                first_date,
                last_date,
                now,
                account_id,
            ],
        )
        .map_err(db_err)?;
        detected += 1;
    }
    Ok(detected)
}

/// Detect/refresh recurring-payment candidates from the transaction history.
#[tauri::command]
pub fn detect_recurring_payments(state: State<AppState>) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    detect(&conn, Local::now().date_naive())
}

const RECURRING_SELECT: &str = "SELECT r.id, r.merchant_name, r.normalized_description, r.category_id,
        c.name AS category_name, r.average_amount, r.frequency, r.next_expected_date, r.status,
        r.include_in_planning, r.first_seen_date, r.last_seen_date
     FROM recurring_payments r
     LEFT JOIN categories c ON c.id = r.category_id";

fn row_to_recurring(row: &rusqlite::Row) -> rusqlite::Result<RecurringPayment> {
    let average_amount: f64 = row.get("average_amount")?;
    let frequency: String = row.get("frequency")?;
    let yearly_cost = average_amount.abs() * yearly_multiplier(&frequency);
    Ok(RecurringPayment {
        id: row.get("id")?,
        merchant_name: row.get("merchant_name")?,
        normalized_description: row.get("normalized_description")?,
        category_id: row.get("category_id")?,
        category_name: row.get("category_name")?,
        average_amount,
        frequency,
        next_expected_date: row.get("next_expected_date")?,
        status: row.get("status")?,
        include_in_planning: row.get::<_, i64>("include_in_planning")? != 0,
        first_seen_date: row.get("first_seen_date")?,
        last_seen_date: row.get("last_seen_date")?,
        monthly_cost: yearly_cost / 12.0,
        yearly_cost,
    })
}

/// List recurring payments, candidates last, then by yearly cost.
#[tauri::command]
pub fn list_recurring_payments(
    state: State<AppState>,
    account_id: Option<String>,
) -> Result<Vec<RecurringPayment>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    list_recurring_payments_core(&conn)
}

fn list_recurring_payments_core(conn: &Connection) -> Result<Vec<RecurringPayment>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{RECURRING_SELECT}
             WHERE acct_ok_u(r.account_id)
             ORDER BY CASE r.status WHEN 'confirmed' THEN 0 WHEN 'candidate' THEN 1 ELSE 2 END,
                      ABS(r.average_amount) DESC"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_recurring)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Confirm / ignore / end / re-candidate a recurring payment.
#[tauri::command]
pub fn set_recurring_status(
    state: State<AppState>,
    id: String,
    status: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_recurring_status_core(&conn, &id, &status)
}

fn set_recurring_status_core(conn: &Connection, id: &str, status: &str) -> Result<(), String> {
    if !VALID_RECURRING_STATUS.contains(&status) {
        return Err("Invalid recurring-payment status.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE recurring_payments SET status = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, status, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Recurring payment not found.".to_string());
    }
    Ok(())
}

/// Rename a recurring payment's display name. Marks it `name_customized` so a
/// later re-detection keeps the user's name instead of the auto-derived merchant.
#[tauri::command]
pub fn rename_recurring_payment(state: State<AppState>, id: String, name: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    rename_recurring_payment_core(&conn, &id, &name)
}

fn rename_recurring_payment_core(conn: &Connection, id: &str, name: &str) -> Result<(), String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Name cannot be empty.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE recurring_payments SET merchant_name = ?2, name_customized = 1, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, trimmed, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Recurring payment not found.".to_string());
    }
    Ok(())
}

#[tauri::command]
pub fn set_recurring_include_in_planning(
    state: State<AppState>,
    id: String,
    include: bool,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_recurring_include_in_planning_core(&conn, &id, include)
}

fn set_recurring_include_in_planning_core(conn: &Connection, id: &str, include: bool) -> Result<(), String> {
    let changed = conn
        .execute(
            "UPDATE recurring_payments SET include_in_planning = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, include as i64, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Recurring payment not found.".to_string());
    }
    Ok(())
}

/// Generate `planned` upcoming payments for confirmed, planning-included
/// recurring payments that have a next expected date, skipping any that already
/// exist for that (recurring payment, date). Returns the number created.
fn generate_upcoming(conn: &Connection) -> Result<usize, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, merchant_name, category_id, average_amount, next_expected_date
             FROM recurring_payments
             WHERE status = 'confirmed' AND include_in_planning = 1
               AND next_expected_date IS NOT NULL",
        )
        .map_err(db_err)?;
    let rows: Vec<(String, String, Option<String>, f64, String)> = stmt
        .query_map([], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let now = now_iso();
    let mut created = 0usize;
    for (rid, name, category_id, amount, date) in rows {
        let exists: bool = conn
            .query_row(
                "SELECT 1 FROM upcoming_payments
                 WHERE recurring_payment_id = ?1 AND expected_date = ?2
                   AND status IN ('planned', 'paid')",
                rusqlite::params![rid, date],
                |_| Ok(true),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or(false);
        if exists {
            continue;
        }
        conn.execute(
            "INSERT INTO upcoming_payments
                (id, recurring_payment_id, name, category_id, expected_amount, expected_date,
                 status, account_id, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 'planned', NULL, ?7, ?7)",
            rusqlite::params![new_id(), rid, name, category_id, amount.abs(), date, now],
        )
        .map_err(db_err)?;
        created += 1;
    }
    Ok(created)
}

#[tauri::command]
pub fn generate_upcoming_payments(state: State<AppState>) -> Result<usize, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    generate_upcoming(&conn)
}

/// List planned upcoming payments, optionally only those due on/before `until`
/// ("YYYY-MM-DD"). Soonest first.
#[tauri::command]
pub fn list_upcoming_payments(
    state: State<AppState>,
    until: Option<String>,
    account_id: Option<String>,
) -> Result<Vec<UpcomingPayment>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    list_upcoming_payments_core(&conn, until)
}

fn list_upcoming_payments_core(conn: &Connection, until: Option<String>) -> Result<Vec<UpcomingPayment>, String> {
    let sql = "SELECT u.id, u.recurring_payment_id, u.name, u.category_id, c.name AS category_name,
                      u.expected_amount, u.expected_date, u.status, u.account_id
               FROM upcoming_payments u
               LEFT JOIN categories c ON c.id = u.category_id
               WHERE u.status = 'planned' AND (?1 IS NULL OR u.expected_date <= ?1)
                 AND acct_ok_u(u.account_id)
                 AND (u.recurring_payment_id IS NULL OR EXISTS (
                       SELECT 1 FROM recurring_payments rp
                       WHERE rp.id = u.recurring_payment_id AND acct_ok_u(rp.account_id)))
               ORDER BY u.expected_date";
    let mut stmt = conn.prepare(sql).map_err(db_err)?;
    let rows = stmt
        .query_map([until], |r| {
            Ok(UpcomingPayment {
                id: r.get(0)?,
                recurring_payment_id: r.get(1)?,
                name: r.get(2)?,
                category_id: r.get(3)?,
                category_name: r.get(4)?,
                expected_amount: r.get(5)?,
                expected_date: r.get(6)?,
                status: r.get(7)?,
                account_id: r.get(8)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

#[tauri::command]
pub fn set_upcoming_status(
    state: State<AppState>,
    id: String,
    status: String,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_upcoming_status_core(&conn, &id, &status)
}

fn set_upcoming_status_core(conn: &Connection, id: &str, status: &str) -> Result<(), String> {
    if !VALID_UPCOMING_STATUS.contains(&status) {
        return Err("Invalid upcoming-payment status.".to_string());
    }
    let changed = conn
        .execute(
            "UPDATE upcoming_payments SET status = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, status, now_iso()],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Upcoming payment not found.".to_string());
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
        conn
    }

    fn add_tx(conn: &Connection, date: &str, amount: f64, desc: &str, category: &str) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'expense', ?5, ?6, 0, 0, ?7, ?7)",
            rusqlite::params![new_id(), date, desc, amount, category, new_id(), now],
        )
        .unwrap();
    }

    /// Insert an expense carrying an enriched merchant (as PayPal import does).
    fn add_tx_merchant(conn: &Connection, date: &str, amount: f64, desc: &str, merchant: &str, category: &str) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, merchant_name, extracted_bank_merchant, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 'expense', ?5, ?6, ?6, ?7, 0, 0, ?8, ?8)",
            rusqlite::params![new_id(), date, desc, amount, category, merchant, new_id(), now],
        )
        .unwrap();
    }

    fn get(conn: &Connection, key: &str) -> RecurringPayment {
        let mut stmt = conn
            .prepare(&format!("{RECURRING_SELECT} WHERE r.normalized_description = ?1"))
            .unwrap();
        stmt.query_row([key], row_to_recurring).unwrap()
    }

    #[test]
    fn classify_frequency_buckets() {
        assert_eq!(classify_frequency(7.0), "weekly");
        assert_eq!(classify_frequency(30.0), "monthly");
        assert_eq!(classify_frequency(91.0), "quarterly");
        assert_eq!(classify_frequency(365.0), "yearly");
        assert_eq!(classify_frequency(500.0), "irregular");
    }

    #[test]
    fn detects_monthly_subscription_and_computes_cost() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");

        let today = NaiveDate::from_ymd_opt(2026, 6, 20).unwrap();
        let n = detect(&conn, today).unwrap();
        assert_eq!(n, 1);

        let rp = get(&conn, "netflix");
        assert_eq!(rp.frequency, "monthly");
        assert_eq!(rp.status, "candidate");
        assert_eq!(rp.next_expected_date.as_deref(), Some("2026-07-05"));
        assert!((rp.yearly_cost - 12.99 * 12.0).abs() < 1e-6);
        assert!((rp.monthly_cost - 12.99).abs() < 1e-6);
    }

    #[test]
    fn norm_merchant_strips_volatile_noise() {
        // PayPal lines differ only by their leading transaction code + article.
        assert_eq!(
            norm_merchant("1051230456380/PP.3573.PP/. www.steampowered.com"),
            norm_merchant("1050948783227/PP.3573.PP/. www.steampowered.com")
        );
        assert_eq!(norm_merchant("Netflix.com"), "netflix com");
        assert_eq!(norm_merchant("Strom + Gas "), "strom gas");
        // Digits (Amazon order id numerics, dates) fall away.
        assert_eq!(norm_merchant("Picnic 27-05-2026"), "picnic");
    }

    #[test]
    fn merchant_key_prefers_enriched_merchant_then_description() {
        // Enriched merchant wins over the noisy raw description.
        assert_eq!(
            merchant_key(Some("Twitch Interactive Germany GmbH"), None,
                "1050807085302/PP.3573.PP/. Twitch Interactive Germany GmbH, Ihr Einkauf bei …"),
            Some("twitch interactive germany gmbh".to_string())
        );
        // No enrichment → extracted from the Verwendungszweck marker.
        assert_eq!(
            merchant_key(None, None, "1050599033720/PP.3573.PP/. Zalando SE, Ihr Einkauf bei Zalando SE "),
            Some("zalando se".to_string())
        );
        // Plain direct-debit (no PayPal marker) → cleaned description.
        assert_eq!(merchant_key(None, None, "Strom + Gas "), Some("strom gas".to_string()));
    }

    #[test]
    fn pretty_fallback_name_cleans_bank_noise() {
        assert_eq!(pretty_fallback_name("Festnetz Vertragskonto 5628766578 RG 7254127957/18.03.2026"), "Festnetz Vertragskonto Rg");
        assert_eq!(pretty_fallback_name("Picnic 20-03-2026"), "Picnic");
        assert_eq!(pretty_fallback_name("Family 21/03-20/04"), "Family");
        assert_eq!(pretty_fallback_name("Strom + Gas"), "Strom Gas");
        // Currency noise dropped; reference numbers gone.
        assert_eq!(
            pretty_fallback_name("25--0076-0007521 25-2020394 Einzug 24 12/1 Online 24.00 EUR 01.03.26-31.03.26"),
            "Einzug Online"
        );
    }

    #[test]
    fn detect_uses_clean_fallback_name_without_enrichment() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-18", -47.95, "Festnetz Vertragskonto 5628766578 RG 7254127957/18.04.2026", "subscriptions");
        add_tx(&conn, "2026-05-18", -47.95, "Festnetz Vertragskonto 5628766578 RG 7291234567/18.05.2026", "subscriptions");
        add_tx(&conn, "2026-06-18", -47.95, "Festnetz Vertragskonto 5628766578 RG 7302753906/18.06.2026", "subscriptions");
        assert_eq!(detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap(), 1);
        let rp = get(&conn, "festnetz vertragskonto rg");
        assert_eq!(rp.merchant_name, "Festnetz Vertragskonto Rg");
    }

    #[test]
    fn detect_groups_paypal_lines_by_merchant() {
        let conn = fresh_db();
        // Three Spotify PayPal charges — each with a unique transaction code, so
        // the old description-grouping saw three separate rows and detected none.
        add_tx_merchant(&conn, "2026-04-17", -12.99,
            "1049937712059/PP.3573.PP/. Spotify AB, Ihr Einkauf bei Spotify AB ", "Spotify AB", "subscriptions");
        add_tx_merchant(&conn, "2026-05-17", -12.99,
            "1050483221114/PP.3573.PP/. Spotify AB, Ihr Einkauf bei Spotify AB ", "Spotify AB", "subscriptions");
        add_tx_merchant(&conn, "2026-06-17", -12.99,
            "1051029926705/PP.3573.PP/. Spotify AB, Ihr Einkauf bei Spotify AB ", "Spotify AB", "subscriptions");

        let n = detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        assert_eq!(n, 1);
        let rp = get(&conn, "spotify ab");
        assert_eq!(rp.merchant_name, "Spotify AB");
        assert_eq!(rp.frequency, "monthly");
        assert!((rp.average_amount + 12.99).abs() < 1e-6);
        assert_eq!(rp.next_expected_date.as_deref(), Some("2026-07-17"));
    }

    #[test]
    fn detect_tolerates_one_off_amount_via_median() {
        let conn = fresh_db();
        // Utility Dauerauftrag: stable 137.50 with one anomalous month (a 300
        // catch-up charge) → still recurring, and the outlier is excluded.
        add_tx(&conn, "2026-03-09", -137.50, "Strom + Gas", "subscriptions");
        add_tx(&conn, "2026-04-09", -137.50, "Strom + Gas", "subscriptions");
        add_tx(&conn, "2026-05-09", -300.00, "Strom + Gas", "subscriptions");
        add_tx(&conn, "2026-06-09", -137.50, "Strom + Gas", "subscriptions");
        let n = detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        assert_eq!(n, 1);
        let rp = get(&conn, "strom gas");
        assert_eq!(rp.frequency, "monthly");
        // Average taken from the near-median cluster (137.50), not skewed by 300.
        assert!((rp.average_amount + 137.50).abs() < 1e-6);
    }

    #[test]
    fn detect_skips_varying_amounts() {
        let conn = fresh_db();
        // Same merchant, wildly different amounts → not recurring.
        add_tx(&conn, "2026-04-05", -10.0, "AMAZON", "online_shopping");
        add_tx(&conn, "2026-05-05", -90.0, "AMAZON", "online_shopping");
        add_tx(&conn, "2026-06-05", -45.0, "AMAZON", "online_shopping");
        let n = detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn detect_preserves_user_status_on_refresh() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 5, 20).unwrap()).unwrap();
        conn.execute(
            "UPDATE recurring_payments SET status='confirmed', include_in_planning=0 WHERE normalized_description='netflix'",
            [],
        )
        .unwrap();
        // New occurrence → re-detect; user decisions must survive.
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        let rp = get(&conn, "netflix");
        assert_eq!(rp.status, "confirmed");
        assert!(!rp.include_in_planning);
        assert_eq!(rp.last_seen_date.as_deref(), Some("2026-06-05")); // stats refreshed
    }

    #[test]
    fn generate_upcoming_only_for_confirmed_and_dedupes() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();

        // Still a candidate → nothing generated.
        assert_eq!(generate_upcoming(&conn).unwrap(), 0);

        conn.execute(
            "UPDATE recurring_payments SET status='confirmed' WHERE normalized_description='netflix'",
            [],
        )
        .unwrap();
        assert_eq!(generate_upcoming(&conn).unwrap(), 1);
        // Idempotent: running again creates no duplicate.
        assert_eq!(generate_upcoming(&conn).unwrap(), 0);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM upcoming_payments", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }

    #[test]
    fn list_status_and_include_commands() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();

        let listed = list_recurring_payments_core(&conn).unwrap();
        assert_eq!(listed.len(), 1);
        let id = listed[0].id.clone();

        // Status validation + setter.
        assert!(set_recurring_status_core(&conn, &id, "bogus").is_err());
        set_recurring_status_core(&conn, &id, "confirmed").unwrap();
        assert_eq!(get(&conn, "netflix").status, "confirmed");
        assert!(set_recurring_status_core(&conn, "ghost", "confirmed").is_err());

        // include_in_planning toggle.
        set_recurring_include_in_planning_core(&conn, &id, false).unwrap();
        assert!(!get(&conn, "netflix").include_in_planning);
        assert!(set_recurring_include_in_planning_core(&conn, "ghost", true).is_err());
    }

    #[test]
    fn rename_persists_across_redetect() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        let id = list_recurring_payments_core(&conn).unwrap()[0].id.clone();

        // Empty names rejected; a real rename sticks.
        assert!(rename_recurring_payment_core(&conn, &id, "   ").is_err());
        rename_recurring_payment_core(&conn, &id, "Netflix Family Plan").unwrap();
        assert_eq!(get(&conn, "netflix").merchant_name, "Netflix Family Plan");

        // A new occurrence + re-detect must NOT clobber the custom name — even for
        // a still-candidate row that the cleanup DELETE would otherwise remove.
        add_tx(&conn, "2026-07-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 7, 20).unwrap()).unwrap();
        let rp = get(&conn, "netflix");
        assert_eq!(rp.merchant_name, "Netflix Family Plan"); // preserved
        assert_eq!(rp.last_seen_date.as_deref(), Some("2026-07-05")); // stats refreshed
        assert!(rename_recurring_payment_core(&conn, "ghost", "X").is_err());
    }

    #[test]
    fn upcoming_list_filter_and_status() {
        let conn = fresh_db();
        add_tx(&conn, "2026-04-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-05-05", -12.99, "NETFLIX", "subscriptions");
        add_tx(&conn, "2026-06-05", -12.99, "NETFLIX", "subscriptions");
        detect(&conn, NaiveDate::from_ymd_opt(2026, 6, 20).unwrap()).unwrap();
        conn.execute(
            "UPDATE recurring_payments SET status='confirmed' WHERE normalized_description='netflix'",
            [],
        )
        .unwrap();
        generate_upcoming(&conn).unwrap();

        // No filter shows the planned payment.
        let all = list_upcoming_payments_core(&conn, None).unwrap();
        assert_eq!(all.len(), 1);
        let id = all[0].id.clone();

        // until filter before the date hides it; after shows it.
        assert_eq!(list_upcoming_payments_core(&conn, Some("2026-01-01".into())).unwrap().len(), 0);
        assert_eq!(list_upcoming_payments_core(&conn, Some("2026-12-31".into())).unwrap().len(), 1);

        // Status validation + transition removes it from the planned list.
        assert!(set_upcoming_status_core(&conn, &id, "bogus").is_err());
        set_upcoming_status_core(&conn, &id, "paid").unwrap();
        assert_eq!(list_upcoming_payments_core(&conn, None).unwrap().len(), 0);
        assert!(set_upcoming_status_core(&conn, "ghost", "paid").is_err());
    }
}
