//! Phase 14: optional local ML classifier.
//!
//! A small, fully local Naive Bayes classifier over bag-of-token features from
//! the normalized description plus an amount bucket and direction (spec §33).
//! It is a *fallback* used only when no rule matched, it stays disabled until
//! enough user-confirmed examples exist, and it never overwrites a user-
//! confirmed category. No cloud, no LLM, no external services.

use crate::db::{new_id, now_iso};
use rusqlite::{Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::db::db_err;

/// Default ML auto-assign threshold (stricter than the rule threshold; §33.6).
pub const ML_CONFIDENCE_THRESHOLD: f64 = 0.80;
/// Activation gates (spec §33.2).
pub const MIN_CONFIRMED_TOTAL: i64 = 100;
pub const MIN_PER_CATEGORY: i64 = 10;
pub const MIN_CATEGORIES: i64 = 3;

/// Amount bucket (spec §33.5), computed on the absolute amount.
pub fn amount_bucket(amount: f64) -> &'static str {
    match amount.abs() {
        a if a < 5.0 => "0_5",
        a if a < 20.0 => "5_20",
        a if a < 50.0 => "20_50",
        a if a < 100.0 => "50_100",
        a if a < 250.0 => "100_250",
        a if a < 500.0 => "250_500",
        _ => "500_plus",
    }
}

pub fn direction(amount: f64) -> &'static str {
    if amount >= 0.0 {
        "income"
    } else {
        "expense"
    }
}

/// Bag-of-token features: normalized description words + amount bucket +
/// direction (spec §33.4, simple first implementation).
pub fn features(normalized_description: &str, amount: f64) -> Vec<String> {
    let mut f: Vec<String> = normalized_description
        .split_whitespace()
        .map(|s| s.to_string())
        .collect();
    f.push(format!("amt:{}", amount_bucket(amount)));
    f.push(format!("dir:{}", direction(amount)));
    f
}

/// A trained multinomial Naive Bayes model. Serializable so it can persist to a
/// local JSON file next to the database.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MlModel {
    pub classes: Vec<String>, // category ids
    class_doc_count: Vec<i64>,
    n_docs: i64,
    vocab_size: usize,
    class_token_counts: Vec<HashMap<String, i64>>,
    class_total_tokens: Vec<i64>,
    pub trained_at: String,
    pub training_example_count: i64,
    pub validation_accuracy: Option<f64>,
}

impl MlModel {
    /// Train a multinomial Naive Bayes model from (feature tokens, category id)
    /// rows. Public so the pipeline tests can build a model directly.
    pub fn train(rows: &[(Vec<String>, String)], trained_at: String, validation_accuracy: Option<f64>) -> MlModel {
        let mut class_index: HashMap<String, usize> = HashMap::new();
        let mut classes: Vec<String> = Vec::new();
        for (_, c) in rows {
            if !class_index.contains_key(c) {
                class_index.insert(c.clone(), classes.len());
                classes.push(c.clone());
            }
        }
        let k = classes.len();
        let mut class_doc_count = vec![0i64; k];
        let mut class_token_counts: Vec<HashMap<String, i64>> = vec![HashMap::new(); k];
        let mut class_total_tokens = vec![0i64; k];
        let mut vocab: HashSet<String> = HashSet::new();

        for (tokens, c) in rows {
            let ci = class_index[c];
            class_doc_count[ci] += 1;
            for t in tokens {
                *class_token_counts[ci].entry(t.clone()).or_insert(0) += 1;
                class_total_tokens[ci] += 1;
                vocab.insert(t.clone());
            }
        }

        MlModel {
            classes,
            class_doc_count,
            n_docs: rows.len() as i64,
            vocab_size: vocab.len(),
            class_token_counts,
            class_total_tokens,
            trained_at,
            training_example_count: rows.len() as i64,
            validation_accuracy,
        }
    }

