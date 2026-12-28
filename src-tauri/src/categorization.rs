//! Categorization engine — Phase 5, extended for the hybrid pipeline in
//! Phase 11.
//!
//! Applies user-defined rules to a transaction description. Matching order
//! (per the spec's "Categorization Logic"):
//!   1. ignore-target rules (rules pointing at an `ignore`-type category)
//!   2. exact match
//!   3. starts-with
//!   4. contains
//!   5. regex
//! Within each group, higher priority wins (ties broken by earliest created).
//! Unmatched transactions fall back to the `Unknown` category and are flagged
//! `needs_review`. Each prediction records its source (`rule` / `unknown`) and
//! a confidence score; predictions below [`RULE_CONFIDENCE_THRESHOLD`] are sent
//! to review. User-confirmed transactions are never overwritten by re-applies.

use crate::db::now_iso;
use crate::AppState;
use regex::RegexBuilder;
use rusqlite::{Connection, OptionalExtension};
use tauri::State;

use crate::db::db_err;

/// Predictions at or above this confidence are auto-assigned; below it, the
/// transaction is flagged for review (spec §32.6).
pub const RULE_CONFIDENCE_THRESHOLD: f64 = 0.75;

/// Stable id of the credit-card settlement category. Settlements are always sent
/// to review so credit-card spending is never silently hidden as an internal
/// movement (planning guardrail §28): the user confirms it only when the card's
/// own transactions have been imported.
pub const CREDIT_CARD_PAYMENT_ID: &str = "credit_card_payment";

