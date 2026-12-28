//! Category CRUD commands exposed to the React frontend.

use crate::db::{new_id, now_iso};
use crate::models::{Category, CategoryUpdate, NewCategory};
use crate::AppState;
use rusqlite::{Connection, OptionalExtension, Row};
use tauri::State;

/// Valid category types. The canonical set is income/expense/internal/review
/// (finance_tracker_category_system.md); transfer/ignore are kept accepted for
/// backward compatibility with pre-existing data.
const VALID_TYPES: &[&str] = &["income", "expense", "internal", "review", "transfer", "ignore"];

fn validate_type(ty: &str) -> Result<(), String> {
    if VALID_TYPES.contains(&ty) {
        Ok(())
    } else {
        Err(format!(
            "Invalid category type '{}'. Must be one of: income, expense, internal, review.",
            ty
        ))
    }
}

/// Resolve the accounting flags for a category from its type plus optional
/// explicit overrides. A category must never count as both income and expense.
fn resolve_accounting_flags(
    ty: &str,
    expense_override: Option<bool>,
    income_override: Option<bool>,
) -> Result<(bool, bool), String> {
    let (default_expense, default_income) = match ty {
        "income" => (false, true),
        "expense" => (true, false),
        // internal / review / transfer / ignore: neither by default.
        _ => (false, false),
    };
    let counts_as_expense = expense_override.unwrap_or(default_expense);
    let counts_as_income = income_override.unwrap_or(default_income);
    if counts_as_expense && counts_as_income {
        return Err("A category cannot count as both income and expense.".to_string());
    }
    Ok((counts_as_expense, counts_as_income))
}

const VALID_COST_BEHAVIORS: &[&str] =
    &["fixed", "variable", "irregular", "internal", "income", "review"];
const VALID_SPENDING_ROLES: &[&str] = &["need", "want", "goal", "internal", "income", "review"];

/// Resolve planning metadata (cost_behavior, spending_role, is_budgetable) from
/// the category type plus optional explicit overrides, validating the values.
fn resolve_planning_meta(
    ty: &str,
    behavior_override: Option<String>,
    role_override: Option<String>,
    budgetable_override: Option<bool>,
) -> Result<(String, String, bool), String> {
    let (default_behavior, default_role, default_budgetable) = match ty {
        "income" => ("income", "income", false),
        "internal" | "transfer" => ("internal", "internal", false),
        "review" | "ignore" => ("review", "review", false),
        // expense
        _ => ("variable", "want", true),
    };
    let cost_behavior = behavior_override.unwrap_or_else(|| default_behavior.to_string());
    let spending_role = role_override.unwrap_or_else(|| default_role.to_string());
    if !VALID_COST_BEHAVIORS.contains(&cost_behavior.as_str()) {
        return Err(format!(
            "Invalid cost behavior '{}'. Must be one of: fixed, variable, irregular, internal, income, review.",
            cost_behavior
        ));
    }
    if !VALID_SPENDING_ROLES.contains(&spending_role.as_str()) {
        return Err(format!(
            "Invalid spending role '{}'. Must be one of: need, want, goal, internal, income, review.",
            spending_role
        ));
    }
    Ok((
        cost_behavior,
        spending_role,
        budgetable_override.unwrap_or(default_budgetable),
    ))
}

