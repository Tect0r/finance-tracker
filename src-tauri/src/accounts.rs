//! Accounts & safe-to-spend — Planning upgrade Phase 6.
//!
//! Balances are entered manually (the MVP imports files, not a live bank feed),
//! so the app never pretends to know the real-time balance. Safe-to-spend uses
//! the simple MVP formula (spec §18):
//!   safe_to_spend = current_balance − upcoming_until_horizon − planned_savings_remaining
//! where the horizon is the next income date if set, else the end of the month.

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::{Local, NaiveDate};
use rusqlite::{Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::db_err;

const VALID_ACCOUNT_TYPES: &[&str] =
    &["checking", "savings", "credit_card", "paypal", "cash", "investment", "other"];

const DEFAULT_WARNING_THRESHOLD: f64 = 100.0;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub currency: String,
    pub opening_balance: f64,
    pub current_balance: f64,
    pub include_in_safe_to_spend: bool,
    pub is_archived: bool,
    pub provider: Option<String>,
    pub iban_suffix: Option<String>,
    pub icon: Option<String>,
    pub color_token: Option<String>,
    pub sort_order: i64,
    pub transaction_count: i64,
    /// True for the fallback account new transactions use when none is chosen.
    pub is_default: bool,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAccount {
    pub name: String,
    pub r#type: String,
    #[serde(default)]
    pub currency: Option<String>,
    #[serde(default)]
    pub opening_balance: Option<f64>,
    pub current_balance: f64,
    #[serde(default)]
    pub include_in_safe_to_spend: Option<bool>,
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub iban_suffix: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color_token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountUpdate {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub current_balance: f64,
    pub include_in_safe_to_spend: bool,
    pub is_archived: bool,
    /// Optional metadata: `None` leaves the stored value unchanged, an empty
    /// string clears it.
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub iban_suffix: Option<String>,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub color_token: Option<String>,
}

/// One upcoming obligation subtracted by safe-to-spend (for the explanation).
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeUpcoming {
    pub name: String,
    pub expected_date: String,
    pub expected_amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SafeToSpend {
    pub current_balance: f64,
    pub upcoming_total: f64,
    pub planned_savings_remaining: f64,
    pub safe_to_spend: f64,
    /// Date through which upcoming payments are counted ("YYYY-MM-DD").
    pub horizon_date: String,
    pub horizon_is_next_income: bool,
    /// ok | low | negative.
    pub status: String,
    pub warning_threshold: f64,
    pub has_accounts: bool,
    pub upcoming: Vec<SafeUpcoming>,
}

fn validate_account_type(t: &str) -> Result<(), String> {
    if VALID_ACCOUNT_TYPES.contains(&t) {
        Ok(())
    } else {
        Err("Invalid account type. Use checking, savings, credit_card, paypal, cash, investment, or other.".to_string())
    }
}

fn row_to_account(r: &Row) -> rusqlite::Result<Account> {
    Ok(Account {
        id: r.get("id")?,
        name: r.get("name")?,
        r#type: r.get("type")?,
        currency: r.get("currency")?,
        opening_balance: r.get("opening_balance")?,
        current_balance: r.get("current_balance")?,
        include_in_safe_to_spend: r.get::<_, i64>("include_in_safe_to_spend")? != 0,
        is_archived: r.get::<_, i64>("is_archived")? != 0,
        provider: r.get("provider")?,
        iban_suffix: r.get("iban_suffix")?,
        icon: r.get("icon")?,
        color_token: r.get("color_token")?,
        sort_order: r.get("sort_order")?,
        transaction_count: r.get("transaction_count")?,
        is_default: r.get::<_, i64>("is_default")? != 0,
        created_at: r.get("created_at")?,
        updated_at: r.get("updated_at")?,
    })
}

const ACCOUNT_COLS: &str = "accounts.id AS id, name, type, currency, opening_balance, current_balance,
        include_in_safe_to_spend, is_archived, provider, iban_suffix, icon, color_token, sort_order,
        (SELECT COUNT(*) FROM transactions t WHERE t.account_id = accounts.id) AS transaction_count,
        (accounts.id = COALESCE((SELECT value FROM settings WHERE key = 'defaultAccountId'), '')) AS is_default,
        created_at, updated_at";

fn get_account(conn: &Connection, id: &str) -> Result<Account, String> {
    conn.query_row(
        &format!("SELECT {ACCOUNT_COLS} FROM accounts WHERE accounts.id = ?1"),
        [id],
        row_to_account,
    )
    .map_err(db_err)
}

#[tauri::command]
pub fn list_accounts(state: State<AppState>) -> Result<Vec<Account>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_accounts_core(&conn)
}

fn list_accounts_core(conn: &Connection) -> Result<Vec<Account>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {ACCOUNT_COLS} FROM accounts ORDER BY is_archived, sort_order, name COLLATE NOCASE"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_account)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

#[tauri::command]
pub fn create_account(state: State<AppState>, payload: NewAccount) -> Result<Account, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_account_core(&conn, payload)
}

fn create_account_core(conn: &Connection, payload: NewAccount) -> Result<Account, String> {
    if payload.name.trim().is_empty() {
        return Err("Account name cannot be empty.".to_string());
    }
    validate_account_type(&payload.r#type)?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance,
            include_in_safe_to_spend, is_archived, provider, iban_suffix, icon, color_token,
            sort_order, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?9, ?10, ?11, ?12,
            (SELECT COALESCE(MAX(sort_order), -1) + 1 FROM accounts), ?8, ?8)",
        rusqlite::params![
            id,
            payload.name.trim(),
            payload.r#type,
            payload.currency.unwrap_or_else(|| "EUR".to_string()),
            payload.opening_balance.unwrap_or(0.0),
            payload.current_balance,
            payload.include_in_safe_to_spend.unwrap_or(true) as i64,
            now,
            clean(&payload.provider),
            clean(&payload.iban_suffix),
            clean(&payload.icon),
            clean(&payload.color_token),
        ],
    )
    .map_err(db_err)?;
    get_account(conn, &id)
}

