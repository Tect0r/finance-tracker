# PayPal CSV Matching Rules Update

## Purpose

Improve PayPal CSV enrichment by implementing the matching rules derived from the February PayPal CSV and bank Umsatz CSV comparison.

The current matching is weak because the PayPal CSV is not one clean row per bank debit. It contains technical rows, duplicate transaction-code rows, authorization rows, balance transfer rows, and currency-conversion helper rows.

The app must first normalize PayPal rows into canonical payment entries before trying to match them to bank transactions.

---

# 1. Do Not Match Against All PayPal Rows

The PayPal CSV contains multiple row types.

Do not use every PayPal CSV row as a match candidate.

First classify PayPal rows.

## Ignore These PayPal Rows For Direct Bank Matching

Ignore rows where:

```text
Auswirkung auf Guthaben = Memo
Typ = Allgemeine Autorisierung
Typ = Bankgutschrift auf PayPal-Konto
```

Reason:

These rows are not the real merchant debit that should enrich a bank transaction.

They are technical/authorization/balance rows and create duplicate or wrong matches.

---

# 2. Use Canonical Completed Payment Rows

Use PayPal rows as direct payment candidates only when:

```text
Status = Abgeschlossen
Auswirkung auf Guthaben = Soll
Brutto is negative
```

Typical usable payment types include:

```text
Zahlung im Einzugsverfahren mit Zahlungsrechnung
PayPal Express-Zahlung
Website-Zahlung
Allgemeine Zahlung
```

These rows represent real outgoing PayPal payments.

---

# 3. Handle Duplicate PayPal Transaction Codes

The PayPal CSV can contain duplicate `Transaktionscode` values.

If multiple rows share the same `Transaktionscode`, do not treat all of them as separate payments.

Rules:

```text
Group PayPal rows by Transaktionscode.
Remove Memo/authorization companion rows.
Prefer the completed negative debit row.
If a group contains multiple usable rows, choose the row that best represents the real payment amount and merchant.
If still unclear, mark the group as ambiguous.
```

Acceptance criteria:

```text
Duplicate Transaktionscode rows do not create duplicate match candidates.
```

---

# 4. Currency Conversion Rule

Some PayPal purchases use foreign currency and have a related EUR conversion row.

If there is an `Allgemeine Währungsumrechnung` row:

```text
Use the EUR conversion row for amount matching against the bank transaction.
Copy merchant/name/article data from the related original PayPal transaction.
Use Zugehöriger Transaktionscode to link conversion row and original row where available.
```

Do not match both the foreign-currency original row and the EUR conversion row as separate bank payments.

If currency conversion cannot be linked clearly:

```text
match_status = ambiguous
manual confirmation required
```

---

# 5. Bank PayPal Detection

A bank transaction is PayPal-related if any of these are true:

```text
Beguenstigter/Zahlungspflichtiger contains "PayPal"
Verwendungszweck contains "/PP."
Verwendungszweck contains "PAYPAL"
```

Matching should be case-insensitive.

Normalize whitespace, punctuation, and casing before checking.

---

# 6. Extract Merchant From Bank Verwendungszweck

Some bank PayPal rows contain a merchant name inside `Verwendungszweck`.

Example:

```text
1048504410544/PP.3573.PP/. Twitch Interactive Germany GmbH, Ihr Einkauf bei Twitch Interactive Germany GmbH
```

Extract:

```text
Twitch Interactive Germany GmbH
```

Suggested extraction rule:

```text
After "/PP.3573.PP/." or after the last "/."
Before ", Ihr Einkauf bei"
```

Store this as:

```text
extracted_bank_merchant
```

Use it as a strong matching signal.

Do not replace the original bank Verwendungszweck.

---

# 7. Matching Logic

Match canonical PayPal payments to PayPal-related bank transactions by:

```text
amount
currency
date proximity
merchant similarity if available
uniqueness
```

Do not require the bank Verwendungszweck to contain the PayPal Transaktionscode.

In the checked February files, the bank reference numbers do not reliably appear in the PayPal CSV.

---

# 8. Date Matching

Bank booking date can lag behind the PayPal transaction date.

Default rule:

```text
PayPal date should usually be before or equal to the bank booking date.
Allowed delay: 0 to 7 days.
```

Do not require same-day matching.

If PayPal date is after the bank booking date:

```text
lower confidence
or mark ambiguous
```

---

# 9. Import Range Buffer

When matching one bank month, the PayPal CSV should include a date buffer.

For a February bank CSV, the PayPal export should cover approximately:

```text
25 January to 7 March
```

General rule:

```text
PayPal export start = bank month start - 7 days
PayPal export end = bank month end + 7 days
```

Reason:

```text
PayPal transactions made near the end of January can appear in the February bank statement.
PayPal transactions made near the end of February can appear in the March bank statement.
```

The app should show a warning if the PayPal import range does not include this buffer.

---

# 10. Repeated Same-Amount Rule

If multiple PayPal rows have the same merchant and same amount near the same date, do not auto-match purely by score.

