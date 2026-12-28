//! CSV import — Phase 3: read a file, detect its structure, and return a
//! preview with suggested column mappings. No transactions are written yet;
//! that happens in Phase 4.

use crate::db::{new_id, now_iso};
use crate::models::{ImportRequest, ImportSummary, InvalidRow};
use crate::AppState;
use rusqlite::OptionalExtension;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::path::Path;
use tauri::State;

/// How many data rows to include in the preview.
const PREVIEW_LIMIT: usize = 20;

/// Candidate delimiters, in the order we test them.
const DELIMITERS: &[(char, u8)] = &[(';', b';'), (',', b','), ('\t', b'\t')];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedMapping {
    /// Indices into `headers`, when detected.
    pub date_column: Option<usize>,
    pub description_column: Option<usize>,
    pub amount_column: Option<usize>,
    /// "," or "." — the decimal separator inferred from the amount column.
    pub decimal_separator: String,
    /// True only when all three required columns were detected.
    pub confident: bool,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CsvPreview {
    pub file_name: String,
    /// Human-readable delimiter name: "comma", "semicolon", or "tab".
    pub delimiter: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_data_rows: usize,
    pub detected: DetectedMapping,
}

fn delimiter_name(d: u8) -> &'static str {
    match d {
        b';' => "semicolon",
        b'\t' => "tab",
        _ => "comma",
    }
}

/// Pick the delimiter that appears most often in the first non-empty line.
fn detect_delimiter(text: &str) -> u8 {
    let first_line = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut best = b',';
    let mut best_count = 0usize;
    for (ch, byte) in DELIMITERS {
        let count = first_line.matches(*ch).count();
        if count > best_count {
            best_count = count;
            best = *byte;
        }
    }
    best
}

/// Header keywords (lowercased, matched as substrings) for each field.
const DATE_KEYWORDS: &[&str] = &[
    "date",
    "datum",
    "buchungstag",
    "buchung",
    "valuta",
    "wertstellung",
    "booking",
];
const AMOUNT_KEYWORDS: &[&str] = &["amount", "betrag", "umsatz", "value"];
/// Ordered by preference (strongest first). `Verwendungszweck` (purpose) is the
/// real transaction description; `Buchungstext` is only the booking *type*
/// (e.g. "LASTSCHRIFT", "ÜBERWEISUNG"), so it ranks last.
const DESCRIPTION_KEYWORDS: &[&str] = &[
    "verwendungszweck",
    "description",
    "purpose",
    "reference",
    "beguenstigter",
    "begünstigter",
    "zahlungspflichtiger",
    "counterparty",
    "payee",
    "name",
    "buchungstext",
    "text",
];

fn header_matches(header: &str, keywords: &[&str]) -> bool {
    let h = header.to_lowercase();
    keywords.iter().any(|k| h.contains(k))
}

/// Index of the first (strongest) keyword that matches `header`, or None. A
/// lower index means a stronger preference.
fn header_priority(header: &str, keywords: &[&str]) -> Option<usize> {
    let h = header.to_lowercase();
    keywords.iter().position(|k| h.contains(k))
}

fn looks_like_date(s: &str) -> bool {
    let s = s.trim();
    // DD.MM.YYYY or D.M.YY (German), allowing optional time suffix
    let german = s.split_whitespace().next().unwrap_or("");
    let parts: Vec<&str> = german.split('.').collect();
    if parts.len() == 3 && parts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty()) {
        return true;
    }
    // YYYY-MM-DD (ISO), allowing optional time suffix
    let iso = s.split(['T', ' ']).next().unwrap_or("");
    let iparts: Vec<&str> = iso.split('-').collect();
    if iparts.len() == 3 && iparts[0].len() == 4 && iparts.iter().all(|p| p.chars().all(|c| c.is_ascii_digit()) && !p.is_empty()) {
        return true;
    }
    false
}

fn looks_like_amount(s: &str) -> bool {
    let cleaned: String = s
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '$' && *c != '+')
        .collect();
    if cleaned.is_empty() {
        return false;
    }
    let mut seen_digit = false;
    for c in cleaned.chars() {
        match c {
            '0'..='9' => seen_digit = true,
            '.' | ',' | '-' => {}
            _ => return false,
        }
    }
    seen_digit
}

/// True if the amount-like value uses a comma as its decimal separator
/// (e.g. "1.234,56" or "12,34").
fn uses_comma_decimal(s: &str) -> bool {
    match (s.rfind(','), s.rfind('.')) {
        (Some(c), Some(d)) => c > d, // comma is the rightmost separator
        (Some(c), None) => {
            // comma present, treat as decimal if 1-2 trailing digits
            let after = &s[c + 1..];
            (1..=2).contains(&after.trim().len()) && after.trim().chars().all(|x| x.is_ascii_digit())
        }
        _ => false,
    }
}

/// Share of sample values (non-empty) in a column that satisfy `pred`.
fn column_match_ratio(rows: &[Vec<String>], col: usize, pred: impl Fn(&str) -> bool) -> f64 {
    let mut total = 0usize;
    let mut hits = 0usize;
    for row in rows {
        if let Some(v) = row.get(col) {
            if v.trim().is_empty() {
                continue;
            }
            total += 1;
            if pred(v) {
                hits += 1;
            }
        }
    }
    if total == 0 {
        0.0
    } else {
        hits as f64 / total as f64
    }
}

