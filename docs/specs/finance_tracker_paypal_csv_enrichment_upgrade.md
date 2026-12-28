# PayPal CSV Enrichment Import Upgrade

## Purpose

This document adds a PayPal CSV enrichment workflow to the finance tracker.

Bank CSV imports create the main transactions. PayPal CSV imports should not create duplicate spending transactions by default. Instead, PayPal CSV rows should be matched to existing PayPal-related bank transactions and enrich them with better merchant/description data.

The main goal is to improve categorization of vague bank descriptions such as:

```text
PAYPAL EUROPE S.A.R.L.
PAYPAL *MERCHANT
PAYPAL PAYMENT
```

Core rule:

```text
Keep the original bank transaction intact.
Store PayPal details as enrichment data.
Use enriched descriptions for categorization when available.
```

---

# 1. Import Page Update

## 1.1 Add a second import button

On the existing Import page, add a clearly labeled PayPal import button.

Recommended layout:

```text
Import Transactions

[ Import Bank CSV ]
Upload a bank statement export to add transactions.

[ Import PayPal CSV for Enrichment ]
Upload a PayPal activity export to match and enrich existing PayPal bank transactions.
```

If the button text is too long, use:

```text
Import PayPal CSV
```

and add helper text:

```text
Matches PayPal activity to existing bank transactions and improves descriptions.
```

The PayPal CSV button must be visually separate from the normal bank CSV import. The user must understand that this is an enrichment import, not a second bank account import.

---

# 2. Feature Concept

## 2.1 What this feature does

The feature imports PayPal CSV rows and tries to match them to already imported bank transactions.

After a successful match, the app enriches the bank transaction with:

```text
PayPal merchant/name
PayPal description
PayPal transaction id
PayPal type/status
Enriched description
Enrichment confidence
External source = paypal_csv
```

This gives the categorization rules better text to work with.

## 2.2 What this feature must not do

Do not:

```text
overwrite original bank description
delete original bank transaction data
create duplicate spending transactions by default
silently apply uncertain matches
mark ambiguous PayPal rows as matched without confirmation
```

The PayPal CSV is an enrichment source. It is not the source of truth for bank account movement.

---

# 3. Example

## Before enrichment

Bank transaction:

```text
Date: 2026-06-12
Description: PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.
Amount: -29.99 €
Category: Unknown
```

PayPal CSV row:

```text
Date: 2026-06-11
Name: Steam Games
Type: Payment
Gross: -29.99 €
Transaction ID: ABC123
```

## After enrichment

Transaction inside the app:

```text
Original bank description: PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.
Enriched description: Steam Games
Merchant name: Steam Games
External source: paypal_csv
External transaction id: ABC123
Category: Gaming
```

The original bank description must remain visible in the transaction detail view.

---

# 4. Database Updates

## 4.1 Extend transactions

Add enrichment fields to the existing `transactions` table.

```sql
ALTER TABLE transactions ADD COLUMN original_description TEXT;
ALTER TABLE transactions ADD COLUMN enriched_description TEXT;
ALTER TABLE transactions ADD COLUMN merchant_name TEXT;
ALTER TABLE transactions ADD COLUMN external_source TEXT;
ALTER TABLE transactions ADD COLUMN external_transaction_id TEXT;
ALTER TABLE transactions ADD COLUMN enrichment_status TEXT NOT NULL DEFAULT 'none';
ALTER TABLE transactions ADD COLUMN enrichment_confidence REAL NOT NULL DEFAULT 0.0;
```

If `original_description` is empty after migration, initialize it with the current transaction description.

Recommended semantics:

```text
original_description = original bank statement text
enriched_description = optional PayPal-enhanced description
merchant_name = merchant/name from PayPal if available
external_source = paypal_csv
external_transaction_id = PayPal transaction id if available
enrichment_status = none | candidate | matched | ambiguous | ignored
enrichment_confidence = 0.0 - 1.0
```

---

## 4.2 Add paypal_imports table

```sql
CREATE TABLE IF NOT EXISTS paypal_imports (
    id TEXT PRIMARY KEY,
    filename TEXT NOT NULL,
    imported_at TEXT NOT NULL,
    row_count INTEGER NOT NULL DEFAULT 0,
    matched_count INTEGER NOT NULL DEFAULT 0,
    candidate_count INTEGER NOT NULL DEFAULT 0,
    unmatched_count INTEGER NOT NULL DEFAULT 0,
    ambiguous_count INTEGER NOT NULL DEFAULT 0,
    notes TEXT
);
```

---

## 4.3 Add paypal_import_rows table