/// Collapse whitespace; the lowercased form is used for case-insensitive
/// exact/starts-with/contains matching.
fn normalize(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Normalized form stored as `normalized_description`: lowercased, whitespace
/// collapsed. Deliberately conservative — the spec warns against over-
/// normalizing bank text (section 13).
pub fn normalize_text(s: &str) -> String {
    normalize(s).to_lowercase()
}

struct CompiledRule {
    rule_id: String,
    category_id: String,
    is_ignore: bool,
    match_type: String,
    priority: i64,
    created_at: String,
    confidence: f64,
    /// Trimmed + lowercased pattern, for non-regex matching.
    pattern_lower: String,
    /// Compiled (case-insensitive) regex, for regex rules.
    regex: Option<regex::Regex>,
}

pub struct CategoryMatch {
    /// The winning rule (used to look up the tags it assigns).
    pub rule_id: String,
    pub category_id: String,
    pub ignored: bool,
    pub confidence: f64,
}

/// The full outcome of running the rule pipeline over one description: what to
/// assign, what was predicted, the source, confidence, and whether it needs
/// review. Produced by [`Ruleset::predict`].
pub struct Prediction {
    /// Category to apply now (the Unknown category when no rule matched).
    pub assigned_category_id: Option<String>,
    /// The predicted category (None when unknown).
    pub predicted_category_id: Option<String>,
    /// "rule" or "unknown" (learned_rule / ml_model arrive in later phases).
    pub source: &'static str,
    pub confidence: f64,
    pub needs_review: bool,
    pub ignored: bool,
}

pub struct Ruleset {
    rules: Vec<CompiledRule>,
    pub unknown_category_id: Option<String>,
}

impl Ruleset {
    /// Find the best matching rule for a description, if any.
    pub fn categorize(&self, description: &str) -> Option<CategoryMatch> {
        let norm = normalize(description);
        let norm_lower = norm.to_lowercase();

        let mut best: Option<(&CompiledRule, (u8, i64, &str))> = None;
        for r in &self.rules {
            let matched = match r.match_type.as_str() {
                "exact" => norm_lower == r.pattern_lower,
                "starts_with" => norm_lower.starts_with(&r.pattern_lower),
                "contains" => norm_lower.contains(&r.pattern_lower),
                "regex" => r.regex.as_ref().is_some_and(|re| re.is_match(&norm)),
                _ => false,
            };
            if !matched {
                continue;
            }
            let group = if r.is_ignore {
                0u8
            } else {
                match r.match_type.as_str() {
                    "exact" => 1,
                    "starts_with" => 2,
                    "contains" => 3,
                    "regex" => 4,
                    _ => 5,
                }
            };
            // Lower group is better; higher priority is better (negate); earlier
            // created_at is better.
            let key = (group, -r.priority, r.created_at.as_str());
            if best.as_ref().is_none_or(|(_, bk)| key < *bk) {
                best = Some((r, key));
            }
        }

        best.map(|(r, _)| CategoryMatch {
            rule_id: r.rule_id.clone(),
            category_id: r.category_id.clone(),
            ignored: r.is_ignore,
            confidence: r.confidence,
        })
    }

    /// Run the full rule pipeline and produce a [`Prediction`] with assignment,
    /// source, confidence, and review flag. Unmatched descriptions fall back to
    /// the Unknown category and are flagged for review.
    pub fn predict(&self, description: &str) -> Prediction {
        match self.categorize(description) {
            Some(m) => {
                // Credit-card settlements always go to review (never silently
                // hidden as internal) — see CREDIT_CARD_PAYMENT_ID.
                let is_cc_settlement = m.category_id == CREDIT_CARD_PAYMENT_ID;
                Prediction {
                    needs_review: is_cc_settlement || m.confidence < RULE_CONFIDENCE_THRESHOLD,
                    assigned_category_id: Some(m.category_id.clone()),
                    predicted_category_id: Some(m.category_id),
                    source: "rule",
                    confidence: m.confidence,
                    ignored: m.ignored,
                }
            }
            None => Prediction {
                assigned_category_id: self.unknown_category_id.clone(),
                predicted_category_id: None,
                source: "unknown",
                confidence: 0.0,
                needs_review: true,
                ignored: false,
            },
        }
    }
}

/// Load all active rules (with their target category's type) and compile them.
pub fn load_ruleset(conn: &Connection) -> Result<Ruleset, String> {
    let unknown_category_id: Option<String> = conn
        .query_row(
            "SELECT id FROM categories WHERE name = 'Unknown' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?;

    // Skip rules whose target is now a *parent* category. Parent categories are
    // organizational-only and not assignable (`reassign_parent_category_transactions`
    // wipes any transaction that lands on one), so a rule pointing at a parent is
    // invalid — honoring it would assign a category that the next startup undoes,
    // causing a flip-flop. Such rules can exist if a category gained children after
    // the rule was created (e.g. a legacy learned rule from before parent targets
    // were forbidden). Leaving them inert is safe; the user can delete them.
    let mut stmt = conn
        .prepare(
            "SELECT r.category_id, c.type, r.match_type, r.priority, r.created_at, r.pattern, r.confidence, r.id
             FROM categorization_rules r
             JOIN categories c ON c.id = r.category_id
             WHERE r.active = 1
               AND NOT EXISTS (SELECT 1 FROM categories ch WHERE ch.parent_id = r.category_id)",
        )
        .map_err(db_err)?;

    let raw = stmt
        .query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?, // category_id
                row.get::<_, String>(1)?, // category type
                row.get::<_, String>(2)?, // match_type
                row.get::<_, i64>(3)?,    // priority
                row.get::<_, String>(4)?, // created_at
                row.get::<_, String>(5)?, // pattern
                row.get::<_, f64>(6)?,    // confidence
                row.get::<_, String>(7)?, // rule id
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;

    let rules = raw
        .into_iter()
        .map(
            |(category_id, ctype, match_type, priority, created_at, pattern, confidence, rule_id)| {
                let regex = if match_type == "regex" {
                    RegexBuilder::new(&pattern)
                        .case_insensitive(true)
                        .build()
                        .ok()
                } else {
                    None
                };
                CompiledRule {
                    rule_id,
                    category_id,
                    is_ignore: ctype == "ignore",
                    match_type,
                    priority,
                    created_at,
                    confidence,
                    pattern_lower: pattern.trim().to_lowercase(),
                    regex,
                }
            },
        )
        .collect();

    Ok(Ruleset {
        rules,
        unknown_category_id,
    })
}

/// Apply the ML fallback to a rule prediction in place: when the rules found
/// nothing and a model is supplied, accept the classifier's suggestion if it is
/// confident enough (≥ threshold). Rules and user decisions always win — this
/// only ever upgrades an `unknown` prediction (spec §33.6).
pub fn apply_ml_fallback(
    prediction: &mut Prediction,
    description: &str,
    amount: f64,
    ml: Option<(&crate::ml::MlModel, f64)>,
) {
    if prediction.source != "unknown" {
        return;
    }
    if let Some((model, threshold)) = ml {
        let normalized = normalize_text(description);
        if let Some((cat, conf)) = crate::ml::ml_fallback(model, &normalized, amount, threshold) {
            let is_cc_settlement = cat == CREDIT_CARD_PAYMENT_ID;
            prediction.assigned_category_id = Some(cat.clone());
            prediction.predicted_category_id = Some(cat);
            prediction.source = "ml_model";
            prediction.confidence = conf;
            prediction.needs_review = is_cc_settlement;
        }
    }
}

/// Read the cached ML model + threshold from state when the classifier is
/// enabled; otherwise `None`. Locks `db` then `ml` (the standard order).
fn ml_context<'a>(
    conn: &Connection,
    model: &'a Option<crate::ml::MlModel>,
) -> Option<(&'a crate::ml::MlModel, f64)> {
    if crate::ml::ml_enabled(conn) {
        model.as_ref().map(|m| (m, crate::ml::ml_threshold(conn)))
    } else {
        None
    }
}

/// Apply rules (then the ML fallback, when enabled) to transactions that are
/// currently uncategorized. Manual/user-confirmed categorizations are left
/// untouched. Returns the number moved to a specific category.
#[tauri::command]
pub fn apply_rules_to_uncategorized(state: State<AppState>) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    let ml = ml_context(&conn, &model);
    reapply_uncategorized(&mut conn, ml)
}

