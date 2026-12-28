//! Categorization-rule commands exposed to the React frontend.

use crate::db::{db_err, new_id, now_iso};
use crate::models::{NewRule, Rule, RuleUpdate};
use crate::AppState;
use rusqlite::{Connection, Row};
use tauri::State;

// ---------------------------------------------------------------------------
// Categorization rules
// ---------------------------------------------------------------------------

/// Valid rule match types.
const VALID_MATCH_TYPES: &[&str] = &["contains", "starts_with", "exact", "regex"];

fn validate_match_type(mt: &str) -> Result<(), String> {
    if VALID_MATCH_TYPES.contains(&mt) {
        Ok(())
    } else {
        Err(format!(
            "Invalid match type '{}'. Must be one of: contains, starts_with, exact, regex.",
            mt
        ))
    }
}

/// Validate a rule's pattern: must be non-empty, and (for regex rules) must
/// compile as a valid regular expression.
fn validate_pattern(pattern: &str, match_type: &str) -> Result<(), String> {
    if pattern.trim().is_empty() {
        return Err("Rule pattern cannot be empty.".to_string());
    }
    if match_type == "regex" {
        regex::Regex::new(pattern)
            .map_err(|e| format!("Invalid regular expression: {}", e))?;
    }
    Ok(())
}

/// Ensure a category exists, returning a friendly error if not.
fn ensure_category_exists(conn: &Connection, category_id: &str) -> Result<(), String> {
    let exists: bool = conn
        .query_row(
            "SELECT 1 FROM categories WHERE id = ?1",
            [category_id],
            |_| Ok(true),
        )
        .unwrap_or(false);
    if exists {
        Ok(())
    } else {
        Err("The selected target category does not exist.".to_string())
    }
}

/// Reject parent categories as a rule target (only subcategories are assignable).
fn ensure_not_parent_target(conn: &Connection, category_id: &str) -> Result<(), String> {
    if crate::db::category_has_children(conn, category_id).map_err(db_err)? {
        Err("Rules can't target a parent category — choose a subcategory.".to_string())
    } else {
        Ok(())
    }
}

/// Map a SQLite row (rules joined with categories) to a Rule.
fn row_to_rule(row: &Row) -> rusqlite::Result<Rule> {
    Ok(Rule {
        id: row.get("id")?,
        pattern: row.get("pattern")?,
        match_type: row.get("match_type")?,
        category_id: row.get("category_id")?,
        category_name: row.get("category_name")?,
        priority: row.get("priority")?,
        active: row.get::<_, i64>("active")? != 0,
        note: row.get("note")?,
        confidence: row.get("confidence")?,
        source: row.get("source")?,
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
        tags: Vec::new(),
    })
}

const RULE_SELECT: &str = "SELECT r.id, r.pattern, r.match_type, r.category_id,
        c.name AS category_name, r.priority, r.active, r.note, r.confidence, r.source,
        r.created_at, r.updated_at
     FROM categorization_rules r
     LEFT JOIN categories c ON c.id = r.category_id";

fn get_rule(conn: &Connection, id: &str) -> Result<Rule, String> {
    let mut r = conn
        .query_row(&format!("{RULE_SELECT} WHERE r.id = ?1"), [id], row_to_rule)
        .map_err(db_err)?;
    r.tags = crate::tags::rule_tag_names(conn, &r.id)?;
    Ok(r)
}

/// List all rules, highest priority first (higher priority wins when multiple
/// rules match), then most recently created.
#[tauri::command]
pub fn list_rules(state: State<AppState>) -> Result<Vec<Rule>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_rules_core(&conn)
}

fn list_rules_core(conn: &Connection) -> Result<Vec<Rule>, String> {
    // Newest first by default so a just-created rule is at the top; the table
    // is still re-sortable by any column in the UI.
    let mut stmt = conn
        .prepare(&format!(
            "{RULE_SELECT} ORDER BY r.created_at DESC, r.priority DESC"
        ))
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], row_to_rule)
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    let mut rows = rows;
    for r in rows.iter_mut() {
        r.tags = crate::tags::rule_tag_names(conn, &r.id)?;
    }
    Ok(rows)
}

/// Create a new categorization rule.
#[tauri::command]
pub fn create_rule(state: State<AppState>, payload: NewRule) -> Result<Rule, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    create_rule_core(&conn, payload)
}