#[tauri::command]
pub fn update_account(state: State<AppState>, payload: AccountUpdate) -> Result<Account, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_account_core(&conn, payload)
}

fn update_account_core(conn: &Connection, payload: AccountUpdate) -> Result<Account, String> {
    if payload.name.trim().is_empty() {
        return Err("Account name cannot be empty.".to_string());
    }
    validate_account_type(&payload.r#type)?;
    let changed = conn
        .execute(
            "UPDATE accounts
             SET name = ?2, type = ?3, current_balance = ?4, include_in_safe_to_spend = ?5,
                 is_archived = ?6, updated_at = ?7,
                 provider = CASE WHEN ?8 THEN ?9 ELSE provider END,
                 iban_suffix = CASE WHEN ?10 THEN ?11 ELSE iban_suffix END,
                 icon = CASE WHEN ?12 THEN ?13 ELSE icon END,
                 color_token = CASE WHEN ?14 THEN ?15 ELSE color_token END
             WHERE id = ?1",
            rusqlite::params![
                payload.id,
                payload.name.trim(),
                payload.r#type,
                payload.current_balance,
                payload.include_in_safe_to_spend as i64,
                payload.is_archived as i64,
                now_iso(),
                payload.provider.is_some(),
                clean(&payload.provider),
                payload.iban_suffix.is_some(),
                clean(&payload.iban_suffix),
                payload.icon.is_some(),
                clean(&payload.icon),
                payload.color_token.is_some(),
                clean(&payload.color_token),
            ],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Account not found.".to_string());
    }
    get_account(conn, &payload.id)
}

/// Trim an optional text field; empty becomes NULL.
fn clean(v: &Option<String>) -> Option<String> {
    v.as_deref().map(str::trim).filter(|x| !x.is_empty()).map(str::to_string)
}

/// Delete an account — only allowed when nothing references it (no
/// transactions, import batches or upcoming payments). Otherwise archive it.
#[tauri::command]
pub fn delete_account(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_account_core(&conn, &id)
}

fn delete_account_core(conn: &Connection, id: &str) -> Result<(), String> {
    let refs = |sql: &str| -> Result<i64, String> {
        conn.query_row(sql, [id], |r| r.get(0)).map_err(db_err)
    };
    let tx = refs("SELECT COUNT(*) FROM transactions WHERE account_id = ?1")?;
    let batches = refs("SELECT COUNT(*) FROM import_batches WHERE account_id = ?1")?;
    let upcoming = refs("SELECT COUNT(*) FROM upcoming_payments WHERE account_id = ?1")?;
    if tx + batches + upcoming > 0 {
        return Err("This account has transactions or imports and can't be deleted — archive it instead.".to_string());
    }
    let is_default: i64 = refs(
        "SELECT COUNT(*) FROM settings WHERE key = 'defaultAccountId' AND value = ?1",
    )?;
    let changed = conn.execute("DELETE FROM accounts WHERE id = ?1", [id]).map_err(db_err)?;
    if changed == 0 {
        return Err("Account not found.".to_string());
    }
    if is_default > 0 {
        conn.execute("DELETE FROM settings WHERE key = 'defaultAccountId'", []).map_err(db_err)?;
        crate::migrations::ensure_default_account(conn).map_err(db_err)?;
    }
    Ok(())
}

/// Persist a new display order: `ids` lists account ids in the desired order.
#[tauri::command]
pub fn reorder_accounts(state: State<AppState>, ids: Vec<String>) -> Result<(), String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    reorder_accounts_core(&mut conn, &ids)
}

