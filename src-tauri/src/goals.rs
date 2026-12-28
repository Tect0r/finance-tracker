//! Financial goals — Planning upgrade Phase 7.
//!
//! Simple goal tracking (savings / investment / debt repayment / emergency fund
//! / custom): target vs current amount, monthly contribution, and a derived
//! progress %, remaining amount, and estimated months/finish date. Emergency-
//! fund targets are computed in the UI from monthly income × target months
//! (spec §22); the backend just stores the resulting target_amount.

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::{Datelike, Local, NaiveDate};
use rusqlite::{Connection, Row};
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::db::db_err;

const VALID_GOAL_TYPES: &[&str] =
    &["emergency_fund", "savings", "investment", "debt_repayment", "custom"];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FinancialGoal {
    pub id: String,
    pub name: String,
    pub goal_type: String,
    pub target_amount: f64,
    pub current_amount: f64,
    pub monthly_contribution: f64,
    pub linked_category_id: Option<String>,
    pub linked_category_name: Option<String>,
    pub target_date: Option<String>,
    pub is_active: bool,
    // ---- derived ----
    pub progress_percent: f64,
    pub remaining_amount: f64,
    /// Whole months to reach the target at the current contribution; None when
    /// no contribution is set and the goal isn't already met.
    pub months_remaining: Option<i64>,
    /// Estimated completion date based on months_remaining.
    pub projected_completion_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewGoal {
    pub name: String,
    pub goal_type: String,
    pub target_amount: f64,
    #[serde(default)]
    pub current_amount: Option<f64>,
    #[serde(default)]
    pub monthly_contribution: Option<f64>,
    #[serde(default)]
    pub linked_category_id: Option<String>,
    #[serde(default)]
    pub target_date: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GoalUpdate {
    pub id: String,
    pub name: String,
    pub goal_type: String,
    pub target_amount: f64,
    pub current_amount: f64,
    pub monthly_contribution: f64,
    #[serde(default)]
    pub linked_category_id: Option<String>,
    #[serde(default)]
    pub target_date: Option<String>,
    pub is_active: bool,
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

fn add_months(d: NaiveDate, n: i64) -> NaiveDate {
    let total = d.month0() as i64 + n;
    let year = d.year() + (total.div_euclid(12)) as i32;
    let month = total.rem_euclid(12) as u32 + 1;
    let day = (d.day() as i64).min(days_in_month(year, month)) as u32;
    NaiveDate::from_ymd_opt(year, month, day).unwrap_or(d)
}

fn validate(name: &str, goal_type: &str, target: f64) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Goal name cannot be empty.".to_string());
    }
    if !VALID_GOAL_TYPES.contains(&goal_type) {
        return Err("Invalid goal type. Use emergency_fund, savings, investment, debt_repayment, or custom.".to_string());
    }
    if target <= 0.0 {
        return Err("Target amount must be greater than zero.".to_string());
    }
    Ok(())
}

/// Fill the derived progress fields for a goal as of `today`.
fn derive(goal: &mut FinancialGoal, today: NaiveDate) {
    goal.progress_percent = if goal.target_amount > 0.0 {
        (goal.current_amount / goal.target_amount * 100.0).clamp(0.0, 100.0)
    } else {
        0.0
    };
    goal.remaining_amount = (goal.target_amount - goal.current_amount).max(0.0);
    goal.months_remaining = if goal.remaining_amount <= 0.0 {
        Some(0)
    } else if goal.monthly_contribution > 0.0 {
        Some((goal.remaining_amount / goal.monthly_contribution).ceil() as i64)
    } else {
        None
    };
    goal.projected_completion_date = match goal.months_remaining {
        Some(m) if m > 0 => Some(add_months(today, m).format("%Y-%m-%d").to_string()),
        _ => None,
    };
}

const GOAL_SELECT: &str = "SELECT g.id, g.name, g.goal_type, g.target_amount, g.current_amount,
        g.monthly_contribution, g.linked_category_id, c.name AS linked_category_name,
        g.target_date, g.is_active
     FROM financial_goals g
     LEFT JOIN categories c ON c.id = g.linked_category_id";

fn row_to_goal(r: &Row) -> rusqlite::Result<FinancialGoal> {
    Ok(FinancialGoal {
        id: r.get("id")?,
        name: r.get("name")?,
        goal_type: r.get("goal_type")?,
        target_amount: r.get("target_amount")?,
        current_amount: r.get("current_amount")?,
        monthly_contribution: r.get("monthly_contribution")?,
        linked_category_id: r.get("linked_category_id")?,
        linked_category_name: r.get("linked_category_name")?,
        target_date: r.get("target_date")?,
        is_active: r.get::<_, i64>("is_active")? != 0,
        progress_percent: 0.0,
        remaining_amount: 0.0,
        months_remaining: None,
        projected_completion_date: None,
    })
}

fn get_goal(conn: &Connection, id: &str, today: NaiveDate) -> Result<FinancialGoal, String> {
    let mut goal = conn
        .query_row(&format!("{GOAL_SELECT} WHERE g.id = ?1"), [id], row_to_goal)
        .map_err(db_err)?;
    derive(&mut goal, today);
    Ok(goal)
}

/// List goals, active first, then by name.
#[tauri::command]
pub fn list_goals(state: State<AppState>) -> Result<Vec<FinancialGoal>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_goals_core(&conn, Local::now().date_naive())
}

