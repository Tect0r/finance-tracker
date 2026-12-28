//! Phase 12: learn from manual corrections.
//!
//! When the user changes a transaction's category we log it to
//! `category_corrections` and — if they opt in — derive a conservative,
//! merchant-specific `contains` rule (source `user_correction`) so similar
//! future transactions are categorized automatically. Per spec §32.5 we avoid
//! overly broad patterns (e.g. never just `PAYPAL`).

use crate::db::{new_id, now_iso};
use rusqlite::{Connection, OptionalExtension};

use crate::db::db_err;

/// Confidence assigned to rules learned from a user correction (spec §32.5).
pub const LEARNED_RULE_CONFIDENCE: f64 = 0.90;

/// A token is "noise" if it is a pure number or a long digit-heavy token —
/// transaction ids, card numbers, dates — which would make a rule too specific
/// or leak unique values into the pattern.
fn is_noise_token(t: &str) -> bool {
    let digits = t.chars().filter(|c| c.is_ascii_digit()).count();
    let only_numeric = t
        .chars()
        .all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '/' | ':'));
    (only_numeric && digits > 0) || (t.len() >= 6 && digits * 2 >= t.len())
}

/// Derive a merchant-specific pattern from a description for a learned
/// `contains` rule: keep the first couple of meaningful tokens, drop numeric/id
/// noise, and cap the length. Returns an empty string if nothing usable.
pub fn derive_merchant_pattern(description: &str) -> String {
    // An enriched description is "Merchant · Betreff · Hinweis"; learn from the
    // leading merchant segment so the resulting `contains` pattern is a clean
    // substring of the displayed/categorized text. Plain bank descriptions have
    // no "·", so this leaves them unchanged.
    let head = description
        .split('·')
        .next()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(description);
    let meaningful: Vec<&str> = head
        .split_whitespace()
        .filter(|t| !is_noise_token(t))
        .collect();
    let source: Vec<&str> = if meaningful.is_empty() {
        head.split_whitespace().collect()
    } else {
        meaningful
    };
    let pattern: String = source.into_iter().take(2).collect::<Vec<_>>().join(" ");
    pattern.chars().take(40).collect::<String>().trim().to_string()
}

/// Whether the active rule set *already* categorizes `description` to
/// `category_id`. Reuses the categorization engine (so it respects match-type
/// precedence, priorities, and the parent-target skip), which means a `true`
/// here is exactly "an existing rule already handles this merchant" — there is
/// nothing new to learn. Used to avoid piling up redundant learned rules.
pub fn is_already_learned(
    conn: &Connection,
    description: &str,
    category_id: &str,
) -> Result<bool, String> {
    let ruleset = crate::categorization::load_ruleset(conn)?;
    Ok(ruleset
        .categorize(description)
        .is_some_and(|m| m.category_id == category_id))
}