fn reapply_uncategorized(
    conn: &mut Connection,
    ml: Option<(&crate::ml::MlModel, f64)>,
) -> Result<usize, String> {
    let db_tx = conn.transaction().map_err(db_err)?;
    let ruleset = load_ruleset(&db_tx)?;
    let unknown = ruleset.unknown_category_id.clone();

    // (id, description, amount) for uncategorized rows the user hasn't confirmed.
    let ct = cat_text(&db_tx);
    let mut sel = db_tx
        .prepare(&format!(
            "SELECT t.id, {ct} AS cat_text, t.amount FROM transactions t
             WHERE (t.category_id IS NULL OR t.category_id = ?1) AND t.is_user_confirmed = 0"
        ))
        .map_err(db_err)?;
    let targets = sel
        .query_map([&unknown], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<(String, String, f64)>>>()
        .map_err(db_err)?;
    drop(sel);

    let now = now_iso();
    let mut changed = 0usize;
    let mut upd = db_tx.prepare(PREDICTION_UPDATE).map_err(db_err)?;
    for (id, description, amount) in targets {
        let mut p = ruleset.predict(&description);
        apply_ml_fallback(&mut p, &description, amount, ml);
        upd.execute(rusqlite::params![
            id,
            p.assigned_category_id,
            p.predicted_category_id,
            p.source,
            p.confidence,
            p.needs_review as i64,
            normalize_text(&description),
            p.ignored as i64,
            now,
        ])
        .map_err(db_err)?;
        // Only count promotions out of Unknown/NULL into a real category.
        if p.predicted_category_id.is_some() {
            changed += 1;
        }
    }
    drop(upd);
    crate::tags::sync_rule_tags(&db_tx, None)?;
    db_tx.commit().map_err(db_err)?;
    Ok(changed)
}

/// Text used to categorize a transaction when the "enriched" description source
/// is selected, in priority order (PayPal matching-rules update §12): PayPal
/// article name → merchant → extracted bank merchant → original bank text → raw
/// description. `enriched_description` stays in the chain as a fallback for rows
/// enriched before the split columns existed.
const CAT_TEXT_ENRICHED: &str =
    "COALESCE(NULLIF(t.paypal_article_name, ''), NULLIF(t.merchant_name, ''), NULLIF(t.enriched_description, ''), NULLIF(t.extracted_bank_merchant, ''), NULLIF(t.original_description, ''), t.description)";

/// Text used to categorize when the "original" description source is selected:
/// always the untouched bank Verwendungszweck, ignoring PayPal enrichment.
const CAT_TEXT_ORIGINAL: &str = "COALESCE(NULLIF(t.original_description, ''), t.description)";

/// Pick the categorization text expression for the user's chosen description
/// source (Settings → Description source). Defaults to "enriched".
pub(crate) fn cat_text(conn: &Connection) -> &'static str {
    let source: String = conn
        .query_row("SELECT value FROM settings WHERE key = 'descriptionSource'", [], |r| r.get(0))
        .optional()
        .ok()
        .flatten()
        .unwrap_or_default();
    if source == "original" {
        CAT_TEXT_ORIGINAL
    } else {
        CAT_TEXT_ENRICHED
    }
}