pub(crate) fn create_rule_core(conn: &Connection, payload: NewRule) -> Result<Rule, String> {
    validate_match_type(&payload.match_type)?;
    validate_pattern(&payload.pattern, &payload.match_type)?;

    ensure_category_exists(conn, &payload.category_id)?;
    ensure_not_parent_target(conn, &payload.category_id)?;

    let id = new_id();
    let now = now_iso();
    conn.execute(
        "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?7, ?7)",
        rusqlite::params![
            id,
            payload.pattern.trim(),
            payload.match_type,
            payload.category_id,
            payload.priority,
            payload.note,
            now,
        ],
    )
    .map_err(db_err)?;
    crate::tags::set_rule_tags_core(conn, &id, &payload.tags)?;
    get_rule(conn, &id)
}

/// Update an existing rule.
#[tauri::command]
pub fn update_rule(state: State<AppState>, payload: RuleUpdate) -> Result<Rule, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    update_rule_core(&conn, payload)
}

fn update_rule_core(conn: &Connection, payload: RuleUpdate) -> Result<Rule, String> {
    validate_match_type(&payload.match_type)?;
    validate_pattern(&payload.pattern, &payload.match_type)?;

    ensure_category_exists(conn, &payload.category_id)?;
    ensure_not_parent_target(conn, &payload.category_id)?;

    let now = now_iso();
    let changed = conn
        .execute(
            "UPDATE categorization_rules
             SET pattern = ?2, match_type = ?3, category_id = ?4, priority = ?5, active = ?6, note = ?7, updated_at = ?8
             WHERE id = ?1",
            rusqlite::params![
                payload.id,
                payload.pattern.trim(),
                payload.match_type,
                payload.category_id,
                payload.priority,
                payload.active as i64,
                payload.note,
                now,
            ],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Rule not found.".to_string());
    }
    crate::tags::set_rule_tags_core(conn, &payload.id, &payload.tags)?;
    get_rule(conn, &payload.id)
}

/// Enable or disable a rule.
#[tauri::command]
pub fn set_rule_active(
    state: State<AppState>,
    id: String,
    active: bool,
) -> Result<Rule, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_rule_active_core(&conn, &id, active)
}

fn set_rule_active_core(conn: &Connection, id: &str, active: bool) -> Result<Rule, String> {
    let now = now_iso();
    let changed = conn
        .execute(
            "UPDATE categorization_rules SET active = ?2, updated_at = ?3 WHERE id = ?1",
            rusqlite::params![id, active as i64, now],
        )
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Rule not found.".to_string());
    }
    get_rule(conn, id)
}

/// Permanently delete a categorization rule. Existing transactions keep their
/// assigned categories (rules only act at apply time); any correction-log entry
/// that created this learned rule has its link cleared.
#[tauri::command]
pub fn delete_rule(state: State<AppState>, id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_rule_core(&conn, &id)
}