fn list_goals_core(conn: &Connection, today: NaiveDate) -> Result<Vec<FinancialGoal>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "{GOAL_SELECT} ORDER BY g.is_active DESC, g.name COLLATE NOCASE"
        ))
        .map_err(db_err)?;
    let mut goals = stmt
        .query_map([], row_to_goal)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    for g in &mut goals {
        derive(g, today);
    }
    Ok(goals)
}

#[tauri::command]
pub fn create_goal(state: State<AppState>, payload: NewGoal) -> Result<FinancialGoal, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_goal_core(&conn, payload, Local::now().date_naive())
}

fn create_goal_core(
    conn: &Connection,
    payload: NewGoal,
    today: NaiveDate,
) -> Result<FinancialGoal, String> {
    validate(&payload.name, &payload.goal_type, payload.target_amount)?;
    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO financial_goals
            (id, name, goal_type, target_amount, current_amount, monthly_contribution,
             linked_category_id, target_date, is_active, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?9)",
        rusqlite::params![
            id,
            payload.name.trim(),
            payload.goal_type,
            payload.target_amount,
            payload.current_amount.unwrap_or(0.0).max(0.0),
            payload.monthly_contribution.unwrap_or(0.0).max(0.0),
            payload.linked_category_id,
            payload.target_date,
            now,
        ],
    )
    .map_err(db_err)?;
    get_goal(conn, &id, today)
}

#[tauri::command]
pub fn update_goal(state: State<AppState>, payload: GoalUpdate) -> Result<FinancialGoal, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_goal_core(&conn, payload, Local::now().date_naive())
}

fn update_goal_core(
    conn: &Connection,
    payload: GoalUpdate,
    today: NaiveDate,
) -> Result<FinancialGoal, String> {
    validate(&payload.name, &payload.goal_type, payload.target_amount)?;
    let changed = conn
        .execute(
            "UPDATE financial_goals
             SET name = ?2, goal_type = ?3, target_amount = ?4, current_amount = ?5,
                 monthly_contribution = ?6, linked_category_id = ?7, target_date = ?8,
                 is_active = ?9, updated_at = ?10
             WHERE id = ?1",
            rusqlite::params![
                payload.id,
                payload.name.trim(),
                payload.goal_type,
                payload.target_amount,
                payload.current_amount.max(0.0),
                payload.monthly_contribution.max(0.0),
                payload.linked_category_id,
                payload.target_date,
                payload.is_active as i64,
                now_iso(),
            ],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Goal not found.".to_string());
    }
    get_goal(conn, &payload.id, today)
}

#[tauri::command]
pub fn delete_goal(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_goal_core(&conn, &id)
}

