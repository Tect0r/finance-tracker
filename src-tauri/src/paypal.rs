//! PayPal CSV enrichment import.
//!
//! Bank CSVs create transactions. A PayPal activity export does NOT create new
//! spending rows — instead each PayPal row is matched to an existing "PAYPAL …"
//! bank transaction and enriches it with a readable merchant/description so
//! categorization rules have better text to work with. The original bank
//! description is never changed.

use crate::db::{new_id, now_iso};
use crate::AppState;
use chrono::NaiveDate;
use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
use tauri::State;

use crate::db::db_err;

const PREVIEW_LIMIT: usize = 20;
const DELIMITERS: &[(char, u8)] = &[(',', b','), (';', b';'), ('\t', b'\t')];

const AUTO_MATCH_THRESHOLD: f64 = 0.85;
const CANDIDATE_THRESHOLD: f64 = 0.60;
/// How far apart a bank booking and a PayPal date may be to even be considered.
/// Wider than the 7-day scoring tier because real bank exports book PayPal
/// direct-debits up to a few weeks after the PayPal date; the date *scoring*
/// (1/3/7-day tiers) still rewards proximity, so far-apart pairs only match when
/// the amount is exact and the candidate is unique.
const MATCH_WINDOW_DAYS: i64 = 31;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaypalMapping {
    pub date: Option<usize>,
    pub name: Option<usize>,
    pub r#type: Option<usize>,
    pub status: Option<usize>,
    pub currency: Option<usize>,
    pub gross: Option<usize>,
    pub fee: Option<usize>,
    pub net: Option<usize>,
    pub transaction_id: Option<usize>,
    /// "Zugehöriger Transaktionscode" — links a currency-conversion row to its
    /// original payment (spec §4).
    pub related_transaction_id: Option<usize>,
    /// "Auswirkung auf Guthaben" — Soll/Haben/Memo. Used to drop technical rows
    /// and pick canonical debit rows (spec §1/§2).
    pub balance_impact: Option<usize>,
    /// "Bankreferenz" — the bank reference number a `Bankgutschrift` row carries.
    /// It is the leading number in the bank Verwendungszweck and the primary,
    /// deterministic match key (ground-truth update §7/§8/§9).
    pub bank_reference: Option<usize>,
    pub description: Option<usize>,
    /// "Betreff" — the PayPal subject line, used as an article fallback (§11).
    pub subject: Option<usize>,
    /// "Hinweis" — the PayPal note, used as an article fallback (§11).
    pub note: Option<usize>,
    pub valid: bool,
    pub missing: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaypalPreview {
    pub file_name: String,
    pub delimiter: String,
    pub headers: Vec<String>,
    pub rows: Vec<Vec<String>>,
    pub total_data_rows: usize,
    pub detected: PaypalMapping,
}

#[derive(Debug, Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct BankRef {
    pub id: String,
    pub date: String,
    pub description: String,
    pub amount: f64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaypalMatchRow {
    pub id: String,
    pub paypal_date: String,
    pub paypal_name: Option<String>,
    pub paypal_article_name: Option<String>,
    pub paypal_type: Option<String>,
    pub paypal_amount: f64,
    pub paypal_transaction_id: Option<String>,
    pub match_status: String,
    pub match_confidence: f64,
    pub match_reason: String,
    /// How the match was made: "bank_reference" (deterministic, §9), "fuzzy"
    /// (fallback, §10), "manual", or "none".
    pub match_source: String,
    pub matched_transaction_id: Option<String>,
    pub bank: Option<BankRef>,
    /// Merchant extracted from the matched bank row's Verwendungszweck (§6).
    pub bank_merchant: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaypalImportResult {
    pub import_id: String,
    pub row_count: usize,
    pub matched_count: usize,
    /// Of `matched_count`, how many were deterministic Bankreferenz matches (§9).
    pub reference_matched_count: usize,
    pub candidate_count: usize,
    pub unmatched_count: usize,
    pub ambiguous_count: usize,
    /// Technical PayPal rows dropped before matching (Memo / authorization /
    /// bank top-up legs — spec §1/§15).
    pub ignored_count: usize,
    /// Non-fatal advisories, e.g. the PayPal export not covering the bank
    /// statement period with the recommended ±7-day buffer (spec §9).
    pub warnings: Vec<String>,
    pub rows: Vec<PaypalMatchRow>,
}

// ---------------------------------------------------------------------------
// CSV reading + column detection
// ---------------------------------------------------------------------------

fn delimiter_name(d: u8) -> &'static str {
    match d {
        b';' => "semicolon",
        b'\t' => "tab",
        _ => "comma",
    }
}

fn detect_delimiter(text: &str) -> u8 {
    let first = text.lines().find(|l| !l.trim().is_empty()).unwrap_or("");
    let mut best = b',';
    let mut best_count = 0usize;
    for (ch, byte) in DELIMITERS {
        let c = first.matches(*ch).count();
        if c > best_count {
            best_count = c;
            best = *byte;
        }
    }
    best
}

fn find_header(headers: &[String], keywords: &[&str]) -> Option<usize> {
    headers.iter().position(|h| {
        let hl = h.to_lowercase();
        keywords.iter().any(|k| hl == *k)
    })
    .or_else(|| {
        headers.iter().position(|h| {
            let hl = h.to_lowercase();
            keywords.iter().any(|k| hl.contains(k))
        })
    })
}

fn detect_mapping(headers: &[String]) -> PaypalMapping {
    let date = find_header(headers, &["date", "datum"]);
    let name = find_header(headers, &["name"]);
    let r#type = find_header(headers, &["type", "typ"]);
    let status = find_header(headers, &["status"]);
    let currency = find_header(headers, &["currency", "währung", "waehrung"]);
    let gross = find_header(headers, &["gross", "brutto"]);
    let fee = find_header(headers, &["fee", "gebühr", "gebuehr"]);
    let net = find_header(headers, &["net", "netto"]);
    let transaction_id = find_header(
        headers,
        &["transaction id", "transaktionscode", "transaction code", "transaktions-id"],
    );
    let related_transaction_id = find_header(
        headers,
        &[
            "zugehöriger transaktionscode",
            "zugehoeriger transaktionscode",
            "related transaction id",
            "reference txn id",
        ],
    );
    let balance_impact = find_header(
        headers,
        &["auswirkung auf guthaben", "balance impact", "effect on balance"],
    );
    let bank_reference = find_header(headers, &["bankreferenz", "bank reference"]);
    let description = find_header(
        headers,
        &["artikelbezeichnung", "item title", "description"],
    );
    let subject = find_header(headers, &["betreff", "subject"]);
    let note = find_header(headers, &["hinweis", "note"]);

    // Minimum required: date, an amount (gross), currency, and a name or desc.
    let mut missing = Vec::new();
    if date.is_none() {
        missing.push("Date".to_string());
    }
    if gross.is_none() {
        missing.push("Gross amount".to_string());
    }
    if currency.is_none() {
        missing.push("Currency".to_string());
    }
    if name.is_none() && description.is_none() {
        missing.push("Name or Description".to_string());
    }

    PaypalMapping {
        date,
        name,
        r#type,
        status,
        currency,
        gross,
        fee,
        net,
        transaction_id,
        related_transaction_id,
        balance_impact,
        bank_reference,
        description,
        subject,
        note,
        valid: missing.is_empty(),
        missing,
    }
}

fn read_csv(path: &str) -> Result<(String, u8, Vec<String>, Vec<Vec<String>>), String> {
    let bytes = std::fs::read(Path::new(path))
        .map_err(|e| format!("Could not read the file: {}", e))?;
    if bytes.is_empty() {
        return Err("The file is empty.".to_string());
    }
    let text = String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}') // strip UTF-8 BOM (German PayPal exports)
        .to_string();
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
    let mut rows = Vec::new();
    for rec in reader.records() {
        let rec = rec.map_err(|e| format!("Error reading a row: {}", e))?;
        rows.push(rec.iter().map(|f| f.trim().to_string()).collect());
    }
    Ok((text, delimiter, headers, rows))
}

#[tauri::command]
pub fn preview_paypal_csv(path: String) -> Result<PaypalPreview, String> {
    let file_name = Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.clone());
    let (_text, delimiter, headers, rows) = read_csv(&path)?;
    if headers.is_empty() {
        return Err("No columns were found in the file.".to_string());
    }
    if rows.is_empty() {
        return Err("The file has no data rows.".to_string());
    }
    let detected = detect_mapping(&headers);
    let total_data_rows = rows.len();
    Ok(PaypalPreview {
        file_name,
        delimiter: delimiter_name(delimiter).to_string(),
        headers,
        rows: rows.into_iter().take(PREVIEW_LIMIT).collect(),
        total_data_rows,
        detected,
    })
}

// ---------------------------------------------------------------------------
// Parsing helpers
// ---------------------------------------------------------------------------

fn uses_comma_decimal(s: &str) -> bool {
    match (s.rfind(','), s.rfind('.')) {
        (Some(c), Some(d)) => c > d,
        (Some(c), None) => {
            let after = &s[c + 1..];
            (1..=2).contains(&after.trim().len()) && after.trim().chars().all(|x| x.is_ascii_digit())
        }
        _ => false,
    }
}

/// Parse a PayPal amount, auto-detecting the decimal separator per value.
fn parse_amount(raw: &str) -> Option<f64> {
    let mut s: String = raw
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '€' && *c != '$' && *c != '+')
        .collect();
    if s.is_empty() {
        return None;
    }
    let negative = s.contains('-');
    s = s.replace('-', "");
    if uses_comma_decimal(raw) {
        s = s.replace('.', "").replace(',', ".");
    } else {
        s = s.replace(',', "");
    }
    let mut v: f64 = s.parse().ok()?;
    if negative {
        v = -v;
    }
    Some(v)
}