/// Log a manual correction and, when `create_learned_rule` is set, create (or
/// reuse) a learned `contains` rule for the new category. Returns the learned
/// rule id, if one is now associated with the correction.
pub fn record_correction(
    conn: &Connection,
    transaction_id: &str,
    description: &str,
    previous_category_id: Option<&str>,
    previous_prediction_source: Option<&str>,
    new_category_id: &str,
    create_learned_rule: bool,
) -> Result<Option<String>, String> {
    let now = now_iso();
    let mut learned_rule_id: Option<String> = None;

    if create_learned_rule {
        let pattern = derive_merchant_pattern(description);
        if !pattern.is_empty() {
            // Reuse an identical learned rule rather than piling up duplicates.
            let existing: Option<String> = conn
                .query_row(
                    "SELECT id FROM categorization_rules
                     WHERE source = 'user_correction' AND match_type = 'contains'
                       AND category_id = ?1 AND LOWER(pattern) = LOWER(?2)
                     LIMIT 1",
                    rusqlite::params![new_category_id, pattern],
                    |r| r.get(0),
                )
                .optional()
                .map_err(db_err)?;

            learned_rule_id = match existing {
                // An identical learned rule already exists — reuse it.
                Some(id) => Some(id),
                // No identical rule, but if some other active rule already
                // categorizes this merchant to the same category there is nothing
                // new to learn — don't accumulate a redundant rule.
                None if is_already_learned(conn, description, new_category_id)? => None,
                None => {
                    let id = new_id();
                    let note = format!("Learned from your correction on {}", &now[..10.min(now.len())]);
                    conn.execute(
                        "INSERT INTO categorization_rules
                           (id, pattern, normalized_pattern, match_type, category_id, priority,
                            active, note, confidence, source, created_at, updated_at)
                         VALUES (?1, ?2, ?3, 'contains', ?4, 110, 1, ?5, ?6, 'user_correction', ?7, ?7)",
                        rusqlite::params![
                            id,
                            pattern,
                            pattern.to_lowercase(),
                            new_category_id,
                            note,
                            LEARNED_RULE_CONFIDENCE,
                            now,
                        ],
                    )
                    .map_err(db_err)?;
                    Some(id)
                }
            };
        }
    }

    conn.execute(
        "INSERT INTO category_corrections
           (id, transaction_id, previous_category_id, new_category_id,
            previous_prediction_source, created_learned_rule_id, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            new_id(),
            transaction_id,
            previous_category_id,
            new_category_id,
            previous_prediction_source,
            learned_rule_id,
            now,
        ],
    )
    .map_err(db_err)?;

    Ok(learned_rule_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derives_conservative_merchant_pattern() {
        assert_eq!(derive_merchant_pattern("PAYPAL *STEAMGAMES 12345"), "PAYPAL *STEAMGAMES");
        assert_eq!(derive_merchant_pattern("REWE SAGT DANKE 123456"), "REWE SAGT");
        assert_eq!(derive_merchant_pattern("NETFLIX 99887766"), "NETFLIX");
        // Never collapses to nothing.
        assert!(!derive_merchant_pattern("12345 67890").is_empty());
    }

    #[test]
    fn learns_from_merchant_segment_of_enriched_description() {
        // Enriched display "Merchant · Betreff · Hinweis": the learned pattern
        // comes from the leading merchant segment and is a clean substring of it.
        assert_eq!(derive_merchant_pattern("Steam · Game Credit"), "Steam");
        assert_eq!(
            derive_merchant_pattern("Twitch Interactive Germany GmbH · Subscription"),
            "Twitch Interactive",
        );
        assert_eq!(derive_merchant_pattern("Carla Grewe · Thanks!"), "Carla Grewe");
    }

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

    /// Insert a real transaction row (FK target) and return its id.
    fn insert_tx(conn: &Connection, desc: &str) -> String {
        let id = new_id();
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, amount, type, source_row_hash, created_at, updated_at)
             VALUES (?1, '2026-06-01', ?2, -9.0, 'expense', ?3, ?4, ?4)",
            rusqlite::params![id, desc, new_id(), now],
        )
        .unwrap();
        id
    }

    #[test]
    fn correction_is_stored_and_learned_rule_categorizes_future() {
        let conn = fresh_db();
        let gaming = cat_id(&conn, "Gaming");
        let tx = insert_tx(&conn, "PAYPAL *STEAMGAMES 12345");

        let learned = record_correction(
            &conn,
            &tx,
            "PAYPAL *STEAMGAMES 12345",
            Some(&cat_id(&conn, "Unknown")),
            Some("unknown"),
            &gaming,
            true,
        )
        .unwrap();
        assert!(learned.is_some());

        // Correction row stored and linked to the rule.
        let (link, cnt): (Option<String>, i64) = conn
            .query_row(
                "SELECT created_learned_rule_id, COUNT(*) FROM category_corrections",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(cnt, 1);
        assert_eq!(link, learned);

        // Learned rule has the right provenance + confidence.
        let (source, conf): (String, f64) = conn
            .query_row(
                "SELECT source, confidence FROM categorization_rules WHERE id = ?1",
                [learned.as_ref().unwrap()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(source, "user_correction");
        assert!((conf - LEARNED_RULE_CONFIDENCE).abs() < 1e-9);

        // A future similar transaction is now categorized as Gaming by the rule.
        let rs = crate::categorization::load_ruleset(&conn).unwrap();
        let p = rs.predict("PAYPAL *STEAMGAMES 99999");
        assert_eq!(p.assigned_category_id, Some(gaming.clone()));
        assert_eq!(p.source, "rule");
        assert!(!p.needs_review); // 0.90 >= threshold
    }

    #[test]
    fn learned_rule_can_be_disabled() {
        let conn = fresh_db();
        let gaming = cat_id(&conn, "Gaming");
        let tx = insert_tx(&conn, "STEAM PURCHASE");
        let id = record_correction(&conn, &tx, "STEAM PURCHASE", None, None, &gaming, true)
            .unwrap()
            .unwrap();

        // Disable it -> no longer matches.
        conn.execute("UPDATE categorization_rules SET active = 0 WHERE id = ?1", [&id])
            .unwrap();
        let rs = crate::categorization::load_ruleset(&conn).unwrap();
        assert!(rs.predict("STEAM PURCHASE 42").assigned_category_id != Some(gaming));
    }

    #[test]
    fn already_covered_merchant_does_not_spawn_a_second_rule() {
        let conn = fresh_db();
        let gaming = cat_id(&conn, "Gaming");
        // First correction learns "STEAM GAMES" -> Gaming.
        let tx1 = insert_tx(&conn, "STEAM GAMES 111");
        let first = record_correction(&conn, &tx1, "STEAM GAMES 111", None, None, &gaming, true)
            .unwrap();
        assert!(first.is_some());
        assert!(is_already_learned(&conn, "STEAM GAMES 222", &gaming).unwrap());

        // A description that the existing "STEAM GAMES" rule already covers
        // (contains it) but which derives a *different* pattern ("PAYPAL STEAM").
        // The exact-pattern reuse misses it, so the coverage check is what
        // prevents a redundant second rule.
        let tx2 = insert_tx(&conn, "PAYPAL STEAM GAMES 999");
        let second = record_correction(&conn, &tx2, "PAYPAL STEAM GAMES 999", None, None, &gaming, true)
            .unwrap();
        assert!(second.is_none()); // already covered → no new rule

        let rule_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categorization_rules WHERE source = 'user_correction'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rule_count, 1); // still just the one rule

        // But the correction itself is still logged (both times).
        let corrections: i64 = conn
            .query_row("SELECT COUNT(*) FROM category_corrections", [], |r| r.get(0))
            .unwrap();
        assert_eq!(corrections, 2);
    }

    #[test]
    fn identical_learned_rule_is_reused_not_duplicated() {
        let conn = fresh_db();
        let gaming = cat_id(&conn, "Gaming");
        let tx1 = insert_tx(&conn, "STEAM GAMES 111");
        let tx2 = insert_tx(&conn, "STEAM GAMES 222");
        let first = record_correction(&conn, &tx1, "STEAM GAMES 111", None, None, &gaming, true)
            .unwrap();
        let second = record_correction(&conn, &tx2, "STEAM GAMES 222", None, None, &gaming, true)
            .unwrap();
        assert_eq!(first, second); // same rule reused
        let rule_count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM categorization_rules WHERE source = 'user_correction'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(rule_count, 1);
    }
}