fn reorder_accounts_core(conn: &mut Connection, ids: &[String]) -> Result<(), String> {
    let tx = conn.transaction().map_err(db_err)?;
    for (i, id) in ids.iter().enumerate() {
        tx.execute(
            "UPDATE accounts SET sort_order = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, i as i64, now_iso()],
        )
        .map_err(db_err)?;
    }
    tx.commit().map_err(db_err)
}

/// Set (or clear) the expected next-income date for a month, creating the budget
/// period if needed.
#[tauri::command]
pub fn set_next_income_date(
    state: State<AppState>,
    month: String,
    date: Option<String>,
) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_next_income_date_core(&conn, &month, date)
}

fn set_next_income_date_core(
    conn: &Connection,
    month: &str,
    date: Option<String>,
) -> Result<(), String> {
    let (year, mon) = parse_month(month)?;
    let now = now_iso();
    // Ensure a period row exists, then set the date.
    conn.execute(
        "INSERT OR IGNORE INTO budget_periods (id, year, month, name, expected_income, planned_savings, notes, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, 0, 0, NULL, ?5, ?5)",
        rusqlite::params![new_id(), year, mon, month_label(year, mon), now],
    )
    .map_err(db_err)?;
    conn.execute(
        "UPDATE budget_periods SET next_income_date = ?3, updated_at = ?4 WHERE year = ?1 AND month = ?2",
        rusqlite::params![year, mon, date, now],
    )
    .map_err(db_err)?;
    Ok(())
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
    let name = MONTH_NAMES.get((month - 1) as usize).copied().unwrap_or("");
    format!("{} {}", name, year)
}

fn days_in_month(year: i64, month: i64) -> i64 {
    let (ny, nm) = if month >= 12 { (year + 1, 1) } else { (year, month + 1) };
    match (
        NaiveDate::from_ymd_opt(year as i32, month as u32, 1),
        NaiveDate::from_ymd_opt(ny as i32, nm as u32, 1),
    ) {
        (Some(a), Some(b)) => (b - a).num_days(),
        _ => 30,
    }
}