```sql
CREATE TABLE IF NOT EXISTS paypal_import_rows (
    id TEXT PRIMARY KEY,
    import_id TEXT NOT NULL,
    paypal_transaction_id TEXT,
    paypal_date TEXT NOT NULL,
    paypal_name TEXT,
    paypal_type TEXT,
    paypal_status TEXT,
    paypal_currency TEXT,
    paypal_gross_amount REAL NOT NULL,
    paypal_fee_amount REAL,
    paypal_net_amount REAL,
    paypal_description TEXT,
    paypal_raw_row_json TEXT NOT NULL,
    matched_transaction_id TEXT,
    match_status TEXT NOT NULL DEFAULT 'unmatched',
    match_confidence REAL NOT NULL DEFAULT 0.0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed `match_status` values:

```text
unmatched
candidate
matched
ignored
ambiguous
```

---

# 5. PayPal CSV Parsing

PayPal CSV exports can differ depending on export settings and locale. The importer should support flexible column detection.

Try to detect these fields:

```text
Date
Name
Type
Status
Currency
Gross
Fee
Net
Transaction ID
Description
```

Minimum required fields:

```text
date
amount
currency
name or description
```

Preferred fields:

```text
transaction_id
type
status
gross
fee
net
```

MVP behavior:

```text
Auto-detect known PayPal column names.
Show a preview before importing.
Show a clear error if required columns are missing.
```

Use the gross amount as the primary amount for bank matching by default. Keep fee and net values for transparency.

---

# 6. Matching Logic

## 6.1 Candidate requirements

A PayPal row can match a bank transaction if:

```text
bank transaction description contains PAYPAL
amount matches or nearly matches
date is close
currency matches if available
bank transaction is not already matched to another PayPal row
PayPal row is not already matched
```

## 6.2 Match confidence levels

High confidence:

```text
amount exact or within 0.01 €
date difference <= 3 days
bank description contains PAYPAL
unique candidate
```

Medium confidence:

```text
amount within 1.00 €
date difference <= 7 days
bank description contains PAYPAL
```

Low confidence or ambiguous:

```text
same amount appears multiple times near the same date
multiple PayPal rows could match one bank transaction
multiple bank transactions could match one PayPal row
currency conversion suspected
refund/reversal ambiguity
```

## 6.3 Suggested scoring

Use a simple confidence score:

```text
amount exact: +0.45
amount within tolerance: +0.30
date within 1 day: +0.25
date within 3 days: +0.20
date within 7 days: +0.10
bank description contains PAYPAL: +0.20
currency matches: +0.10
unique candidate: +0.15
multiple candidates: -0.25
refund/reversal ambiguity: -0.20
```

Clamp between:

```text
0.0 and 1.0
```

Suggested thresholds:

```text
>= 0.85 -> auto-match
0.60 - 0.84 -> candidate, user confirmation required
< 0.60 -> unmatched
```

---

# 7. Enrichment Behavior

## 7.1 High-confidence matches

For high-confidence matches:

```text
set paypal_import_rows.match_status = matched
set paypal_import_rows.matched_transaction_id
update transaction enrichment fields
```

Transaction update:

```text
enriched_description = PayPal name or PayPal description
merchant_name = PayPal name
external_source = paypal_csv
external_transaction_id = PayPal transaction id
enrichment_status = matched
enrichment_confidence = calculated confidence
```

## 7.2 Medium-confidence matches

For medium-confidence matches:

```text
set match_status = candidate
show in PayPal import review
do not update transaction until user confirms
```

Actions:

```text
Confirm Match
Ignore Match
Select Different Transaction
Open Transaction
```

## 7.3 Ambiguous matches

If multiple candidates exist:

```text
set match_status = ambiguous
require user confirmation
```

Do not auto-apply ambiguous matches.

## 7.4 Unmatched rows

For unmatched PayPal rows:

```text
store row
show as unmatched
do not create a bank transaction by default
```

Reason: some PayPal transactions may be funded from PayPal balance or another account and may not appear in the imported bank statement.

---

# 8. PayPal Import Result UI

After importing a PayPal CSV, show a result screen.

Summary:

```text
Rows imported
Auto-matched
Needs confirmation
Unmatched
Ambiguous
```

Example:

```text
Imported 42 PayPal rows.
18 auto-matched.
9 need confirmation.
13 unmatched.
2 ambiguous.
```

## Match review table

Columns:

```text
PayPal Date
PayPal Name
PayPal Amount
Bank Date
Bank Description
Bank Amount
Confidence
Status
Action
```

Actions:

```text
Confirm
Ignore
Choose Different Match
Open Transaction
```

---

# 9. Transaction Detail UI

In the transaction detail view, show both the original bank description and PayPal enrichment.

Example:

```text
Original Bank Description:
PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.

Enriched PayPal Description:
Steam Games

Merchant:
Steam Games

Source:
PayPal CSV