/// Parse a PayPal date (locale-varied) into ISO `YYYY-MM-DD`. Accepts ISO,
/// `DD.MM.YYYY`, and slash dates; for slash dates it prefers day-first
/// (European) unless the first field is clearly a month.
fn parse_date(raw: &str) -> Option<String> {
    let token = raw.trim().split([' ', 'T']).next().unwrap_or("").trim();
    if token.is_empty() {
        return None;
    }
    let sep = if token.contains('/') {
        '/'
    } else if token.contains('.') {
        '.'
    } else if token.contains('-') {
        '-'
    } else {
        return None;
    };
    let p: Vec<&str> = token.split(sep).collect();
    if p.len() != 3 {
        return None;
    }
    let nums: Option<Vec<i32>> = p.iter().map(|x| x.trim().parse::<i32>().ok()).collect();
    let n = nums?;
    let (y, m, d) = if p[0].len() == 4 {
        (n[0], n[1] as u32, n[2] as u32) // ISO YYYY-MM-DD
    } else {
        // day-first unless the first field can only be a month.
        let mut year = n[2];
        if p[2].len() <= 2 {
            year += 2000;
        }
        if n[0] > 12 && n[1] <= 12 {
            (year, n[1] as u32, n[0] as u32) // DD/MM
        } else if n[1] > 12 && n[0] <= 12 {
            (year, n[0] as u32, n[1] as u32) // MM/DD
        } else {
            (year, n[1] as u32, n[0] as u32) // ambiguous → day-first
        }
    };
    NaiveDate::from_ymd_opt(y, m, d).map(|d| d.format("%Y-%m-%d").to_string())
}

/// Join non-empty, case-insensitively-deduped parts with " · " into one readable
/// string — used to build an enriched description from the PayPal Name, Betreff
/// and Hinweis (and Artikelbezeichnung) so the user sees the real payment details
/// instead of the cryptic bank reference.
pub(crate) fn join_parts(parts: &[Option<&str>]) -> Option<String> {
    let mut out: Vec<&str> = Vec::new();
    for p in parts {
        if let Some(s) = p {
            let s = s.trim();
            if !s.is_empty() && !out.iter().any(|e| e.eq_ignore_ascii_case(s)) {
                out.push(s);
            }
        }
    }
    if out.is_empty() {
        None
    } else {
        Some(out.join(" · "))
    }
}

fn cell(rec: &[String], idx: Option<usize>) -> Option<String> {
    idx.and_then(|i| rec.get(i)).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

// ---------------------------------------------------------------------------
// Matching
// ---------------------------------------------------------------------------

struct Candidate {
    bank: BankRef,
    score: f64,
    reason: String,
}

fn norm(s: &str) -> String {
    s.trim().to_lowercase()
}

/// How a raw PayPal CSV row should be treated before matching (spec §1/§2/§4).
#[derive(Debug, PartialEq, Clone, Copy)]
enum RowKind {
    /// Technical row never matched: Memo, Allgemeine Autorisierung, Bankgutschrift.
    Ignore,
    /// `Allgemeine Währungsumrechnung` — the EUR leg of a foreign purchase.
    Conversion,
    /// A real completed outgoing payment — a match candidate.
    Canonical,
    /// Anything else (credits, top-ups, holds) — not a match candidate, but not
    /// counted as an explicitly-ignored technical row either.
    Other,
}

/// Classify a PayPal row from its Typ / Status / Auswirkung-auf-Guthaben / amount
/// (spec §1/§2). When the German columns are absent (e.g. an English export or a
/// test fixture) the status/balance checks default to "pass", so a plain negative
/// payment row still counts as canonical.
fn classify_row(
    balance_impact: Option<&str>,
    typ: Option<&str>,
    status: Option<&str>,
    gross: f64,
) -> RowKind {
    let bi = balance_impact.map(norm);
    let ty = typ.map(norm);

    // §1: technical rows that must never be direct match candidates.
    if bi.as_deref() == Some("memo") {
        return RowKind::Ignore;
    }
    if let Some(t) = &ty {
        if t.contains("autorisierung") {
            return RowKind::Ignore; // Allgemeine Autorisierung
        }
        if t.contains("bankgutschrift") || t.contains("guthaben aufladen") {
            return RowKind::Ignore; // Bankgutschrift auf PayPal-Konto / top-up
        }
        if t.contains("währungsumrechnung") || t.contains("waehrungsumrechnung") {
            return RowKind::Conversion; // §4
        }
    }

    // §2: canonical = completed + Soll (debit) + negative gross.
    let completed = status
        .map(|s| {
            let s = norm(s);
            s.contains("abgeschlossen") || s.contains("completed")
        })
        .unwrap_or(true);
    let soll = bi
        .as_deref()
        .map(|b| b == "soll" || b == "debit")
        .unwrap_or(true);
    if gross < 0.0 && completed && soll {
        RowKind::Canonical
    } else {
        RowKind::Other
    }
}

/// Pull a merchant name out of a German Sparkasse PayPal Verwendungszweck such as
/// `1048504410544/PP.3573.PP/. Twitch Interactive Germany GmbH, Ihr Einkauf bei …`
/// → `Twitch Interactive Germany GmbH` (spec §6). Returns None when no recognisable
/// merchant fragment is present. Never mutates the original description.
pub(crate) fn extract_bank_merchant(desc: &str) -> Option<String> {
    // The merchant follows the closing `/.` of the `/PP.<id>.PP/.` marker.
    let after = match desc.rfind("/.") {
        Some(i) => &desc[i + 2..],
        None => return None, // no PP marker → nothing reliable to extract
    };
    let after = after.trim();
    // Cut before the German "Ihr Einkauf bei …" tail, else the first comma.
    let end = after
        .find(", Ihr Einkauf bei")
        .or_else(|| after.find(','))
        .unwrap_or(after.len());
    let merchant = after[..end].trim().trim_matches('.').trim();
    if merchant.len() < 2 {
        None
    } else {
        Some(merchant.to_string())
    }
}

/// Pull the leading numeric bank reference out of a Sparkasse PayPal
/// Verwendungszweck such as `1049937712059/PP.3573.PP/. , Ihr Einkauf bei …` or
/// `1047923715312/. eBay S.a r.l. …` → `1049937712059` (ground-truth §7/§9). This
/// is the number the bank prints for a PayPal direct-debit and equals the PayPal
/// `Bankreferenz`. Returns None when the description does not start with a long
/// digit run followed by `/`.
pub(crate) fn extract_bank_reference(desc: &str) -> Option<String> {
    let head = desc.trim().split('/').next()?.trim();
    if head.len() >= 6 && head.chars().all(|c| c.is_ascii_digit()) {
        Some(head.to_string())
    } else {
        None
    }
}

/// True when the PayPal merchant/name resembles the merchant extracted from the
/// bank Verwendungszweck (spec §6 — a strong matching signal).
fn merchant_similar(pp_name: Option<&str>, bank_desc: &str) -> bool {
    let (Some(name), Some(bm)) = (pp_name, extract_bank_merchant(bank_desc)) else {
        return false;
    };
    let a = norm(name);
    let b = norm(&bm);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a.contains(&b) || b.contains(&a) || a.split_whitespace().any(|t| t.len() >= 4 && b.contains(t))
}

/// True if a bank description looks like a PayPal transaction. Bank statements
/// rarely contain the literal word "PayPal" in the Verwendungszweck — German
/// Sparkasse exports use markers like `/PP.3573.PP/`. So we accept "paypal",
/// the "pp." marker, and the Luxembourg entity name fragment.
pub(crate) fn looks_like_paypal(description: &str) -> bool {
    let d = description.to_lowercase();
    d.contains("paypal") || d.contains("pp.") || d.contains("ppro ") || d.contains("pp ")
}

/// Score a single bank candidate against a PayPal row (spec §4), excluding the
/// uniqueness term (applied by the caller once the candidate set is known).
/// Returns the score and a human-readable list of the reasons that contributed.
fn base_score(
    pp_amount: f64,
    pp_date: NaiveDate,
    pp_currency_ok: bool,
    pp_name: Option<&str>,
    bank: &BankRef,
    amount_tolerance: f64,
) -> (f64, Vec<String>) {
    let mut s = 0.0;
    let mut why: Vec<String> = Vec::new();
    let amount_diff = (bank.amount - pp_amount).abs();
    if amount_diff <= 0.01 {
        s += 0.45;
        why.push("amount exact".to_string());
    } else if amount_diff <= amount_tolerance {
        s += 0.30;
        why.push(format!("amount within {:.2} €", amount_tolerance));
    }
    if let Ok(bd) = NaiveDate::parse_from_str(&bank.date, "%Y-%m-%d") {
        let dd = (bd - pp_date).num_days().abs();
        if dd <= 1 {
            s += 0.25;
            why.push(format!("{dd} day apart"));
        } else if dd <= 3 {
            s += 0.20;
            why.push(format!("{dd} days apart"));
        } else if dd <= 7 {
            s += 0.10;
            why.push(format!("{dd} days apart"));
        }
    }
    if looks_like_paypal(&bank.description) {
        s += 0.20;
        why.push("bank looks like PayPal".to_string());
    }
    if merchant_similar(pp_name, &bank.description) {
        s += 0.15;
        why.push("merchant matches".to_string());
    }
    if pp_currency_ok {
        s += 0.10;
        why.push("currency matches".to_string());
    }
    (s, why)
}

/// Bank transactions available for matching: everything not ignored and not
/// already PayPal-enriched. We load broadly (not just literal "PayPal" rows) so
/// deterministic Bankreferenz matching (§9) can reach rows like
/// `1047923715312/. eBay …` that carry a reference but no "PP." marker; the fuzzy
/// fallback (§10) still restricts itself to PayPal-looking rows in Rust.
fn load_bank_paypal(conn: &Connection) -> Result<Vec<BankRef>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, date, description, amount FROM transactions
             WHERE ignored = 0
               AND (external_source IS NULL OR external_source <> 'paypal_csv')",
        )
        .map_err(db_err)?;
    let rows = stmt
        .query_map([], |r| {
            Ok(BankRef {
                id: r.get(0)?,
                date: r.get(1)?,
                description: r.get(2)?,
                amount: r.get(3)?,
            })
        })
        .map_err(db_err)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(db_err)?;
    Ok(rows)
}