fn detect_mapping(headers: &[String], rows: &[Vec<String>]) -> DetectedMapping {
    let n = headers.len();

    // 1. Header-name detection (preferred).
    let mut date_column = (0..n).find(|&i| header_matches(&headers[i], DATE_KEYWORDS));
    // Several headers may contain an amount keyword (e.g. German "Betrag" and
    // the usually-empty "Lastschrift Ursprungsbetrag"). Among keyword matches,
    // choose the column whose values actually look like amounts, and ignore
    // empty/non-numeric ones so the real amount column wins.
    let mut amount_column = (0..n)
        .filter(|&i| {
            header_matches(&headers[i], AMOUNT_KEYWORDS)
                && column_match_ratio(rows, i, looks_like_amount) >= 0.6
        })
        .max_by(|&a, &b| {
            column_match_ratio(rows, a, looks_like_amount)
                .partial_cmp(&column_match_ratio(rows, b, looks_like_amount))
                .unwrap()
        });
    // Pick the description by keyword preference, not column order, so
    // `Verwendungszweck` beats `Buchungstext` regardless of position.
    let mut description_column = (0..n)
        .filter(|&i| Some(i) != date_column && Some(i) != amount_column)
        .filter_map(|i| header_priority(&headers[i], DESCRIPTION_KEYWORDS).map(|p| (p, i)))
        .min_by_key(|&(p, _)| p)
        .map(|(_, i)| i);

    // 2. Value-based fallback for anything still missing.
    if date_column.is_none() {
        date_column = (0..n)
            .filter(|&i| Some(i) != amount_column)
            .max_by(|&a, &b| {
                column_match_ratio(rows, a, looks_like_date)
                    .partial_cmp(&column_match_ratio(rows, b, looks_like_date))
                    .unwrap()
            })
            .filter(|&i| column_match_ratio(rows, i, looks_like_date) >= 0.6);
    }
    if amount_column.is_none() {
        amount_column = (0..n)
            .filter(|&i| Some(i) != date_column)
            .max_by(|&a, &b| {
                column_match_ratio(rows, a, looks_like_amount)
                    .partial_cmp(&column_match_ratio(rows, b, looks_like_amount))
                    .unwrap()
            })
            .filter(|&i| column_match_ratio(rows, i, looks_like_amount) >= 0.6);
    }
    if description_column.is_none() {
        // Longest average text, excluding the date/amount columns.
        description_column = (0..n)
            .filter(|&i| Some(i) != date_column && Some(i) != amount_column)
            .max_by_key(|&i| {
                rows.iter()
                    .filter_map(|r| r.get(i))
                    .map(|v| v.trim().len())
                    .sum::<usize>()
            });
    }

    // Decimal separator from the amount column's sample values.
    let decimal_separator = match amount_column {
        Some(col) => {
            let comma = rows
                .iter()
                .filter_map(|r| r.get(col))
                .filter(|v| looks_like_amount(v))
                .any(|v| uses_comma_decimal(v));
            if comma { "," } else { "." }
        }
        None => ".",
    }
    .to_string();

    let confident =
        date_column.is_some() && amount_column.is_some() && description_column.is_some();

    DetectedMapping {
        date_column,
        description_column,
        amount_column,
        decimal_separator,
        confident,
    }
}

/// Read a CSV file and return a preview with suggested column mappings.
#[tauri::command]
pub fn preview_csv(path: String) -> Result<CsvPreview, String> {
    let p = Path::new(&path);
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());

    let bytes = std::fs::read(p).map_err(|e| {
        format!(
            "Could not read the file '{}': {}. Please check that the file exists and is accessible.",
            file_name, e
        )
    })?;
    if bytes.is_empty() {
        return Err("The file is empty. Please choose a CSV file with data.".to_string());
    }
    // Banks sometimes export Latin-1; lossy decoding keeps preview robust.
    let text = String::from_utf8_lossy(&bytes);

    let delimiter = detect_delimiter(&text);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(true)
        .flexible(true)
        .from_reader(text.as_bytes());

    let headers: Vec<String> = reader
        .headers()
        .map_err(|e| format!("The file could not be parsed as CSV: {}", e))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();

    if headers.is_empty() {
        return Err(
            "No columns were found in the file. It may not be a valid CSV.".to_string(),
        );
    }

    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut total_data_rows = 0usize;
    for record in reader.records() {
        let record = record.map_err(|e| format!("Error reading a row: {}", e))?;
        total_data_rows += 1;
        if rows.len() < PREVIEW_LIMIT {
            rows.push(record.iter().map(|f| f.to_string()).collect());
        }
    }

    if total_data_rows == 0 {
        return Err(
            "The file has a header row but no data rows. Please choose a file with transactions."
                .to_string(),
        );
    }

    let detected = detect_mapping(&headers, &rows);

    Ok(CsvPreview {
        file_name,
        delimiter: delimiter_name(delimiter).to_string(),
        headers,
        rows,
        total_data_rows,
        detected,
    })
}

// ---------------------------------------------------------------------------
// Phase 4: normalization + importing transactions
// ---------------------------------------------------------------------------

fn delimiter_byte_from_name(name: &str) -> u8 {
    match name {
        "semicolon" => b';',
        "tab" => b'\t',
        _ => b',',
    }
}

/// Parse a date into ISO `YYYY-MM-DD`. Accepts `DD.MM.YYYY`, `D.M.YY`
/// (2-digit years become 20xx), and `YYYY-MM-DD`, ignoring any time suffix.
fn parse_date(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let token = s.split(['T', ' ']).next().unwrap_or(s).trim();

    let (year, month, day) = if token.contains('.') {
        let p: Vec<&str> = token.split('.').collect();
        if p.len() != 3 {
            return None;
        }
        let day: u32 = p[0].parse().ok()?;
        let month: u32 = p[1].parse().ok()?;
        let mut year: i32 = p[2].parse().ok()?;
        if p[2].len() <= 2 {
            year += 2000;
        }
        (year, month, day)
    } else if token.contains('-') {
        let p: Vec<&str> = token.split('-').collect();
        if p.len() != 3 || p[0].len() != 4 {
            return None;
        }
        let year: i32 = p[0].parse().ok()?;
        let month: u32 = p[1].parse().ok()?;
        let day: u32 = p[2].parse().ok()?;
        (year, month, day)
    } else {
        return None;
    };

    chrono::NaiveDate::from_ymd_opt(year, month, day).map(|d| d.format("%Y-%m-%d").to_string())
}