    /// Predict the most likely category id and a confidence (max posterior
    /// probability) for a set of feature tokens.
    pub fn predict(&self, tokens: &[String]) -> Option<(String, f64)> {
        if self.classes.is_empty() || self.n_docs == 0 {
            return None;
        }
        let mut scores: Vec<f64> = Vec::with_capacity(self.classes.len());
        for ci in 0..self.classes.len() {
            let mut s = (self.class_doc_count[ci] as f64 / self.n_docs as f64).ln();
            let denom = (self.class_total_tokens[ci] + self.vocab_size as i64) as f64;
            for t in tokens {
                let c = *self.class_token_counts[ci].get(t).unwrap_or(&0);
                s += ((c as f64 + 1.0) / denom).ln();
            }
            scores.push(s);
        }
        // Softmax over log-scores → probability of the best class.
        let max_s = scores.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
        let exps: Vec<f64> = scores.iter().map(|s| (s - max_s).exp()).collect();
        let sum: f64 = exps.iter().sum();
        let (best_i, best_p) = exps
            .iter()
            .enumerate()
            .map(|(i, e)| (i, e / sum))
            .fold((0usize, 0.0f64), |a, b| if b.1 > a.1 { b } else { a });
        Some((self.classes[best_i].clone(), best_p))
    }
}

// ---------------------------------------------------------------------------
// Persistence
// ---------------------------------------------------------------------------

pub fn model_path(db_path: &Path) -> PathBuf {
    db_path
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("ml_model.json")
}

pub fn save_model(db_path: &Path, model: &MlModel) -> Result<(), String> {
    let json = serde_json::to_string(model).map_err(|e| format!("Could not serialize model: {}", e))?;
    std::fs::write(model_path(db_path), json).map_err(|e| format!("Could not save model: {}", e))
}

/// Load a persisted model from disk, if present and valid.
pub fn load_cached_model(db_path: &Path) -> Option<MlModel> {
    let p = model_path(db_path);
    let json = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&json).ok()
}

// ---------------------------------------------------------------------------
// Settings helpers
// ---------------------------------------------------------------------------

pub fn ml_enabled(conn: &Connection) -> bool {
    conn.query_row("SELECT value FROM settings WHERE key = 'mlEnabled'", [], |r| {
        r.get::<_, String>(0)
    })
    .optional()
    .ok()
    .flatten()
    .map(|v| v == "true")
    .unwrap_or(false)
}

pub fn ml_threshold(conn: &Connection) -> f64 {
    conn.query_row(
        "SELECT value FROM settings WHERE key = 'mlConfidenceThreshold'",
        [],
        |r| r.get::<_, String>(0),
    )
    .optional()
    .ok()
    .flatten()
    .and_then(|v| v.parse::<f64>().ok())
    .unwrap_or(ML_CONFIDENCE_THRESHOLD)
}

// ---------------------------------------------------------------------------
// Training data + eligibility
// ---------------------------------------------------------------------------

/// (category_id, confirmed_count) for user-confirmed, categorized, non-ignored
/// transactions — the ML training set.
fn confirmed_counts(conn: &Connection) -> Result<Vec<(String, i64)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT category_id, COUNT(*) FROM transactions
             WHERE is_user_confirmed = 1 AND category_id IS NOT NULL AND ignored = 0
             GROUP BY category_id",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

pub struct Eligibility {
    pub eligible: bool,
    pub confirmed_total: i64,
    pub categories_ready: i64,
}

pub fn eligibility(conn: &Connection) -> Result<Eligibility, String> {
    let counts = confirmed_counts(conn)?;
    let confirmed_total: i64 = counts.iter().map(|(_, n)| n).sum();
    let categories_ready = counts.iter().filter(|(_, n)| *n >= MIN_PER_CATEGORY).count() as i64;
    Ok(Eligibility {
        eligible: confirmed_total >= MIN_CONFIRMED_TOTAL && categories_ready >= MIN_CATEGORIES,
        confirmed_total,
        categories_ready,
    })
}