Confidence:
94 %
```

Do not hide the original bank description.

---

# 10. Categorization Integration

## 10.1 Categorization text priority

When categorizing a transaction, use this priority:

```text
1. enriched_description
2. merchant_name
3. original_description
4. raw bank description
```

Example:

```text
Enriched description: Steam Games
Rule: STEAM -> Gaming
Result: Gaming
```

## 10.2 Reapply rules after enrichment

After PayPal enrichment, offer:

```text
Reapply Categorization Rules
```

Recommended prompt after import:

```text
PayPal enrichment completed.
Do you want to reapply categorization rules to enriched transactions?
```

MVP behavior:

```text
Only run rules on newly enriched transactions that are not manually confirmed.
Do not overwrite manually confirmed categories.
```

## 10.3 Review screen integration

If enriched PayPal transactions still need review, show a badge:

```text
PayPal enriched
```

This tells the user that better description data is available.

---

# 11. Edge Cases

## 11.1 PayPal balance payments

Some PayPal transactions may not appear in the bank statement because they were paid from PayPal balance.

Behavior:

```text
leave unmatched
do not create transaction automatically
```

## 11.2 Currency conversion

If PayPal currency differs from bank currency:

```text
do not auto-match unless amounts clearly align
mark as candidate or ambiguous
```

Currency conversion support is not part of MVP.

## 11.3 Refunds

If PayPal row type indicates refund:

```text
match against positive bank transaction if available
otherwise leave unmatched/candidate
```

Do not treat refunds as normal expenses.

## 11.4 Fees

Keep PayPal fee and net values, but do not use them as the primary matching amount unless needed.

## 11.5 Multiple same amounts

If two PayPal purchases have the same amount around the same date:

```text
mark ambiguous
require user confirmation
```

---

# 12. Implementation Order

## Step 1: Import page button

Implement:

```text
Import PayPal CSV for Enrichment button
helper text
file picker
```

Acceptance criteria:

```text
Import page clearly distinguishes bank CSV import from PayPal enrichment import.
```

## Step 2: Database tables and fields

Implement:

```text
transaction enrichment fields
paypal_imports
paypal_import_rows
```

Acceptance criteria:

```text
Original bank descriptions are preserved.
PayPal rows can be stored.
Import sessions can be tracked.
```

## Step 3: CSV parser

Implement:

```text
PayPal CSV parsing
column detection
preview
clear validation errors
```

Acceptance criteria:

```text
User can import a PayPal CSV file.
Required fields are detected or a clear error is shown.
```

## Step 4: Matching engine

Implement:

```text
amount matching
date-window matching
PayPal bank-description filter
confidence scoring
ambiguous match handling
```

Acceptance criteria:

```text
High-confidence matches are detected.
Medium-confidence matches are shown as candidates.
Ambiguous matches are not auto-applied.
```

## Step 5: Enrichment update

Implement:

```text
update matched transactions with PayPal enrichment fields
keep original_description unchanged
set enrichment_status and confidence
```

Acceptance criteria:

```text
Matched bank transactions show PayPal-enriched descriptions.
Original bank description is still visible.
```

## Step 6: Match review UI

Implement:

```text
import summary
match review table
confirm/ignore/select different match actions
```

Acceptance criteria:

```text
User can review and confirm uncertain PayPal matches.
```

## Step 7: Categorization integration

Implement:

```text
categorization uses enriched_description and merchant_name first
reapply rules option after enrichment
do not overwrite manually confirmed categories
```

Acceptance criteria:

```text
Enriched PayPal transactions categorize better.
Manual category decisions are preserved.
```

---

# 13. Non-Goals

Do not build now:

```text
PayPal API integration
automatic PayPal login
standalone PayPal account import
currency conversion engine
business PayPal fee accounting
cloud sync
external AI matching
```

---

# 14. Full Acceptance Criteria

The upgrade is complete when:

```text
Import page has an Import PayPal CSV for Enrichment button.
PayPal CSV rows can be imported and previewed.
The app matches PayPal rows to existing bank PayPal transactions.
High-confidence matches can be applied.
Ambiguous matches require user confirmation.
Original bank descriptions are preserved.
PayPal enriched descriptions are stored separately.
Categorization prefers enriched PayPal descriptions when available.
The user can reapply categorization rules after enrichment.
Transaction detail shows original and enriched descriptions.
The feature does not create duplicate spending transactions by default.
```

---

# 15. Claude Code Instruction

Implement PayPal CSV import as an enrichment feature, not as a replacement for bank import.

The correct model is:

```text
Bank CSV import creates transactions.
PayPal CSV import enriches existing PayPal-related bank transactions.
Original bank data remains intact.
Enriched PayPal data improves categorization.
Uncertain matches require review.
```