fn delete_goal_core(conn: &Connection, id: &str) -> Result<(), String> {
    let changed = conn
        .execute("DELETE FROM financial_goals WHERE id = ?1", [id])
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Goal not found.".to_string());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        conn
    }

    fn insert(conn: &Connection, target: f64, current: f64, contribution: f64) -> String {
        let id = new_id();
        let now = now_iso();
        conn.execute(
            "INSERT INTO financial_goals (id, name, goal_type, target_amount, current_amount, monthly_contribution, linked_category_id, target_date, is_active, created_at, updated_at)
             VALUES (?1, 'Emergency Fund', 'emergency_fund', ?2, ?3, ?4, NULL, NULL, 1, ?5, ?5)",
            rusqlite::params![id, target, current, contribution, now],
        )
        .unwrap();
        id
    }

    fn load(conn: &Connection, id: &str, today: NaiveDate) -> FinancialGoal {
        get_goal(conn, id, today).unwrap()
    }

    #[test]
    fn progress_and_months_remaining() {
        let conn = fresh_db();
        // Target 6000, have 1500, saving 500/mo → 50% short by 4500 → 9 months.
        let id = insert(&conn, 6000.0, 1500.0, 500.0);
        let today = NaiveDate::from_ymd_opt(2026, 6, 15).unwrap();
        let g = load(&conn, &id, today);
        assert!((g.progress_percent - 25.0).abs() < 1e-9);
        assert_eq!(g.remaining_amount, 4500.0);
        assert_eq!(g.months_remaining, Some(9));
        assert_eq!(g.projected_completion_date.as_deref(), Some("2027-03-15"));
    }

    #[test]
    fn rounds_partial_month_up() {
        let conn = fresh_db();
        // Remaining 100, contribution 30 → 3.33 → 4 months.
        let id = insert(&conn, 100.0, 0.0, 30.0);
        let g = load(&conn, &id, NaiveDate::from_ymd_opt(2026, 1, 31).unwrap());
        assert_eq!(g.months_remaining, Some(4));
        // Jan 31 + 4 months → May 31.
        assert_eq!(g.projected_completion_date.as_deref(), Some("2026-05-31"));
    }

    #[test]
    fn met_goal_is_capped_and_zero_months() {
        let conn = fresh_db();
        let id = insert(&conn, 1000.0, 1200.0, 100.0);
        let g = load(&conn, &id, NaiveDate::from_ymd_opt(2026, 6, 1).unwrap());
        assert!((g.progress_percent - 100.0).abs() < 1e-9); // capped
        assert_eq!(g.remaining_amount, 0.0);
        assert_eq!(g.months_remaining, Some(0));
        assert_eq!(g.projected_completion_date, None);
    }

    #[test]
    fn no_contribution_means_unknown_months() {
        let conn = fresh_db();
        let id = insert(&conn, 1000.0, 100.0, 0.0);
        let g = load(&conn, &id, NaiveDate::from_ymd_opt(2026, 6, 1).unwrap());
        assert_eq!(g.months_remaining, None);
        assert_eq!(g.projected_completion_date, None);
    }

    #[test]
    fn create_validates_and_lists_with_derived_fields() {
        let conn = fresh_db();
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();

        // Validation failures.
        assert!(create_goal_core(
            &conn,
            NewGoal {
                name: "  ".into(),
                goal_type: "savings".into(),
                target_amount: 100.0,
                current_amount: None,
                monthly_contribution: None,
                linked_category_id: None,
                target_date: None,
            },
            today,
        )
        .is_err());
        assert!(create_goal_core(
            &conn,
            NewGoal {
                name: "X".into(),
                goal_type: "bogus".into(),
                target_amount: 100.0,
                current_amount: None,
                monthly_contribution: None,
                linked_category_id: None,
                target_date: None,
            },
            today,
        )
        .is_err());
        assert!(create_goal_core(
            &conn,
            NewGoal {
                name: "X".into(),
                goal_type: "savings".into(),
                target_amount: 0.0,
                current_amount: None,
                monthly_contribution: None,
                linked_category_id: None,
                target_date: None,
            },
            today,
        )
        .is_err());

        let g = create_goal_core(
            &conn,
            NewGoal {
                name: " Car ".into(),
                goal_type: "savings".into(),
                target_amount: 1200.0,
                current_amount: Some(200.0),
                monthly_contribution: Some(100.0),
                linked_category_id: None,
                target_date: None,
            },
            today,
        )
        .unwrap();
        assert_eq!(g.name, "Car");
        assert_eq!(g.remaining_amount, 1000.0);
        assert_eq!(g.months_remaining, Some(10));

        let listed = list_goals_core(&conn, today).unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].name, "Car");
    }

    #[test]
    fn update_and_delete_goal() {
        let conn = fresh_db();
        let today = NaiveDate::from_ymd_opt(2026, 6, 1).unwrap();
        let id = insert(&conn, 1000.0, 0.0, 0.0);

        let updated = update_goal_core(
            &conn,
            GoalUpdate {
                id: id.clone(),
                name: "Renamed".into(),
                goal_type: "savings".into(),
                target_amount: 2000.0,
                current_amount: 500.0,
                monthly_contribution: 250.0,
                linked_category_id: None,
                target_date: None,
                is_active: true,
            },
            today,
        )
        .unwrap();
        assert_eq!(updated.name, "Renamed");
        assert_eq!(updated.target_amount, 2000.0);
        assert_eq!(updated.months_remaining, Some(6));

        // Updating a missing goal errors.
        assert!(update_goal_core(
            &conn,
            GoalUpdate {
                id: "ghost".into(),
                name: "X".into(),
                goal_type: "savings".into(),
                target_amount: 10.0,
                current_amount: 0.0,
                monthly_contribution: 0.0,
                linked_category_id: None,
                target_date: None,
                is_active: true,
            },
            today,
        )
        .is_err());

        delete_goal_core(&conn, &id).unwrap();
        assert!(list_goals_core(&conn, today).unwrap().is_empty());
        assert!(delete_goal_core(&conn, "ghost").is_err());
    }
}