/// What a PayPal row contributes to the bank transaction it matches. Article and
/// merchant come straight from the PayPal CSV; the extracted bank merchant is
/// derived from the bank Verwendungszweck inside [`enrich_transaction`].
struct Enrichment<'a> {
    merchant: Option<&'a str>,
    article: Option<&'a str>,
    pp_txid: Option<&'a str>,
    related_txid: Option<&'a str>,
    reason: &'a str,
    confidence: f64,
}

fn enrich_transaction(conn: &Connection, tx_id: &str, e: &Enrichment) -> Result<(), String> {
    // Pull the bank merchant out of the transaction's own (preserved) bank text
    // so it is stored alongside the PayPal fields and never overwrites it (§6/§12).
    let bank_desc: Option<String> = conn
        .query_row(
            "SELECT COALESCE(NULLIF(original_description, ''), description) FROM transactions WHERE id = ?1",
            [tx_id],
            |r| r.get(0),
        )
        .optional()
        .map_err(db_err)?
        .flatten();
    let extracted = bank_desc.as_deref().and_then(extract_bank_merchant);
    // Readable display text: PayPal merchant (Name) plus the article/Betreff/
    // Hinweis detail the caller already combined into `article`. Falls back to the
    // bank merchant. Categorization uses the split columns directly (CAT_TEXT).
    let enriched = join_parts(&[e.merchant, e.article]).or_else(|| extracted.clone());
    let enriched = enriched.as_deref();
    conn.execute(
        "UPDATE transactions SET
            enriched_description = ?2,
            merchant_name = ?3,
            paypal_article_name = ?4,
            extracted_bank_merchant = ?5,
            paypal_related_transaction_id = ?6,
            enrichment_reason = ?7,
            external_source = 'paypal_csv',
            external_transaction_id = ?8,
            enrichment_status = 'matched',
            enrichment_confidence = ?9,
            updated_at = ?10
         WHERE id = ?1",
        rusqlite::params![
            tx_id,
            enriched,
            e.merchant,
            e.article,
            extracted,
            e.related_txid,
            e.reason,
            e.pp_txid,
            e.confidence,
            now_iso()
        ],
    )
    .map_err(db_err)?;
    Ok(())
}

// ---------------------------------------------------------------------------
// Import
// ---------------------------------------------------------------------------

#[tauri::command]
pub fn import_paypal_csv(state: State<AppState>, path: String) -> Result<PaypalImportResult, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    import_paypal(&mut conn, &path)
}