Use chronological queue matching:

```text
Group by merchant + amount + currency.
Sort PayPal candidates by PayPal date/time.
Sort bank candidates by bank booking date.
Match oldest PayPal candidate to oldest bank candidate.
```

If ambiguity remains:

```text
match_status = ambiguous
manual confirmation required
```

---

# 11. Ambiguous Cases

Mark a match as ambiguous when:

```text
same merchant + same amount appears multiple times
multiple PayPal rows could match one bank transaction
multiple bank rows could match one PayPal row
bank merchant is empty
PayPal article names differ for same amount
currency conversion is involved but cannot be linked clearly
PayPal date is after bank date
amount only loosely matches
```

Ambiguous matches must never be auto-applied.

---

# 12. Enrichment Fields

Never overwrite original bank transaction data.

Store:

```text
original_bank_description
extracted_bank_merchant
paypal_enriched_description
paypal_merchant_name
paypal_article_name
paypal_transaction_code
paypal_related_transaction_code
match_confidence
match_status
match_reason
```

Categorization should prefer:

```text
1. paypal_article_name
2. paypal_merchant_name
3. extracted_bank_merchant
4. original_bank_description
```

---

# 13. Match Status Values

Use these match statuses:

```text
unmatched
candidate
matched
ambiguous
ignored
```

Meaning:

```text
unmatched  = no plausible bank transaction found
candidate  = plausible match, user confirmation recommended
matched    = confirmed or high-confidence match
ambiguous  = multiple possible matches, no auto-apply
ignored    = user chose to ignore the PayPal row
```

---

# 14. Match Confidence Rules

High confidence:

```text
canonical PayPal payment
bank transaction is PayPal-related
same amount
same currency
PayPal date <= bank date
date difference 0-3 days
merchant matches or only one candidate exists
```

Medium confidence:

```text
canonical PayPal payment
bank transaction is PayPal-related
same or near amount
date difference 0-7 days
merchant missing or weak
```

Low confidence / ambiguous:

```text
same amount but multiple possible candidates
currency conversion unclear
date order unusual
merchant mismatch
duplicate same-amount payments
```

Auto-match only high confidence.

Everything else should go to review.

---

# 15. UI Requirements

After PayPal CSV import, show a match result summary:

```text
Imported PayPal rows
Ignored technical rows
Canonical payment candidates
Auto-matched
Needs confirmation
Ambiguous
Unmatched
```

Example labels:

```text
Ignored technical rows: Memo, authorization, bank top-up
Canonical PayPal payments: usable payment rows after cleanup
```

The review table should show:

```text
PayPal date
PayPal merchant/name
PayPal article name
PayPal amount
Bank date
Bank merchant extracted from Verwendungszweck
Bank amount
Confidence
Reason
Status
Action
```

Actions:

```text
Confirm match
Ignore
Choose different bank transaction
Open transaction
```

---

# 16. Manual Matching

Allow manual matching for ambiguous and unmatched PayPal entries.

The user should be able to:

```text
select a PayPal row
search/select a bank transaction
confirm the link
apply enrichment
```

Manual matches should set:

```text
match_status = matched
match_source = manual
match_confidence = 1.0
```

---

# 17. Non-Goals

Do not implement now:

```text
PayPal API integration
automatic PayPal login
exact Transaktionscode-only matching
currency conversion engine
standalone PayPal account import
creating new spending transactions from unmatched PayPal rows by default
```

---

# 18. Acceptance Criteria

The update is complete when:

```text
PayPal matching no longer uses all PayPal CSV rows directly.
Memo rows, Allgemeine Autorisierung rows, and Bankgutschrift auf PayPal-Konto rows are ignored for direct matching.
Canonical completed negative payment rows are used for matching.
Duplicate Transaktionscode rows do not create duplicate candidates.
Currency conversion rows are handled without double-counting.
Bank PayPal transactions are detected using PayPal markers and /PP. patterns.
Merchant names can be extracted from bank Verwendungszweck when present.
Matching uses amount, date proximity, currency, merchant similarity, and uniqueness.
PayPal export date buffer is supported or warned about.
Repeated same-amount payments are handled with chronological queue matching.
Ambiguous matches are never auto-applied.
Original bank Verwendungszweck is preserved.
PayPal enrichment fields are stored separately.
Categorization uses PayPal enrichment first.
The PayPal import result screen shows ignored rows, canonical candidates, matches, ambiguous items, and unmatched rows.
```

---

# 19. Claude Code Instruction

Implement PayPal matching as a two-step process:

```text
Step 1: Normalize PayPal CSV rows into canonical payment candidates.
Step 2: Match canonical candidates to PayPal-looking bank transactions.
```

Do not try to match every PayPal row directly.

Do not require a shared Verwendungszweck or Transaktionscode between bank and PayPal CSV.

Use amount, date delay, currency, extracted bank merchant, PayPal merchant/article name, and uniqueness.

Preserve original bank data and store PayPal data as enrichment.