/// Compute safe-to-spend for a month as of `today`.
fn safe_to_spend(conn: &Connection, month: &str, today: NaiveDate) -> Result<SafeToSpend, String> {
    let (year, mon) = parse_month(month)?;

    // Sum of included, non-archived account balances.
    let (current_balance, account_count): (f64, i64) = conn
        .query_row(
            "SELECT COALESCE(SUM(CASE WHEN include_in_safe_to_spend = 1 THEN current_balance ELSE 0 END), 0),
                    COALESCE(SUM(include_in_safe_to_spend), 0)
             FROM accounts WHERE is_archived = 0",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(db_err)?;

    // Planned savings + next income date for the month.
    let (planned_savings, next_income_date): (f64, Option<String>) = conn
        .query_row(
            "SELECT planned_savings, next_income_date FROM budget_periods WHERE year = ?1 AND month = ?2",
            rusqlite::params![year, mon],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_err)?
        .unwrap_or((0.0, None));

    // Horizon: next income date if set, else the last day of the month.
    let month_end = format!("{:04}-{:02}-{:02}", year, mon, days_in_month(year, mon));
    let (horizon_date, horizon_is_next_income) = match next_income_date {
        Some(d) if !d.trim().is_empty() => (d, true),
        _ => (month_end, false),
    };

    // Planned upcoming obligations due on/before the horizon.
    let mut stmt = conn
        .prepare(
            "SELECT name, expected_date, expected_amount FROM upcoming_payments
             WHERE status = 'planned' AND expected_date <= ?1
             ORDER BY expected_date",
        )
        .map_err(db_err)?;
    let upcoming: Vec<SafeUpcoming> = stmt
        .query_map([&horizon_date], |r| {
            Ok(SafeUpcoming {
                name: r.get(0)?,
                expected_date: r.get(1)?,
                expected_amount: r.get(2)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    let upcoming_total: f64 = upcoming.iter().map(|u| u.expected_amount).sum();

    // Planned savings not yet moved this month (internal goal categories).
    let savings_moved: f64 = conn
        .query_row(
            "SELECT COALESCE(SUM(ABS(t.amount)), 0)
             FROM transactions t JOIN categories c ON c.id = t.category_id
             WHERE substr(t.date, 1, 7) = ?1 AND t.ignored = 0
               AND c.cost_behavior = 'internal' AND c.spending_role = 'goal'",
            [month],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    let planned_savings_remaining = (planned_savings - savings_moved).max(0.0);

    let safe = current_balance - upcoming_total - planned_savings_remaining;

    let warning_threshold: f64 = conn
        .query_row(
            "SELECT value FROM settings WHERE key = 'safeToSpendWarningThreshold'",
            [],
            |r| r.get::<_, String>(0),
        )
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(DEFAULT_WARNING_THRESHOLD);

    let status = if safe < 0.0 {
        "negative"
    } else if safe < warning_threshold {
        "low"
    } else {
        "ok"
    };
    let _ = today; // reserved (overdue filtering uses status only for now)

    Ok(SafeToSpend {
        current_balance,
        upcoming_total,
        planned_savings_remaining,
        safe_to_spend: safe,
        horizon_date,
        horizon_is_next_income,
        status: status.to_string(),
        warning_threshold,
        has_accounts: account_count > 0,
        upcoming,
    })
}

#[tauri::command]
pub fn get_safe_to_spend(state: State<AppState>, month: String) -> Result<SafeToSpend, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    safe_to_spend(&conn, &month, Local::now().date_naive())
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

    fn add_account(conn: &Connection, name: &str, balance: f64, include: i64, archived: i64) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance, include_in_safe_to_spend, is_archived, created_at, updated_at)
             VALUES (?1, ?2, 'checking', 'EUR', 0, ?3, ?4, ?5, ?6, ?6)",
            rusqlite::params![new_id(), name, balance, include, archived, now],
        )
        .unwrap();
    }

    fn add_upcoming(conn: &Connection, name: &str, amount: f64, date: &str, status: &str) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO upcoming_payments (id, recurring_payment_id, name, category_id, expected_amount, expected_date, status, account_id, created_at, updated_at)
             VALUES (?1, NULL, ?2, NULL, ?3, ?4, ?5, NULL, ?6, ?6)",
            rusqlite::params![new_id(), name, amount, date, status, now],
        )
        .unwrap();
    }

    #[test]
    fn safe_to_spend_simple_formula() {
        let conn = fresh_db();
        add_account(&conn, "Checking", 1500.0, 1, 0);
        add_account(&conn, "Savings", 5000.0, 0, 0); // excluded
        add_account(&conn, "Old", 999.0, 1, 1); // archived → excluded
        add_upcoming(&conn, "Rent", 1000.0, "2026-06-28", "planned");
        add_upcoming(&conn, "Netflix", 12.99, "2026-07-10", "planned"); // beyond month end → excluded
        add_upcoming(&conn, "Paid one", 50.0, "2026-06-20", "paid"); // not planned → excluded

        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let s = safe_to_spend(&conn, "2026-06", today).unwrap();
        assert!(s.has_accounts);
        assert_eq!(s.current_balance, 1500.0);
        assert_eq!(s.upcoming_total, 1000.0); // only rent (within month, planned)
        assert_eq!(s.upcoming.len(), 1);
        assert!(!s.horizon_is_next_income);
        assert_eq!(s.horizon_date, "2026-06-30");
        assert_eq!(s.safe_to_spend, 500.0);
        assert_eq!(s.status, "ok"); // 500 >= 100
    }

    #[test]
    fn next_income_date_sets_horizon_and_savings_reduce() {
        let conn = fresh_db();
        add_account(&conn, "Checking", 1000.0, 1, 0);
        // Period with planned savings 200 and next income date on the 25th.
        set_next_income_date_core(&conn, "2026-06", Some("2026-06-25".to_string())).unwrap();
        conn.execute(
            "UPDATE budget_periods SET planned_savings = 200 WHERE year = 2026 AND month = 6",
            [],
        )
        .unwrap();
        add_upcoming(&conn, "Rent", 600.0, "2026-06-20", "planned"); // before horizon
        add_upcoming(&conn, "Phone", 30.0, "2026-06-28", "planned"); // after next income → excluded

        let today = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        let s = safe_to_spend(&conn, "2026-06", today).unwrap();
        assert!(s.horizon_is_next_income);
        assert_eq!(s.horizon_date, "2026-06-25");
        assert_eq!(s.upcoming_total, 600.0);
        assert_eq!(s.planned_savings_remaining, 200.0); // nothing moved yet
        assert_eq!(s.safe_to_spend, 200.0); // 1000 - 600 - 200
        assert_eq!(s.status, "ok");
    }

    #[test]
    fn low_and_negative_status() {
        let conn = fresh_db();
        add_account(&conn, "Checking", 150.0, 1, 0);
        add_upcoming(&conn, "Rent", 80.0, "2026-06-20", "planned");
        let today = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        let s = safe_to_spend(&conn, "2026-06", today).unwrap();
        assert_eq!(s.safe_to_spend, 70.0);
        assert_eq!(s.status, "low"); // < 100

        add_upcoming(&conn, "Insurance", 200.0, "2026-06-22", "planned");
        let s2 = safe_to_spend(&conn, "2026-06", today).unwrap();
        assert_eq!(s2.safe_to_spend, -130.0);
        assert_eq!(s2.status, "negative");
    }

    #[test]
    fn no_accounts_flag() {
        let conn = fresh_db();
        let today = NaiveDate::from_ymd_opt(2026, 6, 10).unwrap();
        let s = safe_to_spend(&conn, "2026-06", today).unwrap();
        assert!(!s.has_accounts);
        assert_eq!(s.current_balance, 0.0);
    }

    #[test]
    fn create_validates_lists_and_updates() {
        let conn = fresh_db();

        assert!(create_account_core(
            &conn,
            NewAccount {
                name: "  ".into(),
                r#type: "checking".into(),
                currency: None,
                opening_balance: None,
                current_balance: 0.0,
                include_in_safe_to_spend: None,
                provider: None,
                iban_suffix: None,
                icon: None,
                color_token: None,
            },
        )
        .is_err());
        assert!(create_account_core(
            &conn,
            NewAccount {
                name: "X".into(),
                r#type: "bogus".into(),
                currency: None,
                opening_balance: None,
                current_balance: 0.0,
                include_in_safe_to_spend: None,
                provider: None,
                iban_suffix: None,
                icon: None,
                color_token: None,
            },
        )
        .is_err());

        let acct = create_account_core(
            &conn,
            NewAccount {
                name: " Giro ".into(),
                r#type: "checking".into(),
                currency: None,
                opening_balance: Some(10.0),
                current_balance: 500.0,
                include_in_safe_to_spend: None,
                provider: None,
                iban_suffix: None,
                icon: None,
                color_token: None,
            },
        )
        .unwrap();
        assert_eq!(acct.name, "Giro");
        assert_eq!(acct.currency, "EUR"); // default
        assert!(acct.include_in_safe_to_spend); // default true
        assert_eq!(acct.current_balance, 500.0);

        let listed = list_accounts_core(&conn).unwrap();
        assert_eq!(listed.len(), 2, "generated default account + the new one");
        assert_eq!(listed.iter().filter(|a| a.is_default).count(), 1);

        let updated = update_account_core(
            &conn,
            AccountUpdate {
                id: acct.id.clone(),
                name: "Main".into(),
                r#type: "savings".into(),
                current_balance: 750.0,
                include_in_safe_to_spend: false,
                is_archived: true,
                provider: Some(" Sparkasse ".into()),
                iban_suffix: Some("1234".into()),
                icon: None,
                color_token: None,
            },
        )
        .unwrap();
        assert_eq!(updated.name, "Main");
        assert_eq!(updated.r#type, "savings");
        assert_eq!(updated.current_balance, 750.0);
        assert!(!updated.include_in_safe_to_spend);
        assert!(updated.is_archived);
        assert_eq!(updated.provider.as_deref(), Some("Sparkasse"));
        assert_eq!(updated.iban_suffix.as_deref(), Some("1234"));

        // Missing-row and validation errors on update.
        assert!(update_account_core(
            &conn,
            AccountUpdate {
                id: "ghost".into(),
                name: "X".into(),
                r#type: "checking".into(),
                current_balance: 0.0,
                include_in_safe_to_spend: true,
                is_archived: false,
                provider: None,
                iban_suffix: None,
                icon: None,
                color_token: None,
            },
        )
        .is_err());
    }

    #[test]
    fn set_next_income_date_clear_and_set() {
        let conn = fresh_db();
        // Setting creates the period and stores the date.
        set_next_income_date_core(&conn, "2026-06", Some("2026-06-25".into())).unwrap();
        let stored: Option<String> = conn
            .query_row(
                "SELECT next_income_date FROM budget_periods WHERE year = 2026 AND month = 6",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(stored.as_deref(), Some("2026-06-25"));

        // Clearing sets it back to NULL.
        set_next_income_date_core(&conn, "2026-06", None).unwrap();
        let cleared: Option<String> = conn
            .query_row(
                "SELECT next_income_date FROM budget_periods WHERE year = 2026 AND month = 6",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cleared, None);

        // Invalid month is rejected.
        assert!(set_next_income_date_core(&conn, "2026-13", None).is_err());
    }

    #[test]
    fn delete_only_when_empty_and_reorder_persists() {
        let mut conn = fresh_db();
        let mk = |conn: &Connection, n: &str| {
            create_account_core(
                conn,
                NewAccount {
                    name: n.into(),
                    r#type: "paypal".into(),
                    currency: None,
                    opening_balance: None,
                    current_balance: 0.0,
                    include_in_safe_to_spend: None,
                    provider: None,
                    iban_suffix: None,
                    icon: None,
                    color_token: None,
                },
            )
            .unwrap()
        };
        let a = mk(&conn, "A");
        let b = mk(&conn, "B");
        assert!(a.sort_order < b.sort_order, "new accounts append to the end");
        reorder_accounts_core(&mut conn, &[b.id.clone(), a.id.clone()]).unwrap();
        let order: Vec<String> = list_accounts_core(&conn).unwrap().into_iter().map(|x| x.name).collect();
        let pos = |n: &str| order.iter().position(|x| x == n).unwrap();
        assert!(pos("B") < pos("A"));

        // An account with a transaction cannot be deleted; an empty one can.
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, source_row_hash, ignored, created_at, updated_at, account_id)
             VALUES ('t', '2026-06-01', 'X', -1, 'expense', 'h', 0, 'x', 'x', ?1)",
            [&a.id],
        )
        .unwrap();
        assert!(delete_account_core(&conn, &a.id).is_err());
        assert_eq!(list_accounts_core(&conn).unwrap().iter().find(|x| x.id == a.id).unwrap().transaction_count, 1);
        delete_account_core(&conn, &b.id).unwrap();
        assert!(list_accounts_core(&conn).unwrap().iter().all(|x| x.id != b.id));
    }

    #[test]
    fn deleting_empty_default_account_recreates_a_default() {
        let conn = fresh_db();
        let default = list_accounts_core(&conn).unwrap().into_iter().find(|a| a.is_default).unwrap();
        delete_account_core(&conn, &default.id).unwrap();
        let after = list_accounts_core(&conn).unwrap();
        assert_eq!(after.iter().filter(|a| a.is_default).count(), 1, "a fallback account always exists");
    }
}