fn delete_rule_core(conn: &Connection, id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE category_corrections SET created_learned_rule_id = NULL WHERE created_learned_rule_id = ?1",
        [id],
    )
    .map_err(db_err)?;
    let changed = conn
        .execute("DELETE FROM categorization_rules WHERE id = ?1", [id])
        .map_err(db_err)?;
    if changed == 0 {
        return Err("Rule not found.".to_string());
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::OptionalExtension;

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
    fn deletes_rule_and_clears_correction_link() {
        let conn = fresh_db();
        let cat = cat_id(&conn, "Groceries");
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES ('r1', 'REWE', 'contains', ?1, 100, 1, NULL, ?2, ?2)",
            rusqlite::params![cat, now],
        )
        .unwrap();
        // A correction that points at this learned rule.
        let tx = new_id();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, source_row_hash, created_at, updated_at)
             VALUES (?1, '2026-06-01', 'REWE', -10.0, 'expense', ?2, ?3, ?4, ?4)",
            rusqlite::params![tx, cat, new_id(), now],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO category_corrections (id, transaction_id, previous_category_id, new_category_id, previous_prediction_source, created_learned_rule_id, created_at)
             VALUES (?1, ?2, NULL, ?3, 'unknown', 'r1', ?4)",
            rusqlite::params![new_id(), tx, cat, now],
        )
        .unwrap();

        delete_rule_core(&conn, "r1").unwrap();

        let rules: i64 = conn
            .query_row("SELECT COUNT(*) FROM categorization_rules WHERE id = 'r1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rules, 0);
        let dangling: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM category_corrections WHERE created_learned_rule_id = 'r1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(dangling, 0);
        // Missing rule errors.
        assert!(delete_rule_core(&conn, "nope").is_err());
    }

    fn leaf_cat(conn: &Connection) -> String {
        conn.query_row(
            "SELECT c.id FROM categories c
             WHERE c.active = 1 AND c.name != 'Unknown'
               AND NOT EXISTS (SELECT 1 FROM categories ch WHERE ch.parent_id = c.id)
             LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap()
    }

    fn parent_cat(conn: &Connection) -> Option<String> {
        conn.query_row(
            "SELECT c.id FROM categories c
             WHERE EXISTS (SELECT 1 FROM categories ch WHERE ch.parent_id = c.id)
             LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .unwrap()
    }

    #[test]
    fn create_validates_match_type_and_pattern() {
        let conn = fresh_db();
        let cat = leaf_cat(&conn);

        let bad_type = create_rule_core(
            &conn,
            NewRule {
                pattern: "REWE".into(),
                match_type: "bogus".into(),
                category_id: cat.clone(),
                priority: 100,
                note: None,
                tags: vec![],
            },
        );
        assert!(bad_type.is_err());

        let empty = create_rule_core(
            &conn,
            NewRule {
                pattern: "   ".into(),
                match_type: "contains".into(),
                category_id: cat.clone(),
                priority: 100,
                note: None,
                tags: vec![],
            },
        );
        assert!(empty.is_err());

        let bad_regex = create_rule_core(
            &conn,
            NewRule {
                pattern: "([".into(),
                match_type: "regex".into(),
                category_id: cat.clone(),
                priority: 100,
                note: None,
                tags: vec![],
            },
        );
        assert!(bad_regex.is_err());

        let missing_cat = create_rule_core(
            &conn,
            NewRule {
                pattern: "REWE".into(),
                match_type: "contains".into(),
                category_id: "nope".into(),
                priority: 100,
                note: None,
                tags: vec![],
            },
        );
        assert!(missing_cat.is_err());

        if let Some(parent) = parent_cat(&conn) {
            let parent_target = create_rule_core(
                &conn,
                NewRule {
                    pattern: "REWE".into(),
                    match_type: "contains".into(),
                    category_id: parent,
                    priority: 100,
                    note: None,
                    tags: vec![],
                },
            );
            assert!(parent_target.is_err());
        }
    }

    #[test]
    fn create_update_toggle_and_list() {
        let conn = fresh_db();
        let cat = leaf_cat(&conn);

        let rule = create_rule_core(
            &conn,
            NewRule {
                pattern: " REWE ".into(),
                match_type: "contains".into(),
                category_id: cat.clone(),
                priority: 50,
                note: Some("groceries".into()),
                tags: vec![],
            },
        )
        .unwrap();
        assert_eq!(rule.pattern, "REWE"); // trimmed
        assert!(rule.active);

        let listed = list_rules_core(&conn).unwrap();
        assert_eq!(listed.len(), 1);

        let updated = update_rule_core(
            &conn,
            RuleUpdate {
                id: rule.id.clone(),
                pattern: "ALDI".into(),
                match_type: "starts_with".into(),
                category_id: cat.clone(),
                priority: 80,
                active: true,
                note: None,
                tags: vec![],
            },
        )
        .unwrap();
        assert_eq!(updated.pattern, "ALDI");
        assert_eq!(updated.match_type, "starts_with");
        assert_eq!(updated.priority, 80);

        let toggled = set_rule_active_core(&conn, &rule.id, false).unwrap();
        assert!(!toggled.active);

        // Updating/toggling a missing rule errors.
        assert!(set_rule_active_core(&conn, "ghost", true).is_err());
        assert!(update_rule_core(
            &conn,
            RuleUpdate {
                id: "ghost".into(),
                pattern: "X".into(),
                match_type: "contains".into(),
                category_id: cat,
                priority: 1,
                active: true,
                note: None,
                tags: vec![],
            },
        )
        .is_err());
    }
}
