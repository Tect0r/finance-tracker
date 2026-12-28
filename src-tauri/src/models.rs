//! Serializable data models shared between the Rust backend and the React UI.

use serde::{Deserialize, Serialize};

/// A spending/income category. Mirrors the `categories` table.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub id: String,
    pub name: String,
    /// One of: income | expense | internal | review
    pub r#type: String,
    pub parent_id: Option<String>,
    pub monthly_budget: Option<f64>,
    pub description: Option<String>,
    pub active: bool,
    /// Whether this category is included in expense totals/charts.
    pub counts_as_expense: bool,
    /// Whether this category is included in income totals/charts.
    pub counts_as_income: bool,
    /// Display ordering (ascending).
    pub sort_order: i64,
    /// Planning: fixed | variable | irregular | internal | income | review.
    pub cost_behavior: String,
    /// Planning: need | want | goal | internal | income | review.
    pub spending_role: String,
    /// Whether this category can receive a monthly budget.
    pub is_budgetable: bool,
    pub created_at: String,
    pub updated_at: String,
}

/// Payload from the UI when creating a category.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewCategory {
    pub name: String,
    pub r#type: String,
    pub parent_id: Option<String>,
    pub monthly_budget: Option<f64>,
    pub description: Option<String>,
    /// Optional accounting overrides; when omitted they are derived from `type`.
    #[serde(default)]
    pub counts_as_expense: Option<bool>,
    #[serde(default)]
    pub counts_as_income: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    /// Optional planning metadata; when omitted, derived from `type`.
    #[serde(default)]
    pub cost_behavior: Option<String>,
    #[serde(default)]
    pub spending_role: Option<String>,
    #[serde(default)]
    pub is_budgetable: Option<bool>,
}

/// Payload from the UI when editing a category.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CategoryUpdate {
    pub id: String,
    pub name: String,
    pub r#type: String,
    pub parent_id: Option<String>,
    pub monthly_budget: Option<f64>,
    pub description: Option<String>,
    pub active: bool,
    /// Optional accounting overrides; when omitted they are derived from `type`.
    #[serde(default)]
    pub counts_as_expense: Option<bool>,
    #[serde(default)]
    pub counts_as_income: Option<bool>,
    #[serde(default)]
    pub sort_order: Option<i64>,
    /// Optional planning metadata; when omitted, derived from `type`.
    #[serde(default)]
    pub cost_behavior: Option<String>,
    #[serde(default)]
    pub spending_role: Option<String>,
    #[serde(default)]
    pub is_budgetable: Option<bool>,
}