/// Shared UPDATE that writes a [`Prediction`] onto a transaction. Never clears a
/// manually-set `ignored` flag (uses `MAX`).
const PREDICTION_UPDATE: &str = "UPDATE transactions SET
        category_id = ?2,
        predicted_category_id = ?3,
        prediction_source = ?4,
        prediction_confidence = ?5,
        needs_review = ?6,
        normalized_description = ?7,
        ignored = MAX(ignored, ?8),
        updated_at = ?9
     WHERE id = ?1";

/// Reapply rules to all non-user-confirmed transactions, overwriting their
/// category assignments. Unmatched transactions are set to `Unknown` and
/// flagged for review. User-confirmed transactions are left untouched, and a
/// manually-set `ignored` flag is never cleared. Returns the number of
/// transactions whose category changed.
#[tauri::command]
pub fn apply_rules_to_all(state: State<AppState>) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    let ml = ml_context(&conn, &model);
    reapply_all(&mut conn, ml)
}

fn reapply_all(
    conn: &mut Connection,
    ml: Option<(&crate::ml::MlModel, f64)>,
) -> Result<usize, String> {
    let db_tx = conn.transaction().map_err(db_err)?;
    let ruleset = load_ruleset(&db_tx)?;

    // Re-categorize everything except transactions the user has confirmed —
    // manual decisions override rules (spec §32.1).
    let ct = cat_text(&db_tx);
    let mut sel = db_tx
        .prepare(&format!(
            "SELECT t.id, {ct} AS cat_text, t.amount, t.category_id FROM transactions t WHERE t.is_user_confirmed = 0"
        ))
        .map_err(db_err)?;
    let targets = sel
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
                r.get::<_, Option<String>>(3)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<(String, String, f64, Option<String>)>>>()
        .map_err(db_err)?;
    drop(sel);

    let now = now_iso();
    let mut changed = 0usize;
    let mut upd = db_tx.prepare(PREDICTION_UPDATE).map_err(db_err)?;
    for (id, description, amount, current) in targets {
        let mut p = ruleset.predict(&description);
        apply_ml_fallback(&mut p, &description, amount, ml);
        if p.assigned_category_id != current {
            changed += 1;
        }
        upd.execute(rusqlite::params![
            id,
            p.assigned_category_id,
            p.predicted_category_id,
            p.source,
            p.confidence,
            p.needs_review as i64,
            normalize_text(&description),
            p.ignored as i64,
            now,
        ])
        .map_err(db_err)?;
    }
    drop(upd);
    crate::tags::sync_rule_tags(&db_tx, None)?;
    db_tx.commit().map_err(db_err)?;
    Ok(changed)
}