/// Parse a monetary amount into a signed f64. Handles a configurable decimal
/// separator, thousands separators, currency symbols, and a leading or
/// trailing minus sign. Negative = expense, positive = income.
fn parse_amount(raw: &str, decimal_sep: &str) -> Option<f64> {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '$' && *c != '+')
        .collect();
    if s.is_empty() {
        return None;
    }
    let negative = s.contains('-');
    s = s.replace('-', "");
    if decimal_sep == "," {
        s = s.replace('.', ""); // thousands separator
        s = s.replace(',', "."); // decimal separator
    } else {
        s = s.replace(',', ""); // thousands separator
    }
    let mut val: f64 = s.parse().ok()?;
    if negative {
        val = -val;
    }
    Some(val)
}

/// Clean a description: trim and collapse internal whitespace. Deliberately
/// light — we don't strip content, to avoid merging distinct transactions.
fn normalize_description(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Stable duplicate-detection hash from normalized values.
fn row_hash(date: &str, amount: f64, normalized_desc_lower: &str, account: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(date.as_bytes());
    hasher.update(format!("{:.2}", amount).as_bytes());
    hasher.update(normalized_desc_lower.as_bytes());
    hasher.update(account.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Duplicate hash scoped to one account. The legacy (account-less) hash is kept
/// as-is for rows that existed before multi-account support; new rows store this
/// salted variant so identical rows on two accounts never collide on the global
/// UNIQUE(source_row_hash). Duplicate *detection* checks both forms within the
/// target account (see [`is_duplicate_in_account`]).
pub(crate) fn account_scoped_hash(legacy_hash: &str, account_id: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(legacy_hash.as_bytes());
    hasher.update(b"|account:");
    hasher.update(account_id.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn is_duplicate_in_account(
    conn: &rusqlite::Connection,
    account_id: &str,
    legacy_hash: &str,
    scoped_hash: &str,
) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM transactions
                       WHERE account_id = ?1 AND source_row_hash IN (?2, ?3))",
        rusqlite::params![account_id, legacy_hash, scoped_hash],
        |r| r.get::<_, i64>(0),
    )
    .map(|n| n != 0)
}

/// Transaction type derived from the signed amount. Transfers/ignored are
/// determined later via category assignment.
fn tx_type(amount: f64) -> &'static str {
    if amount > 0.0 {
        "income"
    } else if amount < 0.0 {
        "expense"
    } else {
        "unknown"
    }
}

/// Import a CSV file into the transactions table using a confirmed mapping.
/// Skips duplicates (by stable row hash), reports invalid rows, records an
/// import batch, and applies the categorization pipeline (rules, then the local
/// ML classifier as a fallback when enabled and trained).
#[tauri::command]
pub fn import_transactions(
    state: State<AppState>,
    req: ImportRequest,
) -> Result<ImportSummary, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    let model = state.ml.lock().map_err(|e| e.to_string())?;
    let ml_ctx = if crate::ml::ml_enabled(&conn) {
        model
            .as_ref()
            .map(|m| (m, crate::ml::ml_threshold(&conn)))
    } else {
        None
    };
    import_csv_with_ml(&mut conn, &req, ml_ctx)
}

/// Core import logic without ML (used by tests).
#[cfg(test)]
fn import_csv(
    conn: &mut rusqlite::Connection,
    req: &ImportRequest,
) -> Result<ImportSummary, String> {
    let mut req = req.clone();
    if req.account_id.is_none() {
        req.account_id = Some(
            crate::migrations::ensure_default_account(conn).map_err(|e| e.to_string())?,
        );
    }
    import_csv_with_ml(conn, &req, None)
}