/// Extract training rows (features, category_id) from confirmed transactions.
fn training_rows(conn: &Connection) -> Result<Vec<(Vec<String>, String)>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT COALESCE(normalized_description, LOWER(description)), amount, category_id
             FROM transactions
             WHERE is_user_confirmed = 1 AND category_id IS NOT NULL AND ignored = 0",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            let desc: String = r.get(0)?;
            let amount: f64 = r.get(1)?;
            let cat: String = r.get(2)?;
            Ok((features(&desc, amount), cat))
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConfusedPair {
    pub actual: String,
    pub predicted: String,
    pub count: i64,
}

/// Train a model on the confirmed data, measuring validation accuracy on a
/// held-out 20% split and the most-confused category pairs. The deployed model
/// is trained on the full dataset. Returns (model, accuracy, confused).
fn train_and_evaluate(
    conn: &Connection,
    rows: &[(Vec<String>, String)],
) -> Result<(MlModel, Option<f64>, Vec<ConfusedPair>), String> {
    // Deterministic 80/20 split: every 5th row is validation.
    let mut train_rows = Vec::new();
    let mut val_rows = Vec::new();
    for (i, row) in rows.iter().enumerate() {
        if i % 5 == 0 {
            val_rows.push(row.clone());
        } else {
            train_rows.push(row.clone());
        }
    }

    let mut accuracy = None;
    let mut confused: Vec<ConfusedPair> = Vec::new();
    if !val_rows.is_empty() && !train_rows.is_empty() {
        let eval_model = MlModel::train(&train_rows, now_iso(), None);
        let names = category_names(conn)?;
        let mut correct = 0i64;
        let mut confusion: HashMap<(String, String), i64> = HashMap::new();
        for (tokens, actual) in &val_rows {
            if let Some((pred, _)) = eval_model.predict(tokens) {
                if &pred == actual {
                    correct += 1;
                } else {
                    let a = names.get(actual).cloned().unwrap_or_else(|| actual.clone());
                    let p = names.get(&pred).cloned().unwrap_or(pred);
                    *confusion.entry((a, p)).or_insert(0) += 1;
                }
            }
        }
        accuracy = Some(correct as f64 / val_rows.len() as f64);
        let mut pairs: Vec<ConfusedPair> = confusion
            .into_iter()
            .map(|((actual, predicted), count)| ConfusedPair { actual, predicted, count })
            .collect();
        pairs.sort_by(|a, b| b.count.cmp(&a.count));
        pairs.truncate(5);
        confused = pairs;
    }

    // Deploy a model trained on all available data.
    let model = MlModel::train(rows, now_iso(), accuracy);
    Ok((model, accuracy, confused))
}

fn category_names(conn: &Connection) -> Result<HashMap<String, String>, String> {
    let mut stmt = conn.prepare("SELECT id, name FROM categories").map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows.into_iter().collect())
}

/// Train (if eligible), persist the model + a `ml_model_runs` row, and return
/// the new model plus diagnostics.
pub fn train_core(
    conn: &Connection,
    db_path: &Path,
) -> Result<(MlModel, Vec<ConfusedPair>), String> {
    let elig = eligibility(conn)?;
    if !elig.eligible {
        return Err(format!(
            "Not enough confirmed data yet: need {} confirmed transactions across {} categories \
             (≥{} each). You have {} confirmed across {} ready categories.",
            MIN_CONFIRMED_TOTAL, MIN_CATEGORIES, MIN_PER_CATEGORY, elig.confirmed_total, elig.categories_ready
        ));
    }
    let rows = training_rows(conn)?;
    let (model, accuracy, confused) = train_and_evaluate(conn, &rows)?;
    save_model(db_path, &model)?;

    conn.execute(
        "INSERT INTO ml_model_runs (id, trained_at, training_example_count, category_count, validation_accuracy, model_path, notes)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        rusqlite::params![
            new_id(),
            model.trained_at,
            model.training_example_count,
            model.classes.len() as i64,
            accuracy,
            model_path(db_path).to_string_lossy().to_string(),
            serde_json::to_string(&confused).unwrap_or_default(),
        ],
    )
    .map_err(db_err)?;

    Ok((model, confused))
}