/// Summary of a Review-screen "Reapply rules" run.
#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReapplySummary {
    /// Transactions the pipeline was rerun on.
    pub reapplied: usize,
    /// Of those, how many ended up categorized (no longer needing review).
    pub categorized: usize,
    /// Of those, how many still need review.
    pub still_need_review: usize,
}

/// Rerun the categorization pipeline (static + learned rules, then the ML
/// fallback when enabled) for every transaction currently flagged for review or
/// still `unknown`, without touching user-confirmed rows. Returns a summary.
#[tauri::command]
pub fn reapply_rules_to_review(state: State<AppState>) -> Result<ReapplySummary, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    let ml = ml_context(&conn, &model);
    reapply_review(&mut conn, ml)
}

fn reapply_review(
    conn: &mut Connection,
    ml: Option<(&crate::ml::MlModel, f64)>,
) -> Result<ReapplySummary, String> {
    let db_tx = conn.transaction().map_err(db_err)?;
    let ruleset = load_ruleset(&db_tx)?;

    // Everything still needing review or unknown, that the user hasn't confirmed
    // and hasn't ignored.
    let ct = cat_text(&db_tx);
    let mut sel = db_tx
        .prepare(&format!(
            "SELECT t.id, {ct} AS cat_text, t.amount FROM transactions t
             WHERE t.is_user_confirmed = 0 AND t.ignored = 0
               AND (t.needs_review = 1 OR t.prediction_source = 'unknown')"
        ))
        .map_err(db_err)?;
    let targets = sel
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, f64>(2)?,
            ))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<(String, String, f64)>>>()
        .map_err(db_err)?;
    drop(sel);

    let now = now_iso();
    let mut reapplied = 0usize;
    let mut still_need_review = 0usize;
    let mut upd = db_tx.prepare(PREDICTION_UPDATE).map_err(db_err)?;
    for (id, description, amount) in targets {
        let mut p = ruleset.predict(&description);
        apply_ml_fallback(&mut p, &description, amount, ml);
        upd.execute(rusqlite::params![
            id,
            p.assigned_category_id,
            p.predicted_category_id,
            p.source,
            p.confidence,
            p.needs_review as i64,
            normalize_text(&description),
            p.ignored as i64,
            now,
        ])
        .map_err(db_err)?;
        reapplied += 1;
        if p.needs_review {
            still_need_review += 1;
        }
    }
    drop(upd);
    crate::tags::sync_rule_tags(&db_tx, None)?;
    db_tx.commit().map_err(db_err)?;
    Ok(ReapplySummary {
        reapplied,
        categorized: reapplied - still_need_review,
        still_need_review,
    })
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

    fn cat_id(conn: &Connection, name: &str) -> String {
        conn.query_row("SELECT id FROM categories WHERE name = ?1", [name], |r| {
            r.get(0)
        })
        .unwrap()
    }

    fn add_rule(conn: &Connection, pattern: &str, mt: &str, cat: &str, priority: i64) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 1, NULL, ?6, ?6)",
            rusqlite::params![crate::db::new_id(), pattern, mt, cat_id(conn, cat), priority, now],
        )
        .unwrap();
    }

    #[test]
    fn cat_text_respects_description_source_setting() {
        let conn = fresh_db();
        // Default → enriched chain (article/merchant first).
        assert!(cat_text(&conn).contains("paypal_article_name"));
        conn.execute(
            "INSERT INTO settings (key, value) VALUES ('descriptionSource', 'original')
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [],
        )
        .unwrap();
        let ct = cat_text(&conn);
        assert!(ct.contains("original_description"));
        assert!(!ct.contains("paypal_article_name"));
    }

    #[test]
    fn contains_rule_matches_case_insensitively() {
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        let rs = load_ruleset(&conn).unwrap();
        let m = rs.categorize("rewe sagt danke 123456").unwrap();
        assert_eq!(m.category_id, cat_id(&conn, "Groceries"));
        assert!(!m.ignored);
    }

    #[test]
    fn exact_beats_contains_regardless_of_priority() {
        let conn = fresh_db();
        // Targets must be leaf categories — parent-targeted rules are skipped.
        add_rule(&conn, "NETFLIX", "contains", "Online Shopping", 999);
        add_rule(&conn, "NETFLIX", "exact", "Subscriptions", 1);
        let rs = load_ruleset(&conn).unwrap();
        let m = rs.categorize("NETFLIX").unwrap();
        assert_eq!(m.category_id, cat_id(&conn, "Subscriptions"));
    }

    #[test]
    fn higher_priority_wins_within_group() {
        let conn = fresh_db();
        add_rule(&conn, "AMZ", "contains", "Online Shopping", 100);
        add_rule(&conn, "AMZ", "contains", "Gaming", 200);
        let rs = load_ruleset(&conn).unwrap();
        let m = rs.categorize("amz mktp de").unwrap();
        assert_eq!(m.category_id, cat_id(&conn, "Gaming"));
    }

    #[test]
    fn rule_targeting_a_parent_category_is_ignored() {
        // Regression: a legacy learned rule can point at a category that later
        // became a parent (e.g. AMZN -> Shopping). Parent categories are not
        // assignable; honoring such a rule assigns a category that the next
        // startup wipes back to Unknown (flip-flop). The engine must skip it and
        // fall through to a valid leaf rule.
        let conn = fresh_db();
        assert!(crate::db::category_has_children(&conn, "shopping").unwrap());
        add_rule(&conn, "AMZN", "contains", "Shopping", 200); // parent → must be skipped
        add_rule(&conn, "AMZN Mktp", "contains", "Online Shopping", 100); // leaf → wins
        let rs = load_ruleset(&conn).unwrap();
        let m = rs.categorize("304 AMZN Mktp DE 7xyz").unwrap();
        assert_eq!(m.category_id, cat_id(&conn, "Online Shopping"));

        // With only the parent-targeted rule present, nothing matches at all.
        let conn2 = fresh_db();
        add_rule(&conn2, "AMZN", "contains", "Shopping", 200);
        let rs2 = load_ruleset(&conn2).unwrap();
        assert!(rs2.categorize("AMZN Mktp DE").is_none());
    }

    #[test]
    fn ignore_target_rule_wins_and_sets_flag() {
        let conn = fresh_db();
        // The spec seed has no ignore-type category; create one to exercise the
        // ignore-target rule behavior, which is still supported for such rules.
        let now = now_iso();
        conn.execute(
            "INSERT INTO categories (id, name, type, parent_id, monthly_budget, description, active, created_at, updated_at)
             VALUES (?1, 'Ignored', 'ignore', NULL, NULL, NULL, 1, ?2, ?2)",
            rusqlite::params![crate::db::new_id(), now],
        )
        .unwrap();
        add_rule(&conn, "INTERNAL TRANSFER", "exact", "Subscriptions", 999);
        add_rule(&conn, "INTERNAL", "contains", "Ignored", 1);
        let rs = load_ruleset(&conn).unwrap();
        let m = rs.categorize("internal transfer").unwrap();
        assert_eq!(m.category_id, cat_id(&conn, "Ignored"));
        assert!(m.ignored);
    }

    #[test]
    fn regex_rule_matches() {
        let conn = fresh_db();
        add_rule(&conn, r"^spotify", "regex", "Subscriptions", 100);
        let rs = load_ruleset(&conn).unwrap();
        assert!(rs.categorize("SPOTIFY AB").is_some());
        assert!(rs.categorize("not spotify").is_none());
    }

    #[test]
    fn no_match_returns_none() {
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        let rs = load_ruleset(&conn).unwrap();
        assert!(rs.categorize("ALDI SUED").is_none());
        assert!(rs.unknown_category_id.is_some());
    }

    fn insert_tx(conn: &Connection, desc: &str, amount: f64, category: Option<&str>) {
        let now = now_iso();
        let cat = category.map(|c| cat_id(conn, c));
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, created_at, updated_at)
             VALUES (?1, '2026-06-01', ?2, ?3, 'expense', ?4, NULL, NULL, ?5, NULL, 0, ?6, ?6)",
            rusqlite::params![crate::db::new_id(), desc, amount, cat, crate::db::new_id(), now],
        )
        .unwrap();
    }

    #[test]
    fn reapply_uncategorized_promotes_and_leaves_manual_alone() {
        let mut conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);

        // Two Unknown rows (one matches REWE), plus one manually set to Gaming.
        insert_tx(&conn, "REWE SAGT DANKE", -42.35, Some("Unknown"));
        insert_tx(&conn, "ALDI SUED", -20.0, Some("Unknown"));
        insert_tx(&conn, "REWE CITY", -9.0, Some("Gaming")); // manual; must not change

        let changed = reapply_uncategorized(&mut conn, None).unwrap();
        assert_eq!(changed, 1); // only the Unknown REWE row promoted

        let groceries = cat_id(&conn, "Groceries");
        let rewe_unknown: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='REWE SAGT DANKE'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rewe_unknown, groceries);

        // The manually-categorized REWE row stays Gaming.
        let manual: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='REWE CITY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(manual, cat_id(&conn, "Gaming"));
    }

    #[test]
    fn reapply_review_summarizes_and_skips_confirmed() {
        let mut conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);

        // Two review rows: one matches a rule (→ categorized), one doesn't.
        insert_tx(&conn, "REWE SAGT DANKE", -42.0, Some("Unknown"));
        insert_tx(&conn, "MYSTERY SHOP", -10.0, Some("Unknown"));
        // A user-confirmed row that also matches REWE — must be left alone even
        // though it would otherwise be re-predicted.
        insert_tx(&conn, "REWE CITY", -9.0, Some("Gaming"));
        conn.execute(
            "UPDATE transactions SET is_user_confirmed = 1, needs_review = 1 WHERE description = 'REWE CITY'",
            [],
        )
        .unwrap();

        let s = reapply_review(&mut conn, None).unwrap();
        assert_eq!(s.reapplied, 2); // confirmed row excluded
        assert_eq!(s.categorized, 1); // REWE matched
        assert_eq!(s.still_need_review, 1); // MYSTERY still unknown

        // Confirmed row untouched.
        let manual: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='REWE CITY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(manual, cat_id(&conn, "Gaming"));
    }

    #[test]
    fn reapply_all_overwrites_manual() {
        let mut conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        insert_tx(&conn, "REWE CITY", -9.0, Some("Gaming")); // not user-confirmed

        let changed = reapply_all(&mut conn, None).unwrap();
        assert_eq!(changed, 1);
        let cat: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='REWE CITY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cat, cat_id(&conn, "Groceries"));
    }

    // ---- Phase 11: prediction metadata + review flag ----

    #[test]
    fn predict_known_merchant_is_rule_sourced_and_not_review() {
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        let rs = load_ruleset(&conn).unwrap();
        let p = rs.predict("REWE SAGT DANKE 123456");
        assert_eq!(p.assigned_category_id, Some(cat_id(&conn, "Groceries")));
        assert_eq!(p.source, "rule");
        assert!((p.confidence - 0.9).abs() < 1e-9); // default rule confidence
        assert!(!p.needs_review);
    }

    #[test]
    fn predict_unknown_goes_to_review() {
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        let rs = load_ruleset(&conn).unwrap();
        let p = rs.predict("ALDI SUED");
        assert_eq!(p.assigned_category_id, rs.unknown_category_id);
        assert_eq!(p.predicted_category_id, None);
        assert_eq!(p.source, "unknown");
        assert!(p.needs_review);
    }

    #[test]
    fn predict_low_confidence_rule_needs_review() {
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        conn.execute(
            "UPDATE categorization_rules SET confidence = 0.5 WHERE pattern = 'REWE'",
            [],
        )
        .unwrap();
        let rs = load_ruleset(&conn).unwrap();
        let p = rs.predict("REWE CITY");
        assert_eq!(p.assigned_category_id, Some(cat_id(&conn, "Groceries")));
        assert!(p.needs_review); // 0.5 < threshold 0.75
    }

    #[test]
    fn credit_card_settlement_always_needs_review() {
        let conn = fresh_db();
        // A high-confidence rule would normally auto-categorize without review,
        // but credit-card settlements must always be reviewed (guardrail §28).
        add_rule(&conn, "VISA SETTLEMENT", "exact", "Credit Card Payment", 100);
        let rs = load_ruleset(&conn).unwrap();
        let p = rs.predict("VISA SETTLEMENT");
        assert_eq!(p.assigned_category_id, Some("credit_card_payment".to_string()));
        assert_eq!(p.source, "rule");
        assert!(p.needs_review);
    }

    fn insert_confirmed_tx(conn: &Connection, desc: &str, category: &str) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, category_id, account_name, source_file, source_row_hash, notes, ignored, is_user_confirmed, prediction_source, created_at, updated_at)
             VALUES (?1, '2026-06-01', ?2, -9.0, 'expense', ?3, NULL, NULL, ?4, NULL, 0, 1, 'manual', ?5, ?5)",
            rusqlite::params![crate::db::new_id(), desc, cat_id(conn, category), crate::db::new_id(), now],
        )
        .unwrap();
    }

    #[test]
    fn reapply_all_skips_user_confirmed() {
        let mut conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        insert_confirmed_tx(&conn, "REWE CITY", "Gaming"); // user-confirmed Gaming

        let changed = reapply_all(&mut conn, None).unwrap();
        assert_eq!(changed, 0); // confirmed row untouched
        let cat: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='REWE CITY'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(cat, cat_id(&conn, "Gaming"));
    }

    #[test]
    fn ml_fallback_only_upgrades_unknown_predictions() {
        // A rule match is never overridden by ML.
        let conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        let rs = load_ruleset(&conn).unwrap();
        let model = crate::ml::MlModel::train(
            &[
                (crate::ml::features("rewe", -30.0), cat_id(&conn, "Gaming")),
                (crate::ml::features("steam", -20.0), cat_id(&conn, "Gaming")),
            ],
            "t".to_string(),
            None,
        );
        let mut p = rs.predict("REWE CITY");
        apply_ml_fallback(&mut p, "REWE CITY", -30.0, Some((&model, 0.5)));
        assert_eq!(p.source, "rule");
        assert_eq!(p.assigned_category_id, Some(cat_id(&conn, "Groceries")));

        // An unknown prediction is upgraded by a confident ML guess.
        let mut q = rs.predict("STEAM PURCHASE");
        assert_eq!(q.source, "unknown");
        apply_ml_fallback(&mut q, "STEAM PURCHASE", -20.0, Some((&model, 0.5)));
        assert_eq!(q.source, "ml_model");
        assert_eq!(q.assigned_category_id, Some(cat_id(&conn, "Gaming")));
        assert!(!q.needs_review);
    }

    #[test]
    fn reapply_uncategorized_writes_prediction_metadata() {
        let mut conn = fresh_db();
        add_rule(&conn, "REWE", "contains", "Groceries", 100);
        insert_tx(&conn, "REWE SAGT DANKE", -42.35, Some("Unknown"));

        reapply_uncategorized(&mut conn, None).unwrap();
        let (src, review): (String, i64) = conn
            .query_row(
                "SELECT prediction_source, needs_review FROM transactions WHERE description='REWE SAGT DANKE'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(src, "rule");
        assert_eq!(review, 0);
    }
}