fn import_paypal(conn: &mut Connection, path: &str) -> Result<PaypalImportResult, String> {
    let file_name = Path::new(path)
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.to_string());
    let (_text, _delim, headers, records) = read_csv(path)?;
    let map = detect_mapping(&headers);
    if !map.valid {
        return Err(format!(
            "The PayPal CSV is missing required columns: {}.",
            map.missing.join(", ")
        ));
    }

    let import_id = new_id();
    let now = now_iso();
    let amount_tolerance = crate::settings::fuzzy_amount_tolerance(conn);
    let bank = load_bank_paypal(conn)?;
    let mut used: std::collections::HashSet<String> = std::collections::HashSet::new();

    let db_tx = conn.transaction().map_err(db_err)?;
    db_tx
        .execute(
            "INSERT INTO paypal_imports (id, filename, imported_at, row_count) VALUES (?1, ?2, ?3, 0)",
            rusqlite::params![import_id, file_name, now],
        )
        .map_err(db_err)?;

    // ---- Pass 1: parse + classify every raw PayPal row (spec §1/§2/§19 step 1).
    // We never match against raw rows directly; we first normalize them into
    // canonical payment candidates and drop technical/authorization/top-up rows.
    struct Parsed {
        rec: Vec<String>,
        gross: f64,
        pp_date_iso: String,
        pp_date: NaiveDate,
        name: Option<String>,
        pp_type: Option<String>,
        pp_status: Option<String>,
        currency: Option<String>,
        fee: Option<f64>,
        net: Option<f64>,
        pp_txid: Option<String>,
        related_txid: Option<String>,
        description: Option<String>,
        subject: Option<String>,
        note: Option<String>,
        kind: RowKind,
        /// Ground-truth §8: the bank reference + bank-debited amount carried by the
        /// `Bankgutschrift` row that funded this payment. Present only for
        /// bank-funded payments; drives deterministic matching (§9).
        bank_reference: Option<String>,
        bank_match_amount: Option<f64>,
    }

    /// Ground-truth §8: a Bankgutschrift anchor — the bank-funding leg of a
    /// payment. `bank_match_amount` (Brutto) is what actually hits the bank, which
    /// can be smaller than the purchase amount when PayPal balance covered the rest.
    struct Anchor {
        bank_reference: String,
        bank_match_amount: f64,
    }

    let mut parsed: Vec<Parsed> = Vec::new();
    let mut ignored = 0usize;
    // Merchant name by Transaktionscode, so a bare currency-conversion row can
    // borrow the merchant from its original payment row (spec §4).
    let mut name_by_txid: std::collections::HashMap<String, String> = std::collections::HashMap::new();
    // Ground-truth §8: anchors keyed by the purchase Transaktionscode they fund
    // (the Bankgutschrift row's "Zugehöriger Transaktionscode").
    let mut anchors: std::collections::HashMap<String, Anchor> = std::collections::HashMap::new();

    for rec in &records {
        let (Some(gross_raw), Some(date_raw)) = (cell(rec, map.gross), cell(rec, map.date)) else {
            continue; // skip rows without the essentials
        };
        let Some(gross) = parse_amount(&gross_raw) else { continue };
        let Some(pp_date_iso) = parse_date(&date_raw) else { continue };
        let pp_date = NaiveDate::parse_from_str(&pp_date_iso, "%Y-%m-%d").unwrap();

        let name = cell(rec, map.name);
        let pp_type = cell(rec, map.r#type);
        let pp_status = cell(rec, map.status);
        let currency = cell(rec, map.currency);
        let fee = cell(rec, map.fee).and_then(|s| parse_amount(&s));
        let net = cell(rec, map.net).and_then(|s| parse_amount(&s));
        let pp_txid = cell(rec, map.transaction_id);
        let related_txid = cell(rec, map.related_transaction_id);
        let balance_impact = cell(rec, map.balance_impact);
        let bank_reference = cell(rec, map.bank_reference);
        let description = cell(rec, map.description);
        let subject = cell(rec, map.subject);
        let note = cell(rec, map.note);

        // Ground-truth §8: a Bankgutschrift row with a Bankreferenz and a linked
        // purchase is that purchase's bank-match anchor. Capture it even when its
        // Status is "Ausstehend" (§8), then drop it as a candidate.
        let is_bankgutschrift = pp_type
            .as_deref()
            .map(|t| norm(t).contains("bankgutschrift"))
            .unwrap_or(false);
        if is_bankgutschrift {
            match (&bank_reference, &related_txid) {
                (Some(bref), Some(purchase_code)) if gross > 0.0 => {
                    anchors.entry(purchase_code.clone()).or_insert(Anchor {
                        bank_reference: bref.clone(),
                        bank_match_amount: gross,
                    });
                }
                // A Bankgutschrift with no reference/link is a plain balance top-up.
                _ => ignored += 1,
            }
            continue; // anchors and top-ups are never candidates
        }

        if let (Some(txid), Some(nm)) = (&pp_txid, &name) {
            name_by_txid.entry(txid.clone()).or_insert_with(|| nm.clone());
        }

        let kind = classify_row(balance_impact.as_deref(), pp_type.as_deref(), pp_status.as_deref(), gross);
        if kind == RowKind::Ignore {
            // §1: Memo, Allgemeine Autorisierung.
            ignored += 1;
            continue;
        }

        parsed.push(Parsed {
            rec: rec.clone(),
            gross,
            pp_date_iso,
            pp_date,
            name,
            pp_type,
            pp_status,
            currency,
            fee,
            net,
            pp_txid,
            related_txid,
            description,
            subject,
            note,
            kind,
            bank_reference: None,
            bank_match_amount: None,
        });
    }

    // Ground-truth: when the export carries Bankgutschrift anchors it is a
    // "Guthaben relevante" export where the bank is the source of truth, so only
    // bank-funded payments may match a bank transaction (§5/§13). Simple exports
    // (no anchors, e.g. English activity downloads) keep the fuzzy-only behaviour.
    let has_anchors = !anchors.is_empty();

    // §4: a foreign-currency original whose EUR conversion row is also present is
    // represented by the conversion row, so drop the original to avoid double
    // counting the same purchase.
    let converted_codes: std::collections::HashSet<String> = parsed
        .iter()
        .filter(|p| p.kind == RowKind::Conversion)
        .filter_map(|p| p.related_txid.clone())
        .collect();

    // §10: feed the matcher in chronological order so repeated same-amount
    // payments pair oldest-to-oldest against the bank's booking order.
    parsed.sort_by(|a, b| a.pp_date.cmp(&b.pp_date));

    // §3: build the final candidate list, deduping canonical rows that share a
    // Transaktionscode and dropping foreign originals replaced by a conversion row.
    let mut seen_codes: std::collections::HashSet<String> = std::collections::HashSet::new();
    let mut candidates_list: Vec<Parsed> = Vec::new();
    for mut p in parsed.into_iter() {
        // Ground-truth §8: attach the bank-funding anchor (if any) to this payment.
        if let Some(code) = &p.pp_txid {
            if let Some(a) = anchors.get(code) {
                p.bank_reference = Some(a.bank_reference.clone());
                p.bank_match_amount = Some(a.bank_match_amount);
            }
        }
        match p.kind {
            RowKind::Canonical => {
                // A foreign original is normally represented by its EUR conversion
                // row — but an anchored payment already carries the exact bank-
                // debited EUR amount, so keep it (its conversion leg is dropped).
                let foreign = p.currency.as_deref().map(|c| !c.eq_ignore_ascii_case("EUR")).unwrap_or(false);
                if foreign && p.bank_reference.is_none() {
                    if let Some(code) = &p.pp_txid {
                        if converted_codes.contains(code) {
                            continue; // its EUR conversion row will represent it
                        }
                    }
                }
                if let Some(code) = &p.pp_txid {
                    if !seen_codes.insert(code.clone()) {
                        continue; // duplicate Transaktionscode → not a new candidate
                    }
                }
                if p.name.is_none() && p.description.is_none() && p.subject.is_none() && p.note.is_none() {
                    continue; // nothing to enrich with
                }
                // A payment with no bank-funding anchor (paid from PayPal balance,
                // or the anchor's Bankgutschrift row fell outside this export's
                // date range) still gets a fuzzy-matching attempt in pass 2 rather
                // than being dropped silently — it just skips the deterministic
                // Bankreferenz shortcut.
                candidates_list.push(p);
            }
            RowKind::Conversion => {
                // §5/§13: currency-conversion legs are balance movements; in a
                // ground-truth export the bank-funded purchase is anchored instead.
                if has_anchors {
                    ignored += 1;
                    continue;
                }
                if p.name.is_none() {
                    if let Some(nm) = p.related_txid.as_ref().and_then(|c| name_by_txid.get(c)) {
                        p.name = Some(nm.clone());
                    }
                }
                if p.name.is_none() && p.description.is_none() {
                    continue;
                }
                candidates_list.push(p);
            }
            RowKind::Other | RowKind::Ignore => {} // not a direct match candidate
        }
    }

    // ---- Pass 2: match canonical candidates to bank rows (§9 / §10 / §19 step 2).
    let mut rows_out: Vec<PaypalMatchRow> = Vec::new();
    let (mut matched, mut candidates, mut unmatched, mut ambiguous) = (0, 0, 0, 0);
    let mut reference_matched = 0usize;

    for p in &candidates_list {
        let gross = p.gross;
        let pp_date = p.pp_date;
        let currency_ok = p.currency.as_deref().map(|c| c.eq_ignore_ascii_case("EUR")).unwrap_or(true);
        // A conversion row is matched on its EUR amount but always confirmed by
        // hand (spec §4); an unconverted foreign original is likewise unsure.
        let foreign_currency = p.kind == RowKind::Conversion
            || p.currency.as_deref().map(|c| !c.eq_ignore_ascii_case("EUR")).unwrap_or(false);
        // Enrichment article text prefers Artikelbezeichnung, then Betreff, then
        // Hinweis (§11). The merchant (Name) is kept separately.
        // The detail line shown alongside the merchant: Artikelbezeichnung,
        // Betreff and Hinweis combined (deduped), per the user's request.
        let article: Option<String> =
            join_parts(&[p.description.as_deref(), p.subject.as_deref(), p.note.as_deref()]);

        // §9: deterministic Bankreferenz match takes priority over fuzzy scoring.
        // The bank row's leading reference must equal the PayPal Bankreferenz and
        // its amount must equal the bank-debited amount (which may be less than the
        // purchase amount when PayPal balance topped it up).
        let reference_match: Option<BankRef> = match (p.bank_reference.as_deref(), p.bank_match_amount) {
            (Some(bref), Some(bamt)) => bank
                .iter()
                .find(|b| {
                    !used.contains(&b.id)
                        && extract_bank_reference(&b.description).as_deref() == Some(bref)
                        && (b.amount.abs() - bamt).abs() <= 0.01
                })
                .cloned(),
            _ => None,
        };

        let (status, confidence, matched_tx, reason, source): (&str, f64, Option<BankRef>, String, &str) =
            if let Some(b) = reference_match {
                let bref = p.bank_reference.as_deref().unwrap_or("");
                ("matched", 1.0, Some(b), format!("Matched on Bankreferenz {bref}."), "bank_reference")
            } else {
                // §10: no (or no successful) deterministic Bankreferenz match —
                // fall back to fuzzy scoring rather than giving up. Covers both
                // payments with no anchor at all and bank-funded payments whose
                // exact reference wasn't found (e.g. it booked a few days later
                // than the PayPal date, or the anchor's amount rounding differs).
                // Only PayPal-looking bank rows, same sign,
                // amount within the configured tolerance, date within the
                // window, not already used.
                let mut cands: Vec<Candidate> = bank
                    .iter()
                    .filter(|b| !used.contains(&b.id))
                    .filter(|b| looks_like_paypal(&b.description))
                    .filter(|b| (b.amount < 0.0) == (gross < 0.0)) // same direction
                    .filter(|b| (b.amount - gross).abs() <= amount_tolerance)
                    .filter_map(|b| {
                        NaiveDate::parse_from_str(&b.date, "%Y-%m-%d").ok().and_then(|bd| {
                            if (bd - pp_date).num_days().abs() <= MATCH_WINDOW_DAYS {
                                let (score, why) = base_score(
                                    gross,
                                    pp_date,
                                    currency_ok,
                                    p.name.as_deref(),
                                    b,
                                    amount_tolerance,
                                );
                                Some(Candidate { bank: b.clone(), score, reason: why.join(", ") })
                            } else {
                                None
                            }
                        })
                    })
                    .collect();
                cands.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap());

                // Apply uniqueness bonus/penalty (spec §7).
                let n = cands.len();
                for c in &mut cands {
                    if n == 1 {
                        c.score += 0.15;
                        if !c.reason.is_empty() {
                            c.reason.push_str(", unique candidate");
                        }
                    } else if n > 1 {
                        c.score -= 0.25;
                        c.reason.push_str(", multiple candidates");
                    }
                    c.score = c.score.clamp(0.0, 1.0);
                }

                if cands.is_empty() {
                    let reason = if p.bank_reference.is_some() {
                        "No bank transaction with this Bankreferenz, and no similar PayPal-looking \
                         bank transaction nearby either — likely outside the imported bank data."
                            .to_string()
                    } else {
                        "No PayPal-looking bank transaction with a matching amount nearby.".to_string()
                    };
                    ("unmatched", 0.0, None, reason, "none")
                } else {
                    let best = &cands[0];
                    let close_runner_up = cands.get(1).map(|c| (best.score - c.score).abs() < 0.10).unwrap_or(false);
                    if close_runner_up && best.score >= CANDIDATE_THRESHOLD {
                        ("ambiguous", best.score, Some(best.bank.clone()), format!("Several bank transactions match equally well ({}).", best.reason), "fuzzy")
                    } else if foreign_currency {
                        // Currency conversion: never auto-match (spec §4/§14).
                        ("candidate", best.score.min(0.84), Some(best.bank.clone()), format!("Foreign currency — confirm manually ({}).", best.reason), "fuzzy")
                    } else if best.score >= AUTO_MATCH_THRESHOLD {
                        ("matched", best.score, Some(best.bank.clone()), format!("Matched: {}.", best.reason), "fuzzy")
                    } else if best.score >= CANDIDATE_THRESHOLD {
                        ("candidate", best.score, Some(best.bank.clone()), format!("Likely match: {}.", best.reason), "fuzzy")
                    } else {
                        ("unmatched", best.score, None, "No confident bank match.".to_string(), "none")
                    }
                }
            };

        // Auto-apply enrichment for high-confidence matches only.
        if status == "matched" {
            if let Some(b) = &matched_tx {
                enrich_transaction(
                    &db_tx,
                    &b.id,
                    &Enrichment {
                        merchant: p.name.as_deref(),
                        article: article.as_deref(),
                        pp_txid: p.pp_txid.as_deref(),
                        related_txid: p.related_txid.as_deref(),
                        reason: &reason,
                        confidence,
                    },
                )?;
                used.insert(b.id.clone());
                if source == "bank_reference" {
                    reference_matched += 1;
                }
            }
        }

        let bank_merchant = matched_tx.as_ref().and_then(|b| extract_bank_merchant(&b.description));
        let row_id = new_id();
        let raw_json = serde_json::to_string(&p.rec).unwrap_or_else(|_| "[]".to_string());
        db_tx
            .execute(
                "INSERT INTO paypal_import_rows
                    (id, import_id, paypal_transaction_id, paypal_related_transaction_id, paypal_date, paypal_name,
                     paypal_type, paypal_status, paypal_currency, paypal_gross_amount, paypal_fee_amount,
                     paypal_net_amount, paypal_description, paypal_raw_row_json, matched_transaction_id,
                     match_status, match_confidence, match_reason, match_source, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?20)",
                rusqlite::params![
                    row_id, import_id, p.pp_txid, p.related_txid, p.pp_date_iso, p.name, p.pp_type, p.pp_status,
                    p.currency, gross, p.fee, p.net, article.as_deref(), raw_json,
                    matched_tx.as_ref().map(|b| b.id.clone()), status, confidence, reason, source, now,
                ],
            )
            .map_err(db_err)?;

        match status {
            "matched" => matched += 1,
            "candidate" => candidates += 1,
            "ambiguous" => ambiguous += 1,
            _ => unmatched += 1,
        }

        rows_out.push(PaypalMatchRow {
            id: row_id,
            paypal_date: p.pp_date_iso.clone(),
            paypal_name: p.name.clone(),
            paypal_article_name: article.clone(),
            paypal_type: p.pp_type.clone(),
            paypal_amount: gross,
            paypal_transaction_id: p.pp_txid.clone(),
            match_status: status.to_string(),
            match_confidence: confidence,
            match_reason: reason,
            match_source: source.to_string(),
            matched_transaction_id: matched_tx.as_ref().map(|b| b.id.clone()),
            bank: matched_tx,
            bank_merchant,
        });
    }

    let pp_min = candidates_list.iter().map(|p| p.pp_date).min();
    let pp_max = candidates_list.iter().map(|p| p.pp_date).max();
    let warnings = coverage_warnings(pp_min, pp_max, &bank);

    let row_count = rows_out.len();
    db_tx
        .execute(
            "UPDATE paypal_imports SET row_count = ?2, matched_count = ?3, candidate_count = ?4,
                unmatched_count = ?5, ambiguous_count = ?6, ignored_count = ?7 WHERE id = ?1",
            rusqlite::params![import_id, row_count as i64, matched as i64, candidates as i64, unmatched as i64, ambiguous as i64, ignored as i64],
        )
        .map_err(db_err)?;
    db_tx.commit().map_err(db_err)?;

    Ok(PaypalImportResult {
        import_id,
        row_count,
        matched_count: matched,
        reference_matched_count: reference_matched,
        candidate_count: candidates,
        unmatched_count: unmatched,
        ambiguous_count: ambiguous,
        ignored_count: ignored,
        warnings,
        rows: rows_out,
    })
}