/// A categorization rule. Mirrors the `categorization_rules` table, plus the
/// target category's name (joined) for convenient display in the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Rule {
    pub id: String,
    pub pattern: String,
    /// One of: contains | starts_with | exact | regex
    pub match_type: String,
    pub category_id: String,
    pub category_name: Option<String>,
    pub priority: i64,
    pub active: bool,
    pub note: Option<String>,
    /// Suggested confidence (0.0–1.0) attached to matches from this rule.
    pub confidence: f64,
    /// Rule provenance: "static" (manual/preconfigured) or "user_correction"
    /// (learned from a correction — Phase 12).
    pub source: String,
    pub created_at: String,
    pub updated_at: String,
    /// Tags this rule assigns to matching transactions (Slice 5).
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Payload from the UI when creating a rule.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRule {
    pub pattern: String,
    pub match_type: String,
    pub category_id: String,
    pub priority: i64,
    pub note: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Payload from the UI when editing a rule.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuleUpdate {
    pub id: String,
    pub pattern: String,
    pub match_type: String,
    pub category_id: String,
    pub priority: i64,
    pub active: bool,
    pub note: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Request from the UI to import a CSV file using a confirmed column mapping.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportRequest {
    pub path: String,
    /// "comma" | "semicolon" | "tab"
    pub delimiter: String,
    pub date_column: usize,
    pub description_column: usize,
    pub amount_column: usize,
    /// "," or "."
    pub decimal_separator: String,
    pub account_name: Option<String>,
    /// Target financial account. Mandatory: an import without it is rejected.
    #[serde(default)]
    pub account_id: Option<String>,
}

/// A row that could not be imported, with the reason why.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InvalidRow {
    /// 1-based data-row number (excludes the header row).
    pub row_number: usize,
    pub reason: String,
}

/// A stored transaction, joined with its category name for display.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Transaction {
    pub id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub r#type: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    pub account_name: Option<String>,
    /// Owning financial account (every transaction has exactly one).
    pub account_id: String,
    /// Tag names on this transaction (Slice 5).
    #[serde(default)]
    pub tags: Vec<String>,
    /// Id of the internal-transfer link this transaction belongs to, if any.
    pub transfer_link_id: Option<String>,
    /// The other side of that transfer.
    pub transfer_partner_id: Option<String>,
    pub transfer_partner_account_id: Option<String>,
    pub source_file: Option<String>,
    pub notes: Option<String>,
    pub ignored: bool,
    // ---- Phase 10 hybrid-categorization fields (populated from Phase 11) ----
    pub normalized_description: Option<String>,
    pub merchant_name: Option<String>,
    pub predicted_category_id: Option<String>,
    /// manual | rule | learned_rule | ml_model | unknown
    pub prediction_source: String,
    pub prediction_confidence: f64,
    pub needs_review: bool,
    pub is_user_confirmed: bool,
    // ---- PayPal CSV enrichment ----
    pub original_description: Option<String>,
    pub enriched_description: Option<String>,
    pub external_source: Option<String>,
    pub external_transaction_id: Option<String>,
    pub enrichment_status: String,
    pub enrichment_confidence: f64,
    // Split enrichment fields (matching-rules update §12).
    pub paypal_article_name: Option<String>,
    pub extracted_bank_merchant: Option<String>,
    pub paypal_related_transaction_id: Option<String>,
    pub enrichment_reason: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

// NOTE: the `category_corrections` and `ml_model_runs` tables are written and
// read entirely via raw SQL (in `corrections.rs` and `ml.rs`); no Rust struct
// mirrors them, so none is defined here. If a typed read model is needed later,
// add it next to the code that uses it rather than leaving an unused struct.

/// Filter criteria for listing transactions. All fields optional/defaulted.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct TransactionFilter {
    /// "YYYY-MM" — restrict to a single month.
    pub month: Option<String>,
    /// "YYYY" — restrict to a whole year (ignored when `month` is set).
    pub year: Option<String>,
    pub category_id: Option<String>,
    /// income | expense | transfer | unknown
    pub tx_type: Option<String>,
    /// Case-insensitive substring match on the description.
    pub search: Option<String>,
    /// Only rows with no category or the Unknown category.
    pub only_uncategorized: bool,
    /// Only rows flagged `needs_review` (the review queue).
    pub only_needs_review: bool,
    /// Include ignored transactions (default false hides them).
    pub include_ignored: bool,
    /// Restrict to one account; None/empty = all accounts (Gesamtübersicht).
    pub account_id: Option<String>,
    /// Only transactions carrying this tag (id).
    #[serde(default)]
    pub tag_id: Option<String>,
}

/// Payload to edit a single transaction's category, note, and ignored flag.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TransactionUpdate {
    pub id: String,
    pub category_id: Option<String>,
    pub note: Option<String>,
    pub ignored: bool,
    /// When true and the category changed, also create a learned rule so
    /// similar future transactions get this category (Phase 12).
    #[serde(default)]
    pub create_learned_rule: bool,
}

/// Payload to manually add a single transaction (Transactions page).
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewTransaction {
    pub date: String,
    pub description: String,
    pub amount: f64,
    pub category_id: Option<String>,
    pub account_name: Option<String>,
    /// Target financial account; defaults to the default account when omitted.
    #[serde(default)]
    pub account_id: Option<String>,
    pub note: Option<String>,
}

/// Result of an import, shown to the user as a summary.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportSummary {
    pub file_name: String,
    pub rows_total: usize,
    pub rows_valid: usize,
    pub rows_imported: usize,
    pub rows_duplicate: usize,
    pub rows_invalid: usize,
    pub rows_categorized: usize,
    pub rows_uncategorized: usize,
    /// A capped sample of invalid rows for display.
    pub invalid_samples: Vec<InvalidRow>,
}