/// Core import logic, separated from the Tauri/state glue so it can be tested
/// directly. `ml` supplies the trained model + auto-assign threshold when the
/// classifier is enabled.
fn import_csv_with_ml(
    conn: &mut rusqlite::Connection,
    req: &ImportRequest,
    ml: Option<(&crate::ml::MlModel, f64)>,
) -> Result<ImportSummary, String> {
    let p = Path::new(&req.path);
    let file_name = p
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| req.path.clone());

    let bytes = std::fs::read(p)
        .map_err(|e| format!("Could not read the file '{}': {}.", file_name, e))?;
    if bytes.is_empty() {
        return Err("The file is empty. Please choose a CSV file with data.".to_string());
    }
    let text = String::from_utf8_lossy(&bytes);
    let delimiter = delimiter_byte_from_name(&req.delimiter);

    let mut reader = csv::ReaderBuilder::new()
        .delimiter(delimiter)
        .has_headers(true)
        .flexible(true)
        .from_reader(text.as_bytes());
    reader
        .headers()
        .map_err(|e| format!("The file could not be parsed as CSV: {}", e))?;

    let account = req.account_name.clone().unwrap_or_default();
    let account_id = req
        .account_id
        .as_deref()
        .filter(|a| !a.is_empty())
        .ok_or_else(|| "Please choose the account this file belongs to before importing.".to_string())?
        .to_string();
    let account_ok: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1 AND is_archived = 0)",
            [&account_id],
            |r| r.get::<_, i64>(0),
        )
        .map_err(|e| format!("Database error: {}", e))?
        != 0;
    if !account_ok {
        return Err("The chosen account does not exist or is archived.".to_string());
    }
    let max_col = req
        .date_column
        .max(req.description_column)
        .max(req.amount_column);

    let mut rows_total = 0usize;
    let mut rows_valid = 0usize;
    let mut rows_imported = 0usize;
    let mut rows_duplicate = 0usize;
    let mut rows_categorized = 0usize;
    let mut rows_uncategorized = 0usize;
    let mut invalid: Vec<InvalidRow> = Vec::new();

    let now = now_iso();
    let db_tx = conn
        .transaction()
        .map_err(|e| format!("Database error: {}", e))?;

    // Load active categorization rules once for the whole import.
    let ruleset = crate::categorization::load_ruleset(&db_tx)?;
    {
        let mut stmt = db_tx
            .prepare(
                "INSERT OR IGNORE INTO transactions
                 (id, date, description, original_description, normalized_description, amount, type, category_id,
                  predicted_category_id, prediction_source, prediction_confidence, needs_review,
                  is_user_confirmed, account_name, source_file, source_row_hash, notes, ignored,
                  created_at, updated_at, account_id)
                 VALUES (?1, ?2, ?3, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 0, ?12, ?13, ?14, NULL, ?15, ?16, ?16, ?17)",
            )
            .map_err(|e| format!("Database error: {}", e))?;

        for record in reader.records() {
            rows_total += 1;
            let record = match record {
                Ok(r) => r,
                Err(e) => {
                    invalid.push(InvalidRow {
                        row_number: rows_total,
                        reason: format!("Could not read row: {}", e),
                    });
                    continue;
                }
            };
            if record.len() <= max_col {
                invalid.push(InvalidRow {
                    row_number: rows_total,
                    reason: "Row has fewer columns than the mapping expects.".to_string(),
                });
                continue;
            }

            let date = match parse_date(&record[req.date_column]) {
                Some(d) => d,
                None => {
                    invalid.push(InvalidRow {
                        row_number: rows_total,
                        reason: format!("Invalid date: '{}'", record[req.date_column].trim()),
                    });
                    continue;
                }
            };
            let amount = match parse_amount(&record[req.amount_column], &req.decimal_separator) {
                Some(a) => a,
                None => {
                    invalid.push(InvalidRow {
                        row_number: rows_total,
                        reason: format!("Invalid amount: '{}'", record[req.amount_column].trim()),
                    });
                    continue;
                }
            };
            let description = normalize_description(&record[req.description_column]);
            rows_valid += 1;

            // Run the rule pipeline; if nothing matched and ML is enabled, fall
            // back to the local classifier (only auto-assigns above threshold).
            let mut prediction = ruleset.predict(&description);
            crate::categorization::apply_ml_fallback(&mut prediction, &description, amount, ml);
            let category_id = prediction.assigned_category_id.clone();
            let ignored: i64 = prediction.ignored as i64;

            let legacy_hash = row_hash(&date, amount, &description.to_lowercase(), &account);
            let hash = account_scoped_hash(&legacy_hash, &account_id);
            if is_duplicate_in_account(&db_tx, &account_id, &legacy_hash, &hash)
                .map_err(|e| format!("Database error: {}", e))?
            {
                rows_duplicate += 1;
                continue;
            }
            let account_opt: Option<&str> = if account.is_empty() {
                None
            } else {
                Some(account.as_str())
            };
            let changed = stmt
                .execute(rusqlite::params![
                    new_id(),
                    date,
                    description,
                    crate::categorization::normalize_text(&description),
                    amount,
                    tx_type(amount),
                    category_id,
                    prediction.predicted_category_id,
                    prediction.source,
                    prediction.confidence,
                    prediction.needs_review as i64,
                    account_opt,
                    file_name,
                    hash,
                    ignored,
                    now,
                    account_id,
                ])
                .map_err(|e| format!("Database error: {}", e))?;
            if changed == 0 {
                rows_duplicate += 1;
            } else {
                rows_imported += 1;
                if prediction.predicted_category_id.is_some() {
                    rows_categorized += 1;
                } else {
                    rows_uncategorized += 1;
                }
            }
        }
    }

    crate::tags::sync_rule_tags(&db_tx, None)?;
    db_tx
        .execute(
            "INSERT INTO import_batches (id, file_name, imported_at, rows_total, rows_imported, rows_duplicate, rows_invalid, account_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            rusqlite::params![
                new_id(),
                file_name,
                now,
                rows_total as i64,
                rows_imported as i64,
                rows_duplicate as i64,
                invalid.len() as i64,
                account_id,
            ],
        )
        .map_err(|e| format!("Database error: {}", e))?;
    db_tx
        .commit()
        .map_err(|e| format!("Database error: {}", e))?;

    let invalid_samples: Vec<InvalidRow> = invalid.iter().take(10).cloned().collect();
    Ok(ImportSummary {
        file_name,
        rows_total,
        rows_valid,
        rows_imported,
        rows_duplicate,
        rows_invalid: invalid.len(),
        rows_categorized,
        rows_uncategorized,
        invalid_samples,
    })
}

// ---------------------------------------------------------------------------
// Import history + moving rows between accounts
// ---------------------------------------------------------------------------

#[derive(Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportBatchRow {
    pub id: String,
    pub file_name: String,
    pub imported_at: String,
    pub rows_total: i64,
    pub rows_imported: i64,
    pub rows_duplicate: i64,
    pub rows_invalid: i64,
    pub account_id: Option<String>,
    pub account_name: Option<String>,
}