/// Recommended PayPal export buffer around the bank statement period (spec §9):
/// PayPal activity made near a month boundary books into the neighbouring bank
/// month, so the export should start ~7 days before and end ~7 days after the
/// bank PayPal transactions it is matched against.
const COVERAGE_BUFFER_DAYS: i64 = 7;

/// Warn (spec §9) when the imported PayPal date range does not cover the bank
/// PayPal transactions plus the recommended ±7-day buffer — the likely cause of
/// otherwise-unexplained unmatched rows. Empty when coverage looks adequate.
fn coverage_warnings(pp_min: Option<NaiveDate>, pp_max: Option<NaiveDate>, bank: &[BankRef]) -> Vec<String> {
    let bank_dates: Vec<NaiveDate> = bank
        .iter()
        .filter_map(|b| NaiveDate::parse_from_str(&b.date, "%Y-%m-%d").ok())
        .collect();
    let (Some(pp_min), Some(pp_max)) = (pp_min, pp_max) else {
        return Vec::new();
    };
    let (Some(&bank_min), Some(&bank_max)) = (bank_dates.iter().min(), bank_dates.iter().max()) else {
        return Vec::new();
    };
    let buffer = chrono::Duration::days(COVERAGE_BUFFER_DAYS);
    // PayPal dates precede their bank booking, so allow the buffer of slack on
    // each side before treating the export as too narrow.
    let starts_late = pp_min > bank_min - buffer;
    let ends_early = pp_max < bank_max - buffer;
    if starts_late || ends_early {
        vec![format!(
            "PayPal export covers {pp_min}–{pp_max}, but your PayPal bank transactions span {bank_min}–{bank_max}. \
             For complete matching, export PayPal activity from about 7 days before to 7 days after the bank statement period."
        )]
    } else {
        Vec::new()
    }
}

/// List previously imported PayPal rows (newest first) so they can be reviewed
/// again after the import screen is closed — auto-matched or not. `status`
/// filters by match_status ("matched"/"candidate"/"ambiguous"/"unmatched"/
/// "ignored"); `None` or "all" returns everything.
#[tauri::command]
pub fn list_paypal_matches(
    state: State<AppState>,
    status: Option<String>,
    account_id: Option<String>,
) -> Result<Vec<PaypalMatchRow>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    let _scope = crate::scope::enter(account_id.as_deref());
    list_paypal_matches_core(&conn, status)
}

fn list_paypal_matches_core(conn: &Connection, status: Option<String>) -> Result<Vec<PaypalMatchRow>, String> {
    let base = "SELECT pr.id, pr.paypal_date, pr.paypal_name, pr.paypal_description, pr.paypal_type,
                pr.paypal_gross_amount, pr.paypal_transaction_id, pr.match_status, pr.match_confidence,
                COALESCE(pr.match_reason, ''), pr.matched_transaction_id, t.date, t.description, t.amount,
                COALESCE(pr.match_source, 'none')
         FROM paypal_import_rows pr
         LEFT JOIN transactions t ON t.id = pr.matched_transaction_id";
    let filter = status.as_deref().filter(|s| !s.is_empty() && *s != "all");
    let order = " ORDER BY pr.paypal_date DESC, pr.created_at DESC LIMIT 1000";

    let map_row = |r: &rusqlite::Row| -> rusqlite::Result<PaypalMatchRow> {
        let bank_id: Option<String> = r.get(10)?;
        let bank_date: Option<String> = r.get(11)?;
        let bank_desc: Option<String> = r.get(12)?;
        let bank_amount: Option<f64> = r.get(13)?;
        let bank = match (bank_id, bank_date, bank_desc, bank_amount) {
            (Some(id), Some(date), Some(description), Some(amount)) => {
                Some(BankRef { id, date, description, amount })
            }
            _ => None,
        };
        let bank_merchant = bank.as_ref().and_then(|b| extract_bank_merchant(&b.description));
        Ok(PaypalMatchRow {
            id: r.get(0)?,
            paypal_date: r.get(1)?,
            paypal_name: r.get(2)?,
            paypal_article_name: r.get(3)?,
            paypal_type: r.get(4)?,
            paypal_amount: r.get(5)?,
            paypal_transaction_id: r.get(6)?,
            match_status: r.get(7)?,
            match_confidence: r.get(8)?,
            match_reason: r.get(9)?,
            match_source: r.get(14)?,
            matched_transaction_id: r.get(10)?,
            bank,
            bank_merchant,
        })
    };

    let rows = if let Some(s) = filter {
        let sql = format!("{base} WHERE pr.match_status = ?1 AND acct_ok_u(t.account_id){order}");
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let v = stmt
            .query_map([s], map_row)
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        v
    } else {
        let sql = format!("{base} WHERE acct_ok_u(t.account_id){order}");
        let mut stmt = conn.prepare(&sql).map_err(db_err)?;
        let v = stmt
            .query_map([], map_row)
            .map_err(db_err)?
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(db_err)?;
        v
    };
    Ok(rows)
}

// ---------------------------------------------------------------------------
// Review actions
// ---------------------------------------------------------------------------

/// The persisted PayPal-row fields needed to (re-)enrich a bank transaction when
/// the user confirms or manually links a match.
struct RowFields {
    matched_transaction_id: Option<String>,
    name: Option<String>,
    description: Option<String>,
    pp_txid: Option<String>,
    related_txid: Option<String>,
    reason: Option<String>,
    confidence: f64,
}

fn row_fields(conn: &Connection, row_id: &str) -> Result<RowFields, String> {
    conn.query_row(
        "SELECT matched_transaction_id, paypal_name, paypal_description, paypal_transaction_id,
                paypal_related_transaction_id, match_reason, match_confidence
         FROM paypal_import_rows WHERE id = ?1",
        [row_id],
        |r| {
            Ok(RowFields {
                matched_transaction_id: r.get(0)?,
                name: r.get(1)?,
                description: r.get(2)?,
                pp_txid: r.get(3)?,
                related_txid: r.get(4)?,
                reason: r.get(5)?,
                confidence: r.get(6)?,
            })
        },
    )
    .optional()
    .map_err(db_err)?
    .ok_or_else(|| "PayPal row not found.".to_string())
}

/// Confirm a candidate/ambiguous match: enrich the bank transaction and mark
/// the row matched.
#[tauri::command]
pub fn confirm_paypal_match(state: State<AppState>, row_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    confirm_paypal_match_core(&conn, &row_id)
}