/// Run the ML fallback: returns (category_id, confidence) only when the top
/// prediction is at or above `threshold`. Used after rules fail (§33.6).
pub fn ml_fallback(
    model: &MlModel,
    normalized_description: &str,
    amount: f64,
    threshold: f64,
) -> Option<(String, f64)> {
    let tokens = features(normalized_description, amount);
    match model.predict(&tokens) {
        Some((cat, conf)) if conf >= threshold => Some((cat, conf)),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

use crate::AppState;
use tauri::State;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MlStatus {
    pub enabled: bool,
    pub eligible: bool,
    pub confirmed_total: i64,
    pub categories_ready: i64,
    pub min_total: i64,
    pub min_categories: i64,
    pub min_per_category: i64,
    pub has_model: bool,
    pub last_trained_at: Option<String>,
    pub training_example_count: Option<i64>,
    pub category_count: Option<i64>,
    pub validation_accuracy: Option<f64>,
    pub threshold: f64,
    pub message: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrainResult {
    pub status: MlStatus,
    pub confused: Vec<ConfusedPair>,
}

fn build_status(conn: &Connection, model: Option<&MlModel>) -> Result<MlStatus, String> {
    let elig = eligibility(conn)?;
    let enabled = ml_enabled(conn);
    let threshold = ml_threshold(conn);
    let has_model = model.is_some();
    let message = if !elig.eligible {
        "The local classifier needs more confirmed transactions before it can be used reliably."
            .to_string()
    } else if !enabled {
        "Enough examples exist. Enable the classifier to let it assist categorization.".to_string()
    } else if !has_model {
        "Enabled — train the classifier to start using it.".to_string()
    } else {
        "The local classifier has enough examples to assist categorization.".to_string()
    };
    Ok(MlStatus {
        enabled,
        eligible: elig.eligible,
        confirmed_total: elig.confirmed_total,
        categories_ready: elig.categories_ready,
        min_total: MIN_CONFIRMED_TOTAL,
        min_categories: MIN_CATEGORIES,
        min_per_category: MIN_PER_CATEGORY,
        has_model,
        last_trained_at: model.map(|m| m.trained_at.clone()),
        training_example_count: model.map(|m| m.training_example_count),
        category_count: model.map(|m| m.classes.len() as i64),
        validation_accuracy: model.and_then(|m| m.validation_accuracy),
        threshold,
        message,
    })
}

#[tauri::command]
pub fn ml_status(state: State<AppState>) -> Result<MlStatus, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    build_status(&conn, model.as_ref())
}

#[tauri::command]
pub fn ml_train(state: State<AppState>) -> Result<TrainResult, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let (model, confused) = train_core(&conn, &state.db_path)?;
    let status = build_status(&conn, Some(&model))?;
    *state.ml.lock().map_err(|e| e.to_string())? = Some(model);
    Ok(TrainResult { status, confused })
}

fn upsert_setting(conn: &Connection, key: &str, value: &str) -> Result<(), String> {
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = ?2",
        rusqlite::params![key, value],
    )
    .map_err(db_err)?;
    Ok(())
}

#[tauri::command]
pub fn set_ml_enabled(state: State<AppState>, enabled: bool) -> Result<MlStatus, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    upsert_setting(&conn, "mlEnabled", if enabled { "true" } else { "false" })?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    build_status(&conn, model.as_ref())
}