fn list_import_batches_core(conn: &rusqlite::Connection) -> Result<Vec<ImportBatchRow>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT b.id, b.file_name, b.imported_at, b.rows_total, b.rows_imported,
                    b.rows_duplicate, b.rows_invalid, b.account_id, a.name
             FROM import_batches b LEFT JOIN accounts a ON a.id = b.account_id
             WHERE acct_ok(b.account_id)
             ORDER BY b.imported_at DESC LIMIT 200",
        )
        .map_err(|e| format!("Database error: {}", e))?;
    let rows = stmt
        .query_map([], |r| {
            Ok(ImportBatchRow {
                id: r.get(0)?,
                file_name: r.get(1)?,
                imported_at: r.get(2)?,
                rows_total: r.get(3)?,
                rows_imported: r.get(4)?,
                rows_duplicate: r.get(5)?,
                rows_invalid: r.get(6)?,
                account_id: r.get(7)?,
                account_name: r.get(8)?,
            })
        })
        .map_err(|e| format!("Database error: {}", e))?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|e| format!("Database error: {}", e))?;
    Ok(rows)
}

#[tauri::command]
pub fn list_import_batches(
    state: State<AppState>,
    account_id: Option<String>,
) -> Result<Vec<ImportBatchRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    list_import_batches_core(&conn)
}

/// Move transactions to another account. All-or-nothing: if any row would
/// collide with an identical row already on the target account, nothing moves.
/// Each moved row gets its duplicate hash re-scoped to the target account so
/// re-importing the same file later is still recognized there.
pub(crate) fn move_ids_to_account(
    conn: &mut rusqlite::Connection,
    ids: &[String],
    target: &str,
) -> Result<usize, String> {
    let db_err = |e: rusqlite::Error| format!("Database error: {}", e);
    let tx = conn.transaction().map_err(db_err)?;
    let ok: bool = tx
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM accounts WHERE id = ?1 AND is_archived = 0)",
            [target],
            |r| r.get::<_, i64>(0),
        )
        .map_err(db_err)?
        != 0;
    if !ok {
        return Err("The target account does not exist or is archived.".to_string());
    }
    let mut moved = 0usize;
    let mut conflicts = 0usize;
    for id in ids {
        let row: Option<(String, f64, String, Option<String>, String)> = tx
            .query_row(
                "SELECT date, amount, COALESCE(original_description, description), account_name, account_id
                 FROM transactions WHERE id = ?1",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .optional()
            .map_err(db_err)?;
        let Some((date, amount, desc, acct_name, current)) = row else { continue };
        if current == target {
            continue;
        }
        let partner_on_target: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM transfer_links l JOIN transactions p
                    ON p.id = CASE WHEN l.out_transaction_id = ?1 THEN l.in_transaction_id ELSE l.out_transaction_id END
                  WHERE (l.out_transaction_id = ?1 OR l.in_transaction_id = ?1) AND p.account_id = ?2)",
                rusqlite::params![id, target],
                |r| r.get::<_, i64>(0),
            )
            .map_err(db_err)?
            != 0;
        if partner_on_target {
            return Err("A transfer's two sides cannot end up on the same account. Unlink the transfer first; nothing was moved.".to_string());
        }
        let desc = normalize_description(&desc).to_lowercase();
        let legacy = row_hash(&date, amount, &desc, acct_name.as_deref().unwrap_or(""));
        let scoped = account_scoped_hash(&legacy, target);
        if is_duplicate_in_account(&tx, target, &legacy, &scoped).map_err(db_err)? {
            conflicts += 1;
            continue;
        }
        tx.execute(
            "UPDATE transactions SET account_id = ?1, source_row_hash = ?2, updated_at = ?3 WHERE id = ?4",
            rusqlite::params![target, scoped, now_iso(), id],
        )
        .map_err(db_err)?;
        moved += 1;
    }
    if conflicts > 0 {
        return Err(format!(
            "{conflicts} transaction(s) already exist on the target account; nothing was moved."
        ));
    }
    tx.commit().map_err(db_err)?;
    Ok(moved)
}

fn move_batch_core(
    conn: &mut rusqlite::Connection,
    batch_id: &str,
    target: &str,
) -> Result<usize, String> {
    let (file, at): (String, String) = conn
        .query_row(
            "SELECT file_name, imported_at FROM import_batches WHERE id = ?1",
            [batch_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|_| "Import batch not found.".to_string())?;
    // Rows of a batch share its file name and the exact import timestamp.
    let ids: Vec<String> = {
        let mut stmt = conn
            .prepare("SELECT id FROM transactions WHERE source_file = ?1 AND created_at = ?2")
            .map_err(|e| format!("Database error: {}", e))?;
        let v = stmt
            .query_map(rusqlite::params![file, at], |r| r.get::<_, String>(0))
            .map_err(|e| format!("Database error: {}", e))?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|e| format!("Database error: {}", e))?;
        v
    };
    let moved = move_ids_to_account(conn, &ids, target)?;
    conn.execute(
        "UPDATE import_batches SET account_id = ?1 WHERE id = ?2",
        rusqlite::params![target, batch_id],
    )
    .map_err(|e| format!("Database error: {}", e))?;
    Ok(moved)
}

#[tauri::command]
pub fn move_transactions_to_account(
    state: State<AppState>,
    ids: Vec<String>,
    account_id: String,
) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    move_ids_to_account(&mut conn, &ids, &account_id)
}