fn confirm_paypal_match_core(conn: &Connection, row_id: &str) -> Result<(), String> {
    let f = row_fields(conn, row_id)?;
    let Some(tx_id) = f.matched_transaction_id.clone() else {
        return Err("No bank transaction is selected for this row.".to_string());
    };
    let confidence = if f.confidence <= 0.0 { 1.0 } else { f.confidence };
    let reason = f.reason.clone().unwrap_or_else(|| "Confirmed by user.".to_string());
    enrich_transaction(
        conn,
        &tx_id,
        &Enrichment {
            merchant: f.name.as_deref(),
            article: f.description.as_deref(),
            pp_txid: f.pp_txid.as_deref(),
            related_txid: f.related_txid.as_deref(),
            reason: &reason,
            confidence,
        },
    )?;
    conn.execute(
        "UPDATE paypal_import_rows SET match_status = 'matched', match_confidence = ?2, match_source = 'manual', updated_at = ?3 WHERE id = ?1",
        rusqlite::params![row_id, confidence, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Ignore a PayPal row (no enrichment).
#[tauri::command]
pub fn ignore_paypal_match(state: State<AppState>, row_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    ignore_paypal_match_core(&conn, &row_id)
}

fn ignore_paypal_match_core(conn: &Connection, row_id: &str) -> Result<(), String> {
    conn.execute(
        "UPDATE paypal_import_rows SET match_status = 'ignored', matched_transaction_id = NULL, updated_at = ?2 WHERE id = ?1",
        rusqlite::params![row_id, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

/// Candidate bank transactions for *manual* matching of a PayPal row (spec
/// §11). Broader than the automatic window — any non-enriched bank transaction
/// of the same direction within ±2.00 € and ±14 days — so the user can link
/// rows fuzzy matching missed. PayPal-looking rows are listed first.
#[tauri::command]
pub fn list_manual_bank_candidates(state: State<AppState>, row_id: String) -> Result<Vec<BankRef>, String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    list_manual_bank_candidates_core(&conn, &row_id)
}

fn list_manual_bank_candidates_core(conn: &Connection, row_id: &str) -> Result<Vec<BankRef>, String> {
    let (gross, pp_date): (f64, String) = conn
        .query_row(
            "SELECT paypal_gross_amount, paypal_date FROM paypal_import_rows WHERE id = ?1",
            [&row_id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .optional()
        .map_err(db_err)?
        .ok_or_else(|| "PayPal row not found.".to_string())?;
    let pp = NaiveDate::parse_from_str(&pp_date, "%Y-%m-%d").map_err(|e| e.to_string())?;

    let mut stmt = conn
        .prepare(
            "SELECT id, date, description, amount FROM transactions
             WHERE ignored = 0 AND (amount < 0) = (?1 < 0)
               AND ABS(amount - ?1) <= 2.00
               AND (external_source IS NULL OR external_source <> 'paypal_csv')",
        )
        .map_err(db_err)?;
    let mut rows: Vec<BankRef> = stmt
        .query_map(rusqlite::params![gross], |r| {
            Ok(BankRef {
                id: r.get(0)?,
                date: r.get(1)?,
                description: r.get(2)?,
                amount: r.get(3)?,
            })
        })
        .map_err(db_err)?
        .filter_map(|r| r.ok())
        .filter(|b| {
            NaiveDate::parse_from_str(&b.date, "%Y-%m-%d")
                .map(|bd| (bd - pp).num_days().abs() <= 14)
                .unwrap_or(false)
        })
        .collect();
    // PayPal-looking first, then nearest amount.
    rows.sort_by(|a, b| {
        let pa = looks_like_paypal(&a.description);
        let pb = looks_like_paypal(&b.description);
        pb.cmp(&pa)
            .then((a.amount - gross).abs().partial_cmp(&(b.amount - gross).abs()).unwrap())
    });
    rows.truncate(25);
    Ok(rows)
}

/// Point a PayPal row at a specific bank transaction and enrich it.
#[tauri::command]
pub fn set_paypal_match(state: State<AppState>, row_id: String, transaction_id: String) -> Result<(), String> {
    let conn = state.db.lock().map_err(|e| e.to_string())?;
    set_paypal_match_core(&conn, &row_id, &transaction_id)
}

fn set_paypal_match_core(conn: &Connection, row_id: &str, transaction_id: &str) -> Result<(), String> {
    let f = row_fields(conn, row_id)?;
    enrich_transaction(
        conn,
        transaction_id,
        &Enrichment {
            merchant: f.name.as_deref(),
            article: f.description.as_deref(),
            pp_txid: f.pp_txid.as_deref(),
            related_txid: f.related_txid.as_deref(),
            reason: "Manually linked by user.",
            confidence: 1.0,
        },
    )?;
    conn.execute(
        "UPDATE paypal_import_rows SET matched_transaction_id = ?2, match_status = 'matched', match_confidence = 1.0, match_source = 'manual', updated_at = ?3 WHERE id = ?1",
        rusqlite::params![row_id, transaction_id, now_iso()],
    )
    .map_err(db_err)?;
    Ok(())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaypalDeleteResult {
    /// PayPal import sessions removed (their rows cascade-delete with them).
    pub imports_deleted: usize,
    /// Bank transactions whose PayPal enrichment was reverted.
    pub transactions_reverted: usize,
}

/// Revert all PayPal enrichment fields on a transaction back to their unenriched
/// state. The original/preserved bank description and the transaction itself are
/// never touched — only the PayPal-derived columns are cleared (§12).
fn revert_paypal_enrichment(conn: &Connection) -> Result<usize, String> {
    let n = conn
        .execute(
            "UPDATE transactions SET
                enriched_description = NULL,
                merchant_name = NULL,
                paypal_article_name = NULL,
                extracted_bank_merchant = NULL,
                paypal_related_transaction_id = NULL,
                enrichment_reason = NULL,
                external_source = NULL,
                external_transaction_id = NULL,
                enrichment_status = 'none',
                enrichment_confidence = 0.0,
                updated_at = ?1
             WHERE external_source = 'paypal_csv'",
            [now_iso()],
        )
        .map_err(db_err)?;
    Ok(n)
}

fn delete_all_paypal_core(conn: &mut Connection) -> Result<PaypalDeleteResult, String> {
    let tx = conn.transaction().map_err(db_err)?;
    let imports: usize = tx
        .query_row("SELECT COUNT(*) FROM paypal_imports", [], |r| r.get::<_, i64>(0).map(|n| n as usize))
        .map_err(db_err)?;
    let reverted = revert_paypal_enrichment(&tx)?;
    // Delete child rows first so this works whether or not FK cascade is enabled.
    tx.execute("DELETE FROM paypal_import_rows", []).map_err(db_err)?;
    tx.execute("DELETE FROM paypal_imports", []).map_err(db_err)?;
    tx.commit().map_err(db_err)?;
    Ok(PaypalDeleteResult { imports_deleted: imports, transactions_reverted: reverted })
}

/// Danger zone: delete every PayPal import and row, and revert all PayPal
/// enrichment on bank transactions. Bank transactions and their original
/// descriptions are preserved — only PayPal-derived data is removed.
#[tauri::command]
pub fn delete_all_paypal_data(state: State<AppState>) -> Result<PaypalDeleteResult, String> {
    let mut conn = state.db.lock().map_err(|e| e.to_string())?;
    delete_all_paypal_core(&mut conn)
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

    fn add_bank_tx(conn: &Connection, id: &str, date: &str, desc: &str, amount: f64) {
        let now = now_iso();
        conn.execute(
            "INSERT INTO transactions (id, date, description, original_description, amount, type, category_id, source_row_hash, needs_review, ignored, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?3, ?4, 'expense', 'unknown', ?5, 1, 0, ?6, ?6)",
            rusqlite::params![id, date, desc, amount, new_id(), now],
        )
        .unwrap();
    }

    #[test]
    fn parse_amount_and_date_variants() {
        assert_eq!(parse_amount("-29,99"), Some(-29.99));
        assert_eq!(parse_amount("-29.99"), Some(-29.99));
        assert_eq!(parse_amount("1.234,56"), Some(1234.56));
        assert_eq!(parse_date("2026-06-11").as_deref(), Some("2026-06-11"));
        assert_eq!(parse_date("11.06.2026").as_deref(), Some("2026-06-11"));
        assert_eq!(parse_date("13/06/2026").as_deref(), Some("2026-06-13")); // day-first
        assert_eq!(parse_date("06/13/2026").as_deref(), Some("2026-06-13")); // month-first forced
    }

    #[test]
    fn high_confidence_match_auto_enriches() {
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-06-12", "PAYPAL EUROPE S.A.R.L. ET CIE", -29.99);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_test.csv");
        std::fs::write(
            &path,
            "Date,Name,Type,Status,Currency,Gross,Fee,Net,Transaction ID\n\
             2026-06-11,Steam Games,Payment,Completed,EUR,-29.99,0.00,-29.99,ABC123\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.row_count, 1);
        assert_eq!(res.matched_count, 1);

        let (enriched, merchant, src, txid, status): (Option<String>, Option<String>, Option<String>, Option<String>, String) = conn
            .query_row(
                "SELECT enriched_description, merchant_name, external_source, external_transaction_id, enrichment_status FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(enriched.as_deref(), Some("Steam Games"));
        assert_eq!(merchant.as_deref(), Some("Steam Games"));
        assert_eq!(src.as_deref(), Some("paypal_csv"));
        assert_eq!(txid.as_deref(), Some("ABC123"));
        assert_eq!(status, "matched");

        // Original bank description preserved.
        let orig: String = conn
            .query_row("SELECT original_description FROM transactions WHERE id='b1'", [], |r| r.get(0))
            .unwrap();
        assert!(orig.contains("PAYPAL EUROPE"));

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn ambiguous_same_amount_not_auto_applied() {
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-06-12", "PAYPAL *ONE", -20.00);
        add_bank_tx(&conn, "b2", "2026-06-12", "PAYPAL *TWO", -20.00);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_ambig.csv");
        std::fs::write(
            &path,
            "Date,Name,Type,Currency,Gross,Transaction ID\n\
             2026-06-11,Some Shop,Payment,EUR,-20.00,XYZ\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 0);
        assert_eq!(res.ambiguous_count, 1);
        // Neither bank tx was enriched.
        let enriched: i64 = conn
            .query_row("SELECT COUNT(*) FROM transactions WHERE external_source IS NOT NULL", [], |r| r.get(0))
            .unwrap();
        assert_eq!(enriched, 0);

        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn matches_german_sparkasse_pp_marker_without_literal_paypal() {
        // The bank Verwendungszweck has no literal "PayPal" — only the "/PP." marker.
        let conn = fresh_db();
        add_bank_tx(
            &conn,
            "b1",
            "2026-02-27",
            "1048523173030/PP.3573.PP/. itch.io, Ihr Einkauf bei itch.io",
            -1.05,
        );

        let dir = std::env::temp_dir();
        let path = dir.join("pp_de.csv");
        // German PayPal export: BOM, comma decimals, DD.MM.YYYY, German headers.
        std::fs::write(
            &path,
            "\u{feff}\"Datum\",\"Name\",\"Typ\",\"Status\",\"Währung\",\"Brutto\",\"Gebühr\",\"Netto\",\"Transaktionscode\"\n\
             \"25.02.2026\",\"itch.io\",\"Zahlung\",\"Abgeschlossen\",\"EUR\",\"-1,05\",\"0,00\",\"-1,05\",\"ABC999\"\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 1, "PP. marker row should auto-match");

        let (enriched, src): (Option<String>, Option<String>) = conn
            .query_row(
                "SELECT enriched_description, external_source FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(enriched.as_deref(), Some("itch.io"));
        assert_eq!(src.as_deref(), Some("paypal_csv"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn classify_row_drops_technical_rows() {
        // Memo balance-impact, authorization, and bank top-up are ignored.
        assert_eq!(classify_row(Some("Memo"), Some("Allgemeine Zahlung"), Some("Abgeschlossen"), -5.0), RowKind::Ignore);
        assert_eq!(classify_row(Some("Soll"), Some("Allgemeine Autorisierung"), Some("Abgeschlossen"), -5.0), RowKind::Ignore);
        assert_eq!(classify_row(Some("Haben"), Some("Bankgutschrift auf PayPal-Konto"), Some("Abgeschlossen"), 5.0), RowKind::Ignore);
        // Currency conversion is its own kind.
        assert_eq!(classify_row(Some("Soll"), Some("Allgemeine Währungsumrechnung"), Some("Abgeschlossen"), -4.5), RowKind::Conversion);
        // Canonical completed negative debit.
        assert_eq!(classify_row(Some("Soll"), Some("Zahlung im Einzugsverfahren mit Zahlungsrechnung"), Some("Abgeschlossen"), -9.99), RowKind::Canonical);
        // Positive credit is "other" (not a debit candidate).
        assert_eq!(classify_row(Some("Haben"), Some("Allgemeine Zahlung"), Some("Abgeschlossen"), 9.99), RowKind::Other);
        // No German columns (English export): negative gross falls back to canonical.
        assert_eq!(classify_row(None, None, None, -3.0), RowKind::Canonical);
    }

    #[test]
    fn extract_bank_merchant_from_verwendungszweck() {
        assert_eq!(
            extract_bank_merchant("1048504410544/PP.3573.PP/. Twitch Interactive Germany GmbH, Ihr Einkauf bei Twitch Interactive Germany GmbH").as_deref(),
            Some("Twitch Interactive Germany GmbH"),
        );
        assert_eq!(
            extract_bank_merchant("1048523173030/PP.3573.PP/. itch.io, Ihr Einkauf bei itch.io").as_deref(),
            Some("itch.io"),
        );
        assert_eq!(extract_bank_merchant("REWE SAGT DANKE"), None);
    }

    #[test]
    fn ignores_technical_rows_and_dedupes_codes() {
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-02-27", "1048523173030/PP.3573.PP/. itch.io, Ihr Einkauf bei itch.io", -1.05);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_classify.csv");
        // An authorization row (ignored), a Memo row (ignored), and two completed
        // debit rows sharing one Transaktionscode (deduped to one candidate).
        std::fs::write(
            &path,
            "\u{feff}\"Datum\",\"Name\",\"Typ\",\"Status\",\"Auswirkung auf Guthaben\",\"Währung\",\"Brutto\",\"Transaktionscode\",\"Zugehöriger Transaktionscode\"\n\
             \"24.02.2026\",\"itch.io\",\"Allgemeine Autorisierung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-1,05\",\"AUTH1\",\"\"\n\
             \"25.02.2026\",\"itch.io\",\"Zahlung\",\"Abgeschlossen\",\"Memo\",\"EUR\",\"-1,05\",\"PAY1\",\"\"\n\
             \"25.02.2026\",\"itch.io\",\"Zahlung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-1,05\",\"PAY1\",\"\"\n\
             \"25.02.2026\",\"itch.io\",\"Zahlung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-1,05\",\"PAY1\",\"\"\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.ignored_count, 2, "authorization + memo rows ignored");
        assert_eq!(res.row_count, 1, "duplicate PAY1 rows collapse to one candidate");
        assert_eq!(res.matched_count, 1);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn enrichment_stores_split_fields() {
        // Article name (Artikelbezeichnung) is distinct from the merchant (Name);
        // the bank row carries a /PP. merchant. All three must be stored separately.
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-02-27", "1048523173030/PP.3573.PP/. itch.io, Ihr Einkauf bei itch.io", -1.05);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_split.csv");
        std::fs::write(
            &path,
            "\u{feff}\"Datum\",\"Name\",\"Typ\",\"Status\",\"Auswirkung auf Guthaben\",\"Währung\",\"Brutto\",\"Transaktionscode\",\"Artikelbezeichnung\"\n\
             \"25.02.2026\",\"itch.io\",\"Zahlung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-1,05\",\"PAY1\",\"Indie Game Bundle\"\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 1);

        let (article, merchant, extracted, reason, enriched): (Option<String>, Option<String>, Option<String>, Option<String>, Option<String>) = conn
            .query_row(
                "SELECT paypal_article_name, merchant_name, extracted_bank_merchant, enrichment_reason, enriched_description FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)),
            )
            .unwrap();
        assert_eq!(article.as_deref(), Some("Indie Game Bundle"));
        assert_eq!(merchant.as_deref(), Some("itch.io"));
        assert_eq!(extracted.as_deref(), Some("itch.io"), "extracted from bank /PP. text");
        assert!(reason.as_deref().unwrap_or("").starts_with("Matched:"));
        // Enriched display = merchant + article/Betreff/Hinweis combined.
        assert_eq!(enriched.as_deref(), Some("itch.io · Indie Game Bundle"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn coverage_warning_flags_narrow_export() {
        let bank = vec![
            BankRef { id: "b1".into(), date: "2026-02-03".into(), description: "PAYPAL".into(), amount: -5.0 },
            BankRef { id: "b2".into(), date: "2026-02-26".into(), description: "PAYPAL".into(), amount: -9.0 },
        ];
        // PayPal export only covers mid-February → misses the late-Jan/early-Mar buffer.
        let narrow = coverage_warnings(
            NaiveDate::from_ymd_opt(2026, 2, 10),
            NaiveDate::from_ymd_opt(2026, 2, 15),
            &bank,
        );
        assert_eq!(narrow.len(), 1, "narrow export should warn");
        // A buffered export (late Jan → early Mar) is fine.
        let wide = coverage_warnings(
            NaiveDate::from_ymd_opt(2026, 1, 25),
            NaiveDate::from_ymd_opt(2026, 3, 5),
            &bank,
        );
        assert!(wide.is_empty(), "buffered export should not warn");
    }

    #[test]
    fn looks_like_paypal_detects_markers() {
        assert!(looks_like_paypal("PAYPAL EUROPE S.A.R.L. ET CIE S.C.A."));
        assert!(looks_like_paypal("1048523173030/PP.3573.PP/. itch.io"));
        assert!(!looks_like_paypal("REWE SAGT DANKE"));
    }

    /// End-to-end check against the user's real Sparkasse + PayPal exports. Seeds
    /// every PayPal-looking bank row from the five monthly bank CSVs, then runs the
    /// real importer on the "Guthaben relevante" PayPal export. Ignored by default
    /// (depends on local files outside the repo). Run with:
    ///   cargo test paypal::tests::real_data -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_data_reference_matching_matches_195() {
        use std::path::Path;
        let pp = "C:/Users/tect0/Documents/Private/PayPal/january-may-paypal.CSV";
        if !Path::new(pp).exists() {
            eprintln!("skipping: real data not present");
            return;
        }
        let bank_files = [
            "umsatz-januar.CSV",
            "umsatz-februar.CSV",
            "umsatz.märz.CSV",
            "umsatz-april.CSV",
            "umsatz-mai.CSV",
        ];

        let mut conn = fresh_db();
        let mut seeded = 0;
        for f in bank_files {
            let path = format!("C:/Users/tect0/Documents/Private/Bank/{f}");
            let bytes = match std::fs::read(&path) {
                Ok(b) => b,
                Err(_) => continue,
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let mut rdr = csv::ReaderBuilder::new()
                .delimiter(b';')
                .has_headers(true)
                .flexible(true)
                .from_reader(text.as_bytes());
            let headers: Vec<String> = rdr.headers().unwrap().iter().map(|h| h.trim().to_lowercase()).collect();
            let vz = headers.iter().position(|h| h == "verwendungszweck").unwrap();
            let bt = headers.iter().position(|h| h == "betrag").unwrap();
            for rec in rdr.records() {
                let rec = rec.unwrap();
                let desc = rec.get(vz).unwrap_or("").trim().to_string();
                let amt_raw = rec.get(bt).unwrap_or("").trim();
                let amount = parse_amount(amt_raw).unwrap_or(0.0);
                // Only seed PayPal-looking debits (what the bank importer would carry).
                if looks_like_paypal(&desc) || extract_bank_reference(&desc).is_some() {
                    add_bank_tx(&conn, &new_id(), "2026-01-15", &desc, amount);
                    seeded += 1;
                }
            }
        }
        eprintln!("seeded {seeded} PayPal-looking bank rows");

        let res = import_paypal(&mut conn, pp).unwrap();
        eprintln!(
            "row_count={} matched={} by_reference={} unmatched={} ignored={}",
            res.row_count, res.matched_count, res.reference_matched_count, res.unmatched_count, res.ignored_count
        );
        assert_eq!(res.matched_count, 195, "all 195 bank PayPal rows should match");
        assert_eq!(res.reference_matched_count, 195, "all via Bankreferenz");
    }

    #[test]
    fn delete_all_paypal_data_reverts_enrichment_and_clears_imports() {
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-06-12", "PAYPAL EUROPE S.A.R.L. ET CIE", -29.99);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_delete.csv");
        std::fs::write(
            &path,
            "Date,Name,Type,Status,Currency,Gross,Fee,Net,Transaction ID\n\
             2026-06-11,Steam Games,Payment,Completed,EUR,-29.99,0.00,-29.99,ABC123\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 1);

        let r = delete_all_paypal_core(&mut conn).unwrap();
        assert_eq!(r.imports_deleted, 1);
        assert_eq!(r.transactions_reverted, 1);

        // Imports and rows are gone.
        let imports: i64 = conn.query_row("SELECT COUNT(*) FROM paypal_imports", [], |r| r.get(0)).unwrap();
        let rows: i64 = conn.query_row("SELECT COUNT(*) FROM paypal_import_rows", [], |r| r.get(0)).unwrap();
        assert_eq!(imports, 0);
        assert_eq!(rows, 0);

        // The bank transaction is preserved but un-enriched.
        let (orig, enriched, src, status): (String, Option<String>, Option<String>, String) = conn
            .query_row(
                "SELECT original_description, enriched_description, external_source, enrichment_status FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert!(orig.contains("PAYPAL EUROPE"));
        assert_eq!(enriched, None);
        assert_eq!(src, None);
        assert_eq!(status, "none");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn extract_bank_reference_from_verwendungszweck() {
        assert_eq!(
            extract_bank_reference("1049937712059/PP.3573.PP/. , Ihr Einkauf bei").as_deref(),
            Some("1049937712059"),
        );
        assert_eq!(
            extract_bank_reference("1047923715312/. eBay S.a r.l., Ihr Einkauf bei eBay").as_deref(),
            Some("1047923715312"),
        );
        assert_eq!(extract_bank_reference("REWE SAGT DANKE"), None);
        assert_eq!(extract_bank_reference("12/34"), None); // too short to be a reference
    }

    #[test]
    fn bankreferenz_match_is_deterministic_with_partial_balance() {
        // The bank only debited 9,65 (PayPal balance covered the rest of the 45,17
        // purchase). Match must still succeed on the Bankreferenz, and the bank
        // amount must equal the Bankgutschrift Brutto, not the purchase amount.
        let conn = fresh_db();
        add_bank_tx(
            &conn,
            "b1",
            "2026-01-05",
            "1049937712059/PP.3573.PP/. Steam, Ihr Einkauf bei Steam",
            -9.65,
        );

        let dir = std::env::temp_dir();
        let path = dir.join("pp_ref.csv");
        std::fs::write(
            &path,
            "\u{feff}\"Datum\",\"Name\",\"Typ\",\"Status\",\"Auswirkung auf Guthaben\",\"Währung\",\"Brutto\",\"Transaktionscode\",\"Zugehöriger Transaktionscode\",\"Bankreferenz\",\"Artikelbezeichnung\"\n\
             \"02.01.2026\",\"Steam Games\",\"Zahlung im Einzugsverfahren mit Zahlungsrechnung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-45,17\",\"P1\",\"\",\"\",\"Game Credit\"\n\
             \"03.01.2026\",\"\",\"Bankgutschrift auf PayPal-Konto\",\"Ausstehend\",\"Haben\",\"EUR\",\"9,65\",\"BG1\",\"P1\",\"1049937712059\",\"\"\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 1);
        assert_eq!(res.reference_matched_count, 1);
        assert_eq!(res.row_count, 1, "one canonical entry from the anchored purchase");

        let (enriched, merchant, src, conf): (Option<String>, Option<String>, Option<String>, f64) = conn
            .query_row(
                "SELECT enriched_description, merchant_name, external_source, enrichment_confidence FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(merchant.as_deref(), Some("Steam Games"));
        assert_eq!(enriched.as_deref(), Some("Steam Games · Game Credit"));
        assert_eq!(src.as_deref(), Some("paypal_csv"));
        assert!((conf - 1.0).abs() < 1e-9);

        let source: String = conn
            .query_row("SELECT match_source FROM paypal_import_rows", [], |r| r.get(0))
            .unwrap();
        assert_eq!(source, "bank_reference");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn unanchored_payment_falls_back_to_fuzzy_match() {
        // In a Guthaben-relevante export (Bankgutschrift anchors present) a payment
        // with no anchor of its own (paid from PayPal balance, or the anchor's
        // Bankgutschrift row simply isn't in this export's date range) still gets a
        // fuzzy-matching attempt against a same-amount, nearby-dated PayPal-looking
        // bank row instead of being silently ignored (too many otherwise-real
        // matches were being missed this way).
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-01-05", "1049937712059/PP.3573.PP/. Steam", -9.65);
        add_bank_tx(&conn, "b2", "2026-01-06", "PAYPAL EUROPE SARL", -5.00);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_balance.csv");
        std::fs::write(
            &path,
            "\u{feff}\"Datum\",\"Name\",\"Typ\",\"Status\",\"Auswirkung auf Guthaben\",\"Währung\",\"Brutto\",\"Transaktionscode\",\"Zugehöriger Transaktionscode\",\"Bankreferenz\"\n\
             \"02.01.2026\",\"Steam Games\",\"Zahlung im Einzugsverfahren mit Zahlungsrechnung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-9,65\",\"P1\",\"\",\"\"\n\
             \"03.01.2026\",\"\",\"Bankgutschrift auf PayPal-Konto\",\"Ausstehend\",\"Haben\",\"EUR\",\"9,65\",\"BG1\",\"P1\",\"1049937712059\"\n\
             \"04.01.2026\",\"Some Friend\",\"Allgemeine Zahlung\",\"Abgeschlossen\",\"Soll\",\"EUR\",\"-5,00\",\"P2\",\"\",\"\"\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.matched_count, 2, "both the anchored and the fuzzy-fallback payment match");
        assert_eq!(res.row_count, 2);

        // b2 (the same-amount PayPal bank row) is now enriched via the fuzzy path.
        let b2_src: Option<String> = conn
            .query_row("SELECT external_source FROM transactions WHERE id='b2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(b2_src.as_deref(), Some("paypal_csv"));
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn no_paypal_bank_tx_leaves_unmatched() {
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-06-12", "REWE SAGT DANKE", -29.99); // not PayPal

        let dir = std::env::temp_dir();
        let path = dir.join("pp_unmatched.csv");
        std::fs::write(
            &path,
            "Date,Name,Currency,Gross,Transaction ID\n2026-06-11,Steam,EUR,-29.99,ABC\n",
        )
        .unwrap();

        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.unmatched_count, 1);
        assert_eq!(res.matched_count, 0);
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn review_actions_list_set_confirm_ignore() {
        // Ambiguous import leaves a row needing manual review.
        let conn = fresh_db();
        add_bank_tx(&conn, "b1", "2026-06-12", "PAYPAL *ONE", -20.00);
        add_bank_tx(&conn, "b2", "2026-06-12", "PAYPAL *TWO", -20.00);

        let dir = std::env::temp_dir();
        let path = dir.join("pp_review.csv");
        std::fs::write(
            &path,
            "Date,Name,Type,Currency,Gross,Transaction ID\n\
             2026-06-11,Some Shop,Payment,EUR,-20.00,XYZ\n",
        )
        .unwrap();
        let mut conn = conn;
        let res = import_paypal(&mut conn, path.to_str().unwrap()).unwrap();
        assert_eq!(res.ambiguous_count, 1);
        let _ = std::fs::remove_file(&path);

        // The row is listed; filtering by a non-matching status hides it.
        let all = list_paypal_matches_core(&conn, None).unwrap();
        assert_eq!(all.len(), 1);
        let row_id = all[0].id.clone();
        assert_eq!(list_paypal_matches_core(&conn, Some("matched".into())).unwrap().len(), 0);
        assert_eq!(list_paypal_matches_core(&conn, Some("all".into())).unwrap().len(), 1);

        // Manual candidates include both same-amount PayPal-looking bank rows.
        let cands = list_manual_bank_candidates_core(&conn, &row_id).unwrap();
        assert!(cands.iter().any(|c| c.id == "b1"));
        assert!(cands.iter().any(|c| c.id == "b2"));
        assert!(list_manual_bank_candidates_core(&conn, "ghost").is_err());

        // Manually link to b1: it enriches and marks the row matched.
        set_paypal_match_core(&conn, &row_id, "b1").unwrap();
        let (src, enriched, status): (Option<String>, Option<String>, String) = conn
            .query_row(
                "SELECT external_source, enriched_description, enrichment_status FROM transactions WHERE id='b1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(src.as_deref(), Some("paypal_csv"));
        assert_eq!(enriched.as_deref(), Some("Some Shop"));
        assert_eq!(status, "matched");
        let row_status: String = conn
            .query_row("SELECT match_status FROM paypal_import_rows WHERE id=?1", [&row_id], |r| r.get(0))
            .unwrap();
        assert_eq!(row_status, "matched");

        // Now confirm succeeds (row already has the matched transaction).
        confirm_paypal_match_core(&conn, &row_id).unwrap();

        // Ignoring clears the match and flags it ignored.
        ignore_paypal_match_core(&conn, &row_id).unwrap();
        let (st, matched): (String, Option<String>) = conn
            .query_row(
                "SELECT match_status, matched_transaction_id FROM paypal_import_rows WHERE id=?1",
                [&row_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(st, "ignored");
        assert_eq!(matched, None);

        // With no bank tx selected, confirming is rejected.
        assert!(confirm_paypal_match_core(&conn, &row_id).is_err());
    }
}