#[tauri::command]
pub fn set_ml_threshold(state: State<AppState>, threshold: f64) -> Result<MlStatus, String> {
    let t = threshold.clamp(0.5, 0.99);
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    upsert_setting(&conn, "mlConfidenceThreshold", &t.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    build_status(&conn, model.as_ref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amount_buckets_match_spec() {
        assert_eq!(amount_bucket(3.0), "0_5");
        assert_eq!(amount_bucket(-19.99), "5_20");
        assert_eq!(amount_bucket(50.0), "50_100");
        assert_eq!(amount_bucket(1000.0), "500_plus");
    }

    #[test]
    fn features_include_amount_and_direction() {
        let f = features("rewe sagt danke", -42.0);
        assert!(f.contains(&"rewe".to_string()));
        assert!(f.contains(&"amt:20_50".to_string()));
        assert!(f.contains(&"dir:expense".to_string()));
    }

    #[test]
    fn model_predicts_learned_merchant() {
        let rows = vec![
            (features("rewe sagt danke", -30.0), "groceries".to_string()),
            (features("rewe city", -12.0), "groceries".to_string()),
            (features("aldi sued", -25.0), "groceries".to_string()),
            (features("spotify ab", -9.99), "subs".to_string()),
            (features("netflix", -12.99), "subs".to_string()),
            (features("spotify", -9.99), "subs".to_string()),
        ];
        let model = MlModel::train(&rows, "t".to_string(), None);
        let (cat, conf) = model.predict(&features("rewe markt", -30.0)).unwrap();
        assert_eq!(cat, "groceries");
        assert!(conf > 0.5);
        let (cat2, _) = model.predict(&features("spotify premium", -9.99)).unwrap();
        assert_eq!(cat2, "subs");
    }

    fn fresh_db() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();
        conn
    }

    #[test]
    fn ineligible_until_enough_confirmed_data() {
        let conn = fresh_db();
        let elig = eligibility(&conn).unwrap();
        assert!(!elig.eligible);
        assert_eq!(elig.confirmed_total, 0);
    }

    fn insert_confirmed(conn: &Connection, desc: &str, amount: f64, cat_name: &str) {
        let cat: String = conn
            .query_row("SELECT id FROM categories WHERE name=?1", [cat_name], |r| r.get(0))
            .unwrap();
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, normalized_description, amount, type,
                category_id, source_row_hash, is_user_confirmed, prediction_source, ignored, needs_review,
                created_at, updated_at)
             VALUES (?1, '2026-06-01', ?2, ?3, ?4, 'expense', ?5, ?6, 1, 'manual', 0, 0, ?7, ?7)",
            rusqlite::params![new_id(), desc, desc.to_lowercase(), amount, cat, new_id(), now],
        )
        .unwrap();
    }

    #[test]
    fn train_core_end_to_end_trains_persists_and_predicts() {
        let conn = fresh_db();
        for i in 0..40 {
            insert_confirmed(&conn, &format!("rewe markt {}", i), -25.0, "Groceries");
        }
        for i in 0..40 {
            insert_confirmed(&conn, &format!("spotify abo {}", i), -9.99, "Subscriptions");
        }
        for i in 0..30 {
            insert_confirmed(&conn, &format!("steam games {}", i), -19.0, "Gaming");
        }

        assert!(eligibility(&conn).unwrap().eligible);

        let dir = std::env::temp_dir().join(format!("ft_ml_test_{}", new_id()));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("finance.db");

        let (model, _confused) = train_core(&conn, &db_path).unwrap();
        assert_eq!(model.classes.len(), 3);
        assert_eq!(model.training_example_count, 110);
        assert!(model.validation_accuracy.is_some());

        // Persisted to disk and re-loadable.
        assert!(model_path(&db_path).exists());
        assert!(load_cached_model(&db_path).is_some());
        // ml_model_runs row written.
        let runs: i64 = conn
            .query_row("SELECT COUNT(*) FROM ml_model_runs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(runs, 1);

        // Predicts a held-out-style example correctly.
        let groceries: String = conn
            .query_row("SELECT id FROM categories WHERE name='Groceries'", [], |r| r.get(0))
            .unwrap();
        let (cat, conf) = model.predict(&features("rewe markt neu", -25.0)).unwrap();
        assert_eq!(cat, groceries);
        assert!(conf > 0.5);

        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn ml_fallback_respects_threshold() {
        let rows = vec![
            (features("rewe", -30.0), "groceries".to_string()),
            (features("aldi", -25.0), "groceries".to_string()),
            (features("spotify", -9.99), "subs".to_string()),
            (features("netflix", -12.99), "subs".to_string()),
        ];
        let model = MlModel::train(&rows, "t".to_string(), None);
        // A confident prediction passes a modest threshold...
        assert!(ml_fallback(&model, "rewe markt", -30.0, 0.5).is_some());
        // ...but not an impossible one.
        assert!(ml_fallback(&model, "rewe markt", -30.0, 0.999).is_none());
    }
}