#[tauri::command]
pub fn move_import_batch_to_account(
    state: State<AppState>,
    batch_id: String,
    account_id: String,
) -> Result<usize, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    move_batch_core(&mut conn, &batch_id, &account_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_iso_and_german_dates() {
        assert!(looks_like_date("2026-06-01"));
        assert!(looks_like_date("31.05.2026"));
        assert!(looks_like_date("2026-06-01T10:00:00"));
        assert!(!looks_like_date("REWE"));
        assert!(!looks_like_date("12.34"));
    }

    #[test]
    fn detects_amounts() {
        assert!(looks_like_amount("-42,35"));
        assert!(looks_like_amount("1.234,56"));
        assert!(looks_like_amount("2000.00"));
        assert!(looks_like_amount("12,34 €"));
        assert!(!looks_like_amount("REWE"));
        assert!(!looks_like_amount(""));
    }

    #[test]
    fn detects_comma_decimals() {
        assert!(uses_comma_decimal("12,34"));
        assert!(uses_comma_decimal("1.234,56"));
        assert!(!uses_comma_decimal("12.34"));
        assert!(!uses_comma_decimal("1,234.56"));
    }

    #[test]
    fn detects_delimiter_semicolon() {
        assert_eq!(detect_delimiter("a;b;c\n1;2;3"), b';');
        assert_eq!(detect_delimiter("a,b,c\n1,2,3"), b',');
    }

    #[test]
    fn maps_simple_english_headers() {
        let headers = vec!["Date".to_string(), "Description".to_string(), "Amount".to_string()];
        let rows = vec![
            vec!["2026-06-01".into(), "Salary".into(), "2000.00".into()],
            vec!["2026-06-02".into(), "REWE".into(), "-42.35".into()],
        ];
        let m = detect_mapping(&headers, &rows);
        assert_eq!(m.date_column, Some(0));
        assert_eq!(m.description_column, Some(1));
        assert_eq!(m.amount_column, Some(2));
        assert!(m.confident);
    }

    #[test]
    fn amount_detection_skips_empty_ursprungsbetrag() {
        // Regression: "Lastschrift Ursprungsbetrag" contains "betrag" but is
        // empty for normal EUR direct debits; the real "Betrag" column must win.
        let headers = vec![
            "Buchungstag".to_string(),
            "Verwendungszweck".to_string(),
            "Lastschrift Ursprungsbetrag".to_string(),
            "Betrag".to_string(),
        ];
        let rows = vec![
            vec!["01.05.2026".into(), "REWE SAGT DANKE".into(), "".into(), "-12,34".into()],
            vec!["02.05.2026".into(), "ALDI SUED".into(), "".into(), "-5,00".into()],
        ];
        let m = detect_mapping(&headers, &rows);
        assert_eq!(m.amount_column, Some(3)); // Betrag, not the empty col 2
        assert_eq!(m.date_column, Some(0));
        assert_eq!(m.decimal_separator, ",");
        assert!(m.confident);
    }

    #[test]
    fn description_prefers_verwendungszweck_over_buchungstext() {
        // Buchungstext (booking type) comes first in the file but is the wrong
        // description; Verwendungszweck (purpose) must win.
        let headers = vec![
            "Buchungstag".to_string(),
            "Buchungstext".to_string(),
            "Verwendungszweck".to_string(),
            "Betrag".to_string(),
        ];
        let rows = vec![
            vec!["01.05.2026".into(), "LASTSCHRIFT".into(), "REWE SAGT DANKE".into(), "-12,34".into()],
            vec!["02.05.2026".into(), "GUTSCHRIFT".into(), "GEHALT MAI".into(), "2000,00".into()],
        ];
        let m = detect_mapping(&headers, &rows);
        assert_eq!(m.description_column, Some(2)); // Verwendungszweck, not Buchungstext (1)
        assert_eq!(m.amount_column, Some(3));
        assert_eq!(m.date_column, Some(0));
    }

    fn sample(name: &str) -> String {
        format!("{}/../test-data/{}", env!("CARGO_MANIFEST_DIR"), name)
    }

    fn request_for(name: &str, delimiter: &str, decimal: &str) -> ImportRequest {
        ImportRequest {
            path: sample(name),
            delimiter: delimiter.to_string(),
            date_column: 0,
            description_column: 1,
            amount_column: 2,
            decimal_separator: decimal.to_string(),
            account_name: None,
            account_id: None,
        }
    }

    fn fresh_db() -> rusqlite::Connection {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        conn
    }

    #[test]
    fn imports_rows_and_skips_duplicates_on_reimport() {
        let mut conn = fresh_db();
        let req = request_for("sample.csv", "comma", ".");

        let first = import_csv(&mut conn, &req).unwrap();
        assert_eq!(first.rows_total, 6);
        assert_eq!(first.rows_valid, 6);
        assert_eq!(first.rows_imported, 6);
        assert_eq!(first.rows_duplicate, 0);
        assert_eq!(first.rows_invalid, 0);

        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 6);

        // Re-importing the same file imports nothing new.
        let second = import_csv(&mut conn, &req).unwrap();
        assert_eq!(second.rows_imported, 0);
        assert_eq!(second.rows_duplicate, 6);
        let count2: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count2, 6);
    }

    #[test]
    fn import_sets_signed_amounts_and_types() {
        let mut conn = fresh_db();
        import_csv(&mut conn, &request_for("sample.csv", "comma", ".")).unwrap();

        // Salary June is income (+2000), REWE is expense (-42.35).
        let salary: (f64, String) = conn
            .query_row(
                "SELECT amount, type FROM transactions WHERE description = 'Salary June'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(salary.0, 2000.0);
        assert_eq!(salary.1, "income");

        let rewe: (f64, String) = conn
            .query_row(
                "SELECT amount, type FROM transactions WHERE description = 'REWE SAGT DANKE'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(rewe.0, -42.35);
        assert_eq!(rewe.1, "expense");
    }

    #[test]
    fn import_applies_rules_and_unknown_fallback() {
        let conn = rusqlite::Connection::open_in_memory().unwrap();
        crate::db::run_migrations(&conn).unwrap();
        crate::db::seed_default_categories(&conn).unwrap();

        // Rule: description containing NETFLIX -> Subscriptions.
        let subs: String = conn
            .query_row("SELECT id FROM categories WHERE name='Subscriptions'", [], |r| r.get(0))
            .unwrap();
        let now = now_iso();
        conn.execute(
            "INSERT INTO categorization_rules (id, pattern, match_type, category_id, priority, active, note, created_at, updated_at)
             VALUES (?1, 'NETFLIX', 'contains', ?2, 100, 1, NULL, ?3, ?3)",
            rusqlite::params![new_id(), subs, now],
        )
        .unwrap();

        let mut conn = conn;
        let summary = import_csv(&mut conn, &request_for("sample.csv", "comma", ".")).unwrap();
        assert_eq!(summary.rows_imported, 6);
        assert_eq!(summary.rows_categorized, 1); // NETFLIX
        assert_eq!(summary.rows_uncategorized, 5);

        // NETFLIX row got Subscriptions; an unmatched row fell back to Unknown.
        let netflix_cat: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='NETFLIX'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(netflix_cat, subs);

        let unknown: String = conn
            .query_row("SELECT id FROM categories WHERE name='Unknown'", [], |r| r.get(0))
            .unwrap();
        let salary_cat: String = conn
            .query_row(
                "SELECT category_id FROM transactions WHERE description='Salary June'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(salary_cat, unknown);

        // Phase 11: the rule-matched row is auto-assigned (source=rule, no
        // review); the unmatched row is flagged for review (source=unknown).
        let (nsrc, nreview): (String, i64) = conn
            .query_row(
                "SELECT prediction_source, needs_review FROM transactions WHERE description='NETFLIX'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(nsrc, "rule");
        assert_eq!(nreview, 0);

        let (ssrc, sreview): (String, i64) = conn
            .query_row(
                "SELECT prediction_source, needs_review FROM transactions WHERE description='Salary June'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(ssrc, "unknown");
        assert_eq!(sreview, 1);
    }

    #[test]
    fn invalid_rows_are_reported_not_imported() {
        let dir = std::env::temp_dir();
        let path = dir.join("lft_invalid_test.csv");
        std::fs::write(
            &path,
            "Date,Description,Amount\n\
             2026-06-01,Good Row,10.00\n\
             notadate,Bad Date,5.00\n\
             2026-06-03,Bad Amount,abc\n",
        )
        .unwrap();

        let req = ImportRequest {
            path: path.to_string_lossy().to_string(),
            delimiter: "comma".to_string(),
            date_column: 0,
            description_column: 1,
            amount_column: 2,
            decimal_separator: ".".to_string(),
            account_name: None,
            account_id: None,
        };

        let mut conn = fresh_db();
        let summary = import_csv(&mut conn, &req).unwrap();
        assert_eq!(summary.rows_total, 3);
        assert_eq!(summary.rows_imported, 1);
        assert_eq!(summary.rows_invalid, 2);
        assert_eq!(summary.invalid_samples.len(), 2);
        assert_eq!(summary.invalid_samples[0].row_number, 2);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn german_file_imports_with_comma_decimals() {
        let mut conn = fresh_db();
        let summary =
            import_csv(&mut conn, &request_for("sample_de.csv", "semicolon", ",")).unwrap();
        assert_eq!(summary.rows_imported, 6);
        let gehalt: f64 = conn
            .query_row(
                "SELECT amount FROM transactions WHERE description = 'Gehalt Juni'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(gehalt, 2000.0);
    }

    #[test]
    fn previews_english_comma_file() {
        let p = preview_csv(sample("sample.csv")).expect("preview should succeed");
        assert_eq!(p.delimiter, "comma");
        assert_eq!(p.headers, vec!["Date", "Description", "Amount"]);
        assert_eq!(p.total_data_rows, 6);
        assert!(p.detected.confident);
        assert_eq!(p.detected.date_column, Some(0));
        assert_eq!(p.detected.description_column, Some(1));
        assert_eq!(p.detected.amount_column, Some(2));
        assert_eq!(p.detected.decimal_separator, ".");
    }

    #[test]
    fn parses_dates_to_iso() {
        assert_eq!(parse_date("2026-06-01").as_deref(), Some("2026-06-01"));
        assert_eq!(parse_date("01.06.2026").as_deref(), Some("2026-06-01"));
        assert_eq!(parse_date("1.6.26").as_deref(), Some("2026-06-01"));
        assert_eq!(parse_date("2026-06-01T10:00:00").as_deref(), Some("2026-06-01"));
        assert_eq!(parse_date("31.02.2026"), None); // invalid day
        assert_eq!(parse_date("not a date"), None);
        assert_eq!(parse_date(""), None);
    }

    #[test]
    fn parses_amounts_with_either_separator() {
        assert_eq!(parse_amount("2000.00", "."), Some(2000.00));
        assert_eq!(parse_amount("-42,35", ","), Some(-42.35));
        assert_eq!(parse_amount("1.234,56", ","), Some(1234.56));
        assert_eq!(parse_amount("1,234.56", "."), Some(1234.56));
        assert_eq!(parse_amount("12,34 €", ","), Some(12.34));
        assert_eq!(parse_amount("", "."), None);
        assert_eq!(parse_amount("abc", "."), None);
    }

    #[test]
    fn normalizes_description() {
        assert_eq!(normalize_description("  REWE   SAGT  DANKE "), "REWE SAGT DANKE");
    }

    #[test]
    fn row_hash_is_stable_and_distinguishes() {
        let a = row_hash("2026-06-01", -42.35, "rewe sagt danke", "");
        let b = row_hash("2026-06-01", -42.35, "rewe sagt danke", "");
        let c = row_hash("2026-06-01", -42.36, "rewe sagt danke", "");
        assert_eq!(a, b);
        assert_ne!(a, c);
    }

    #[test]
    fn previews_german_semicolon_file() {
        let p = preview_csv(sample("sample_de.csv")).expect("preview should succeed");
        assert_eq!(p.delimiter, "semicolon");
        assert_eq!(p.total_data_rows, 6);
        assert!(p.detected.confident);
        assert_eq!(p.detected.date_column, Some(0)); // Buchungstag
        assert_eq!(p.detected.description_column, Some(1)); // Verwendungszweck
        assert_eq!(p.detected.amount_column, Some(2)); // Betrag
        assert_eq!(p.detected.decimal_separator, ",");
    }

    fn second_account(conn: &rusqlite::Connection, name: &str) -> String {
        let id = new_id();
        conn.execute(
            "INSERT INTO accounts (id, name, type, currency, opening_balance, current_balance, created_at, updated_at)
             VALUES (?1, ?2, 'checking', 'EUR', 0, 0, ?3, ?3)",
            rusqlite::params![id, name, now_iso()],
        )
        .unwrap();
        id
    }

    fn count_tx(conn: &rusqlite::Connection, account: &str) -> i64 {
        conn.query_row("SELECT COUNT(*) FROM transactions WHERE account_id = ?1", [account], |r| r.get(0))
            .unwrap()
    }

    #[test]
    fn import_requires_an_account() {
        let mut conn = fresh_db();
        let req = request_for("sample.csv", "comma", ".");
        let err = import_csv_with_ml(&mut conn, &req, None).unwrap_err();
        assert!(err.contains("choose the account"), "{err}");
        let n: i64 = conn.query_row("SELECT COUNT(*) FROM transactions", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
    }

    #[test]
    fn same_rows_into_two_accounts_are_not_false_duplicates() {
        let mut conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = second_account(&conn, "Zweitkonto");
        let mut req = request_for("sample.csv", "comma", ".");
        req.account_id = Some(a.clone());
        let first = import_csv_with_ml(&mut conn, &req, None).unwrap();
        req.account_id = Some(b.clone());
        let second = import_csv_with_ml(&mut conn, &req, None).unwrap();
        assert_eq!(second.rows_imported, first.rows_imported);
        assert_eq!(second.rows_duplicate, 0);
        assert_eq!(count_tx(&conn, &a), count_tx(&conn, &b));
        // Re-importing into the same account is still a duplicate.
        let again = import_csv_with_ml(&mut conn, &req, None).unwrap();
        assert_eq!(again.rows_imported, 0);
        assert_eq!(again.rows_duplicate, first.rows_imported as usize + 0 * 1);
        // Batches remember their account.
        let batch_accounts: Vec<String> = conn
            .prepare("SELECT account_id FROM import_batches ORDER BY imported_at")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(batch_accounts.len(), 3);
        assert!(batch_accounts.contains(&a) && batch_accounts.contains(&b));
    }

    #[test]
    fn legacy_hash_rows_still_dedupe_in_their_account() {
        let mut conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let mut req = request_for("sample.csv", "comma", ".");
        req.account_id = Some(a.clone());
        import_csv_with_ml(&mut conn, &req, None).unwrap();
        // Rewrite stored hashes to the pre-upgrade (account-less) form.
        let rows: Vec<(String, String, f64, String)> = conn
            .prepare("SELECT id, date, amount, description FROM transactions")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        for (id, date, amount, desc) in &rows {
            let h = row_hash(date, *amount, &desc.to_lowercase(), "");
            conn.execute("UPDATE transactions SET source_row_hash = ?1 WHERE id = ?2", rusqlite::params![h, id]).unwrap();
        }
        let again = import_csv_with_ml(&mut conn, &req, None).unwrap();
        assert_eq!(again.rows_imported, 0, "old rows must still count as duplicates");
    }

    #[test]
    fn moving_a_batch_moves_rows_and_rescopes_hashes() {
        let mut conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = second_account(&conn, "Zweitkonto");
        let mut req = request_for("sample.csv", "comma", ".");
        req.account_id = Some(a.clone());
        let s = import_csv_with_ml(&mut conn, &req, None).unwrap();
        let batch = list_import_batches_core(&conn).unwrap().remove(0);
        let moved = move_batch_core(&mut conn, &batch.id, &b).unwrap();
        assert_eq!(moved, s.rows_imported);
        assert_eq!(count_tx(&conn, &a), 0);
        assert_eq!(count_tx(&conn, &b) as usize, s.rows_imported);
        assert_eq!(list_import_batches_core(&conn).unwrap()[0].account_id.as_deref(), Some(b.as_str()));
        // Re-import into the new account is recognised; into the old one it is fresh.
        req.account_id = Some(b.clone());
        assert_eq!(import_csv_with_ml(&mut conn, &req, None).unwrap().rows_imported, 0);
        req.account_id = Some(a.clone());
        assert_eq!(import_csv_with_ml(&mut conn, &req, None).unwrap().rows_imported, s.rows_imported);
    }

    #[test]
    fn move_refuses_on_conflict_and_changes_nothing() {
        let mut conn = fresh_db();
        let a = crate::migrations::ensure_default_account(&conn).unwrap();
        let b = second_account(&conn, "Zweitkonto");
        let mut req = request_for("sample.csv", "comma", ".");
        req.account_id = Some(a.clone());
        import_csv_with_ml(&mut conn, &req, None).unwrap();
        req.account_id = Some(b.clone());
        import_csv_with_ml(&mut conn, &req, None).unwrap();
        let ids: Vec<String> = conn
            .prepare("SELECT id FROM transactions WHERE account_id = ?1")
            .unwrap()
            .query_map([&a], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        let before = count_tx(&conn, &a);
        let err = move_ids_to_account(&mut conn, &ids, &b).unwrap_err();
        assert!(err.contains("nothing was moved"), "{err}");
        assert_eq!(count_tx(&conn, &a), before);
    }
}