/// Enforce the two-level limit when a category is given a parent: the chosen
/// parent must itself be top-level (no grandparents allowed).
fn enforce_two_levels(conn: &Connection, parent_id: Option<&str>) -> Result<(), String> {
    let Some(parent_id) = parent_id else {
        return Ok(());
    };
    let grandparent: Option<Option<String>> = conn
        .query_row(
            "SELECT parent_id FROM categories WHERE id = ?1",
            [parent_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;
    match grandparent {
        None => Err("The selected parent category does not exist.".to_string()),
        Some(Some(_)) => Err(
            "Only two category levels are allowed: the chosen parent is already a subcategory."
                .to_string(),
        ),
        Some(None) => Ok(()),
    }
}

/// When assigning a parent to `id`, ensure `id` is not itself a parent of other
/// categories (which would create a third level).
fn ensure_not_a_parent(conn: &Connection, id: &str) -> Result<(), String> {
    let child_count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM categories WHERE parent_id = ?1",
            [id],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if child_count > 0 {
        Err("This category has subcategories, so it can't become a subcategory itself (only two levels are allowed).".to_string())
    } else {
        Ok(())
    }
}

fn validate_name(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        Err("Category name cannot be empty.".to_string())
    } else {
        Ok(())
    }
}

/// Map a SQLite row to a Category.
fn row_to_category(row: &Row) -> rusqlite::Result<Category> {
    Ok(Category {
        id: row.get("id")?,
        name: row.get("name")?,
        r#type: row.get("type")?,
        parent_id: row.get("parent_id")?,
        monthly_budget: row.get("monthly_budget")?,
        description: row.get("description")?,
        active: row.get::<_, i64>("active")? != 0,
        counts_as_expense: row.get::<_, i64>("counts_as_expense")? != 0,
        counts_as_income: row.get::<_, i64>("counts_as_income")? != 0,
        sort_order: row.get("sort_order")?,
        cost_behavior: row.get("cost_behavior")?,
        spending_role: row.get("spending_role")?,
        is_budgetable: row.get::<_, i64>("is_budgetable")? != 0,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

/// Column list for category SELECTs (kept in sync with `row_to_category`).
const CATEGORY_COLS: &str = "id, name, type, parent_id, monthly_budget, description, active,
        counts_as_expense, counts_as_income, sort_order, cost_behavior, spending_role,
        is_budgetable, created_at, updated_at";

/// Translate a rusqlite error into a user-facing message.
fn db_err(e: rusqlite::Error) -> String {
    match e {
        rusqlite::Error::SqliteFailure(_, Some(msg)) if msg.contains("UNIQUE") => {
            "A category with that name already exists.".to_string()
        }
        other => format!("Database error: {}", other),
    }
}

/// List all categories, ordered by name.
#[tauri::command]
pub fn list_categories(state: State<AppState>) -> Result<Vec<Category>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_categories_core(&conn)
}

fn list_categories_core(conn: &Connection) -> Result<Vec<Category>, String> {
    let mut stmt = conn
        .prepare(&format!(
            "SELECT {CATEGORY_COLS}
             FROM categories ORDER BY sort_order, name COLLATE NOCASE"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_category)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// Fetch a single category by id.
fn get_category(conn: &rusqlite::Connection, id: &str) -> Result<Category, String> {
    conn.query_row(
        &format!("SELECT {CATEGORY_COLS} FROM categories WHERE id = ?1"),
        [id],
        row_to_category,
    )
    .map_err(db_err)
}

/// Create a new category.
#[tauri::command]
pub fn create_category(state: State<AppState>, payload: NewCategory) -> Result<Category, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_category_core(&conn, payload)
}

fn create_category_core(conn: &Connection, payload: NewCategory) -> Result<Category, String> {
    validate_name(&payload.name)?;
    validate_type(&payload.r#type)?;
    let (counts_as_expense, counts_as_income) = resolve_accounting_flags(
        &payload.r#type,
        payload.counts_as_expense,
        payload.counts_as_income,
    )?;
    let (cost_behavior, spending_role, is_budgetable) = resolve_planning_meta(
        &payload.r#type,
        payload.cost_behavior.clone(),
        payload.spending_role.clone(),
        payload.is_budgetable,
    )?;

    enforce_two_levels(conn, payload.parent_id.as_deref())?;
    let id = new_id();
    let now = now_iso();
    let sort_order = payload.sort_order.unwrap_or(1000);
    conn.execute(
        "INSERT INTO categories (id, name, type, parent_id, monthly_budget, description, active,
            counts_as_expense, counts_as_income, sort_order, cost_behavior, spending_role,
            is_budgetable, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?13)",
        rusqlite::params![
            id,
            payload.name.trim(),
            payload.r#type,
            payload.parent_id,
            payload.monthly_budget,
            payload.description,
            counts_as_expense as i64,
            counts_as_income as i64,
            sort_order,
            cost_behavior,
            spending_role,
            is_budgetable as i64,
            now,
        ],
    )
    .map_err(db_err)?;
    // The chosen parent just became (or stayed) a parent category — make sure no
    // transaction is left assigned to it.
    if payload.parent_id.is_some() {
        crate::db::reassign_parent_category_transactions(conn).map_err(db_err)?;
    }
    get_category(conn, &id)
}

/// Update an existing category (name, type, parent, budget, description, active).
#[tauri::command]
pub fn update_category(state: State<AppState>, payload: CategoryUpdate) -> Result<Category, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_category_core(&conn, payload)
}

fn update_category_core(conn: &Connection, payload: CategoryUpdate) -> Result<Category, String> {
    validate_name(&payload.name)?;
    validate_type(&payload.r#type)?;
    if payload.parent_id.as_deref() == Some(payload.id.as_str()) {
        return Err("A category cannot be its own parent.".to_string());
    }
    let (counts_as_expense, counts_as_income) = resolve_accounting_flags(
        &payload.r#type,
        payload.counts_as_expense,
        payload.counts_as_income,
    )?;
    let (cost_behavior, spending_role, is_budgetable) = resolve_planning_meta(
        &payload.r#type,
        payload.cost_behavior.clone(),
        payload.spending_role.clone(),
        payload.is_budgetable,
    )?;

    if payload.parent_id.is_some() {
        enforce_two_levels(conn, payload.parent_id.as_deref())?;
        ensure_not_a_parent(conn, &payload.id)?;
    }
    let sort_order: i64 = match payload.sort_order {
        Some(s) => s,
        None => conn
            .query_row(
                "SELECT sort_order FROM categories WHERE id = ?1",
                [&payload.id],
                |r| r.get(0),
            )
            .optional()
            .map_err(db_err)?
            .unwrap_or(1000),
    };
    let now = now_iso();
    let changed = conn
        .execute(
            "UPDATE categories
             SET name = ?2, type = ?3, parent_id = ?4, monthly_budget = ?5, description = ?6, active = ?7,
                 counts_as_expense = ?8, counts_as_income = ?9, sort_order = ?10,
                 cost_behavior = ?11, spending_role = ?12, is_budgetable = ?13, updated_at = ?14
             WHERE id = ?1",
            rusqlite::params![
                payload.id,
                payload.name.trim(),
                payload.r#type,
                payload.parent_id,
                payload.monthly_budget,
                payload.description,
                payload.active as i64,
                counts_as_expense as i64,
                counts_as_income as i64,
                sort_order,
                cost_behavior,
                spending_role,
                is_budgetable as i64,
                now,
            ],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Category not found.".to_string());
    }
    if payload.parent_id.is_some() {
        crate::db::reassign_parent_category_transactions(conn).map_err(db_err)?;
    }
    get_category(conn, &payload.id)
}

/// Set a category's active flag (deactivate / reactivate).
#[tauri::command]
pub fn set_category_active(
    state: State<AppState>,
    id: String,
    active: bool,
) -> Result<Category, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_category_active_core(&conn, &id, active)
}

fn set_category_active_core(conn: &Connection, id: &str, active: bool) -> Result<Category, String> {
    let now = now_iso();
    let changed = conn
        .execute(
            "UPDATE categories SET active = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, active as i64, now],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Category not found.".to_string());
    }
    get_category(conn, id)
}

/// Delete a category. Per the category-system spec, a category that is **used
/// by transactions cannot be deleted** — it must be archived instead. An unused
/// category is removed: rules targeting it and its correction history are
/// deleted, and any sub-categories are promoted to top-level. The `Unknown`
/// fallback can never be deleted. Returns 0 (kept for the existing API shape).
#[tauri::command]
pub fn delete_category(state: State<AppState>, id: String) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_category_core(&mut conn, &id)
}

fn delete_category_core(conn: &mut Connection, id: &str) -> Result<usize, String> {
    let exists: bool = conn
        .query_row("SELECT 1 FROM categories WHERE id = ?1", [id], |_| Ok(true))
        .optional()
        .map_err(db_err)?
        .unwrap_or(false);
    if !exists {
        return Err("Category not found.".to_string());
    }

    let unknown_id: Option<String> = conn
        .query_row("SELECT id FROM categories WHERE name = 'Unknown' LIMIT 1", [], |r| r.get(0))
        .optional()
        .map_err(db_err)?;
    if unknown_id.as_deref() == Some(id) {
        return Err("The Unknown category can't be deleted — it's the fallback for uncategorized transactions.".to_string());
    }

    // Used categories must be archived, not deleted (so their history survives).
    let in_use: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM transactions WHERE category_id = ?1",
            [id],
            |r| r.get(0),
        )
        .map_err(db_err)?;
    if in_use > 0 {
        return Err(format!(
            "This category is used by {in_use} transaction{}. Archive it instead of deleting it.",
            if in_use == 1 { "" } else { "s" }
        ));
    }

    let tx = conn.transaction().map_err(db_err)?;

    // Clear stale predictions pointing at the (unused) category on other rows.
    tx.execute(
        "UPDATE transactions SET predicted_category_id = NULL WHERE predicted_category_id = ?1",
        [id],
    )
    .map_err(db_err)?;

    // Remove rules targeting it, promote sub-categories, and clean correction log.
    tx.execute("DELETE FROM categorization_rules WHERE category_id = ?1", [id])
        .map_err(db_err)?;
    tx.execute("UPDATE categories SET parent_id = NULL WHERE parent_id = ?1", [id])
        .map_err(db_err)?;
    tx.execute(
        "UPDATE category_corrections SET previous_category_id = NULL WHERE previous_category_id = ?1",
        [id],
    )
    .map_err(db_err)?;
    tx.execute("DELETE FROM category_corrections WHERE new_category_id = ?1", [id])
        .map_err(db_err)?;

    tx.execute("DELETE FROM categories WHERE id = ?1", [id])
        .map_err(db_err)?;

    tx.commit().map_err(db_err)?;
    Ok(0)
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

    fn cat_id(conn: &Connection, name: &str) -> String {
        conn.query_row("SELECT id FROM categories WHERE name = ?1", [name], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn deletes_unused_category() {
        let mut conn = fresh_db();
        let id = cat_id(&conn, "Gaming");
        let reassigned = delete_category_core(&mut conn, &id).unwrap();
        assert_eq!(reassigned, 0);
        let remaining: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories WHERE id = ?1", [&id], |r| r.get(0))
            .unwrap();
        assert_eq!(remaining, 0);
    }

    #[test]
    fn used_category_cannot_be_deleted_only_archived() {
        let mut conn = fresh_db();
        let id = cat_id(&conn, "Groceries");
        let tx_id = new_id();
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, is_user_confirmed, needs_review, created_at, updated_at)
             VALUES (?1, '2026-06-01', 'REWE', -10.0, 'expense', ?2, ?3, 1, 0, ?4, ?4)",
            rusqlite::params![tx_id, id, new_id(), now],
        )
        .unwrap();

        // Deletion is refused while the category is in use.
        let err = delete_category_core(&mut conn, &id).unwrap_err();
        assert!(err.to_lowercase().contains("archive"));

        // The category and its transaction are untouched.
        let still_there: i64 = conn
            .query_row("SELECT COUNT(*) FROM categories WHERE id = ?1", [&id], |r| r.get(0))
            .unwrap();
        assert_eq!(still_there, 1);
        let cat: String = conn
            .query_row("SELECT category_id FROM transactions WHERE id = ?1", [&tx_id], |r| r.get(0))
            .unwrap();
        assert_eq!(cat, id);
    }

    #[test]
    fn delete_removes_rules_targeting_the_category() {
        let mut conn = fresh_db();
        let id = cat_id(&conn, "Subscriptions");
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES (?1, 'NETFLIX', 'contains', ?2, 100, 1, NULL, ?3, ?3)",
            rusqlite::params![new_id(), id, now],
        )
        .unwrap();
        delete_category_core(&mut conn, &id).unwrap();
        let rules: i64 = conn
            .query_row("SELECT COUNT(*) FROM categorization_rules WHERE category_id = ?1", [&id], |r| r.get(0))
            .unwrap();
        assert_eq!(rules, 0);
    }

    #[test]
    fn accounting_flags_derive_from_type_and_reject_both() {
        assert_eq!(resolve_accounting_flags("income", None, None).unwrap(), (false, true));
        assert_eq!(resolve_accounting_flags("expense", None, None).unwrap(), (true, false));
        assert_eq!(resolve_accounting_flags("internal", None, None).unwrap(), (false, false));
        assert_eq!(resolve_accounting_flags("review", None, None).unwrap(), (false, false));
        // Explicit override is honored (e.g. one_time_expense under a review parent).
        assert_eq!(resolve_accounting_flags("review", Some(true), None).unwrap(), (true, false));
        // Both at once is rejected.
        assert!(resolve_accounting_flags("income", Some(true), Some(true)).is_err());
    }

    #[test]
    fn two_level_limit_rejects_grandchildren() {
        let conn = fresh_db();
        // food_groceries is top-level; groceries is its child.
        assert!(enforce_two_levels(&conn, Some("food_groceries")).is_ok());
        assert!(enforce_two_levels(&conn, Some("groceries")).is_err());
        // A category that already has children can't become a subcategory.
        assert!(ensure_not_a_parent(&conn, "food_groceries").is_err());
        assert!(ensure_not_a_parent(&conn, "groceries").is_ok());
    }
    #[test]
    fn cannot_delete_unknown_fallback() {
        let mut conn = fresh_db();
        let id = cat_id(&conn, "Unknown");
        let err = delete_category_core(&mut conn, &id).unwrap_err();
        assert!(err.contains("Unknown"));
    }

    fn new_cat(name: &str, ty: &str) -> NewCategory {
        NewCategory {
            name: name.into(),
            r#type: ty.into(),
            parent_id: None,
            monthly_budget: None,
            description: None,
            counts_as_expense: None,
            counts_as_income: None,
            sort_order: None,
            cost_behavior: None,
            spending_role: None,
            is_budgetable: None,
        }
    }

    #[test]
    fn create_category_validates_and_inserts() {
        let conn = fresh_db();
        let before = list_categories_core(&conn).unwrap().len();

        // Empty name and bad type are rejected.
        assert!(create_category_core(&conn, new_cat("  ", "expense")).is_err());
        assert!(create_category_core(&conn, new_cat("X", "bogus")).is_err());

        let created = create_category_core(&conn, new_cat(" Coffee ", "expense")).unwrap();
        assert_eq!(created.name, "Coffee"); // trimmed
        assert!(created.counts_as_expense);
        assert!(!created.counts_as_income);
        assert!(created.is_budgetable);

        let after = list_categories_core(&conn).unwrap().len();
        assert_eq!(after, before + 1);

        // Duplicate name maps to the friendly UNIQUE error.
        let dup = create_category_core(&conn, new_cat("Coffee", "expense")).unwrap_err();
        assert!(dup.to_lowercase().contains("already exists"));
    }

    #[test]
    fn create_category_enforces_two_levels() {
        let conn = fresh_db();
        // "groceries" is itself a subcategory, so it can't be a parent.
        let mut payload = new_cat("Deep", "expense");
        payload.parent_id = Some("groceries".into());
        assert!(create_category_core(&conn, payload).is_err());
    }

    #[test]
    fn update_category_changes_fields_and_rejects_self_parent() {
        let conn = fresh_db();
        let id = cat_id(&conn, "Gaming");

        let payload = CategoryUpdate {
            id: id.clone(),
            name: "Video Games".into(),
            r#type: "expense".into(),
            parent_id: None,
            monthly_budget: Some(40.0),
            description: Some("fun".into()),
            active: true,
            counts_as_expense: None,
            counts_as_income: None,
            sort_order: Some(5),
            cost_behavior: None,
            spending_role: None,
            is_budgetable: None,
        };
        let updated = update_category_core(&conn, payload).unwrap();
        assert_eq!(updated.name, "Video Games");
        assert_eq!(updated.monthly_budget, Some(40.0));
        assert_eq!(updated.sort_order, 5);

        // Self-parent is rejected.
        let mut self_parent = CategoryUpdate {
            id: id.clone(),
            name: "Video Games".into(),
            r#type: "expense".into(),
            parent_id: Some(id.clone()),
            monthly_budget: None,
            description: None,
            active: true,
            counts_as_expense: None,
            counts_as_income: None,
            sort_order: None,
            cost_behavior: None,
            spending_role: None,
            is_budgetable: None,
        };
        assert!(update_category_core(&conn, self_parent.clone()).is_err());

        // Updating a missing row errors.
        self_parent.id = "ghost".into();
        self_parent.parent_id = None;
        assert!(update_category_core(&conn, self_parent).is_err());
    }

    #[test]
    fn set_active_toggles_and_reports_missing() {
        let conn = fresh_db();
        let id = cat_id(&conn, "Gaming");
        let off = set_category_active_core(&conn, &id, false).unwrap();
        assert!(!off.active);
        let on = set_category_active_core(&conn, &id, true).unwrap();
        assert!(on.active);
        assert!(set_category_active_core(&conn, "ghost", true).is_err());
    }
}
