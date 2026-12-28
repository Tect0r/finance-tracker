# PayPal Bank Matching Update: Fuzzy Matching Without Shared Verwendungszweck

## Purpose

This document updates the PayPal CSV enrichment feature.

The current assumption that a bank `Verwendungszweck` can be matched directly to a PayPal CSV reference is often unreliable.

Many bank statements only show generic PayPal text, while the PayPal CSV contains the useful merchant information. Therefore, the app must not require an exact shared reference between bank CSV and PayPal CSV.

The app should match PayPal rows to bank transactions using fuzzy matching based on:

```text
bank description contains PayPal
amount
date proximity
currency
transaction direction
uniqueness of candidate
manual confirmation for ambiguous matches
```

The app must preserve the original bank description and add PayPal data as enrichment.

---

# 1. Core Problem

Bank transaction example:

```text
2026-06-14 | PAYPAL EUROPE S.A.R.L. ET CIE S.C.A. | -29.99 €
```

PayPal CSV example:

```text
2026-06-12 | Steam Games | Payment | EUR | -29.99 €
```

There may be no shared text like a transaction ID or reference that appears in both files.

The correct approach is not:

```text
bank Verwendungszweck must equal PayPal reference
```

The correct approach is:

```text
same amount
close date
bank transaction clearly looks like PayPal
unique candidate
```

---

# 2. Matching Strategy

## 2.1 Match Priority

Use this matching priority:

```text
1. Bank transaction description contains PayPal marker
2. Amount matches or nearly matches
3. Date is close
4. Currency matches
5. Direction matches: payment vs refund
6. Candidate is unique
7. PayPal row and bank transaction are not already matched
```

Do not require an exact `Verwendungszweck` match.

---

## 2.2 PayPal Bank Markers

Detect PayPal bank transactions using normalized bank description.

Common markers:

```text
PAYPAL
PAYPAL EUROPE
PAYPAL EUROPE S.A.R.L.
PAYPAL * 
PP.
```

Matching should be case-insensitive and should normalize punctuation and whitespace.

Example normalization:

```text
"PAYPAL EUROPE S.A.R.L. ET CIE S.C.A."
-> "paypal europe sarl et cie sca"
```

---

# 3. Matching Rules

## 3.1 High Confidence Match

A PayPal row can be auto-matched when all of the following are true:

```text
bank description contains PayPal marker
amount exact or within 0.01 €
date difference <= 3 days
same currency if available
only one bank candidate exists
PayPal row is not already matched
bank transaction is not already enriched
```

Result:

```text
match_status = matched
enrichment_status = matched
auto-apply enrichment
```

---

## 3.2 Medium Confidence Match

A PayPal row should be shown as a candidate when:

```text
bank description contains PayPal marker
amount within 1.00 €
date difference <= 7 days
same currency if available
candidate is plausible but not perfect
```

Result:

```text
match_status = candidate
require user confirmation
```

---

## 3.3 Ambiguous Match

A match is ambiguous when:

```text
multiple bank transactions have the same or similar amount near the PayPal date
multiple PayPal rows could match one bank transaction
currency conversion likely changed amount
refund/reversal makes direction unclear
```

Result:

```text
match_status = ambiguous
do not auto-apply
require manual confirmation
```

---

## 3.4 No Match

A PayPal row stays unmatched when:

```text
no PayPal-looking bank transaction exists
amount differs too much
date is too far away
currency mismatch cannot be explained
PayPal payment may have used PayPal balance
```

Result:

```text
match_status = unmatched
do not create a bank transaction by default
```

Reason:

A PayPal payment may not appear in the bank export if it was paid from PayPal balance or another funding source.

---

# 4. Confidence Scoring

Use a simple explainable score.

Suggested scoring:

```text
bank description contains PayPal marker: +0.20
amount exact or within 0.01 €: +0.45
amount within 1.00 €: +0.30
date within 1 day: +0.25
date within 3 days: +0.20
date within 7 days: +0.10
currency matches: +0.10
candidate is unique: +0.15
multiple candidates: -0.25
refund/reversal ambiguity: -0.20
currency mismatch: -0.20
```

Clamp score:

```text
0.0 <= confidence <= 1.0
```

Thresholds:

```text
>= 0.85 -> auto-match
0.60 - 0.84 -> candidate, user confirmation required
< 0.60 -> unmatched
```

Every score should be explainable in the UI.

Example explanation:

```text
Matched because amount was exact, dates were 2 days apart, and the bank description contains PayPal.
```

---

# 5. Date Handling

## 5.1 Date Window

Use configurable matching windows.

Default:

```text
high confidence: <= 3 days
candidate: <= 7 days
```

Reason:

PayPal transaction date and bank booking date can differ by several days.

---

## 5.2 Weekend and Holiday Delay

Do not assume same-day booking.

A PayPal transaction on Friday may appear in the bank statement on Monday or Tuesday.

Therefore, amount matching and date window are more important than exact date equality.

---

# 6. Amount Handling

## 6.1 Default Amount Field

Use the PayPal gross amount for matching by default.

Reason:

For normal personal PayPal transactions, the bank debit usually corresponds to the purchase amount, not PayPal internal net/fee fields.

Keep all imported PayPal amount fields:

```text
gross
fee
net
currency
```

But use gross as primary matching amount unless the user configures otherwise.

---

## 6.2 Tolerance

Default tolerances:

```text
exact tolerance: 0.01 €
loose tolerance: 1.00 €
```

Use loose tolerance only for candidate matches, not auto-matching, unless no other ambiguity exists.

---

## 6.3 Currency Conversion

If PayPal currency and bank currency differ:

```text
do not auto-match
mark as candidate or ambiguous
```

Optional later:

```text
currency conversion support
```

Not MVP.

---

# 7. Refunds and Reversals

Refunds need special handling.

If PayPal row type indicates refund:

```text
look for positive bank transaction
do not treat as expense
mark as refund candidate
```

If direction is unclear:

```text
match_status = ambiguous
manual confirmation required
```

Do not auto-match refunds with normal purchase debits.

---

# 8. Data Preservation

Never overwrite original bank data.

Transaction should store:

```text
original_description
enriched_description
merchant_name
external_source
external_transaction_id
enrichment_status
enrichment_confidence
```

Display both in the transaction detail view.

Example:

```text
Original Bank Description:
PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.

PayPal Enriched Description:
Steam Games

Merchant:
Steam Games

Source:
PayPal CSV

Confidence:
94 %
```

---

# 9. Categorization Integration

Categorization should use this text priority:

```text
1. enriched_description
2. merchant_name
3. original_description
4. raw bank description
```

After successful PayPal enrichment, the app should either:

```text
automatically reapply rules to newly enriched transactions that are not manually confirmed
```

or show a prompt:

```text
PayPal enrichment completed. Reapply categorization rules to enriched transactions?
```

Do not overwrite manually confirmed categories.

---

# 10. PayPal Import Review UI

After importing a PayPal CSV, show:

```text
Rows imported
Auto-matched
Needs confirmation
Ambiguous
Unmatched
```

Example:

```text
Imported 42 PayPal rows.
18 auto-matched.
9 need confirmation.
2 ambiguous.
13 unmatched.
```

Table columns:

```text
PayPal Date
PayPal Name
PayPal Amount
Bank Date
Bank Description
Bank Amount
Confidence
Reason
Status
Action
```

Actions:

```text
Confirm Match
Ignore Match
Choose Different Bank Transaction
Open Transaction
```

---

# 11. Manual Matching

Manual matching is required because there may be no shared reference field.

The user should be able to:

```text
select an unmatched PayPal row
search possible bank transactions
manually link it to a bank transaction
confirm enrichment
```

Manual match should set:

```text
match_status = matched
enrichment_status = matched
match_source = manual
enrichment_confidence = 1.0
```

---

# 12. Duplicate Prevention

Do not create duplicate spending transactions by default.

PayPal CSV import should enrich existing bank transactions, not create new ones.

If a PayPal row has no matching bank transaction, leave it unmatched.

Optional later feature:

```text
Create standalone PayPal transaction
```

This must be explicit and user-controlled.

---

# 13. CSV Samples and Rule Calibration

## 13.1 Are Real CSV Files Needed?

Real CSV samples are not strictly required to build the generic fuzzy matching system.

However, real or anonymized CSV samples are strongly recommended to tune:

```text
column names
date formats
amount signs
decimal separators
PayPal export structure
bank description format
bank booking date behavior
whether the bank includes useful PayPal reference text
```

Different banks export CSV files differently.

Different PayPal export types may also contain different columns.

---

## 13.2 Recommended Sample Data

For best results, provide:

```text
5-20 anonymized bank CSV rows
5-20 anonymized PayPal CSV rows
at least 3 known matching PayPal-bank pairs
at least 1 unmatched PayPal example if available
at least 1 refund example if available
```

Important:

Keep the original CSV column headers and structure.

The matching logic depends heavily on format.

---

## 13.3 How To Anonymize Safely

Keep:

```text
relative dates
amounts or realistic adjusted amounts
PayPal markers
merchant-like placeholders
column headers
CSV delimiters
amount sign conventions
```

Remove or replace:

```text
IBAN
account numbers
real names
addresses
emails
transaction IDs if private
personal notes
full bank account identifiers
```

Example anonymization:

```text
Real:
2026-06-14;PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.;-29.99;DE123...

Anonymized:
2026-06-14;PAYPAL EUROPE S.A.R.L. ET CIE S.C.A.;-29.99;ACCOUNT_REDACTED
```

For PayPal:

```text
Real:
2026-06-12,Steam Games,-29.99,ABC123,user@email.com

Anonymized:
2026-06-12,Steam Games,-29.99,TX_REDACTED,EMAIL_REDACTED
```

If exact matching pairs are needed, keep the matching dates and amounts consistent.

---

# 14. Implementation Order

## Step 1: Normalize Bank and PayPal Rows

Implement:

```text
normalize description
normalize date
normalize amount
normalize currency
detect PayPal bank marker
```

Acceptance criteria:

```text
Bank PayPal transactions are detected reliably.
PayPal CSV rows are parsed into normalized objects.
```

---

## Step 2: Add Fuzzy Matching Engine

Implement:

```text
amount matching
date proximity matching
PayPal marker detection
currency check
candidate uniqueness check
confidence scoring
```

Acceptance criteria:

```text
Matches do not require shared Verwendungszweck.
High-confidence matches are detected by amount/date/PayPal marker.
```

---

## Step 3: Add Ambiguity Handling

Implement:

```text
multiple candidate detection
ambiguous status
manual confirmation requirement
```

Acceptance criteria:

```text
Ambiguous matches are never auto-applied.
```

---

## Step 4: Add Match Explanation

Implement:

```text
confidence reason output
match details in UI
```

Acceptance criteria:

```text
User can understand why a match was suggested.
```

---

## Step 5: Add Manual Matching UI

Implement:

```text
unmatched PayPal row selection
bank transaction search
manual link action
```

Acceptance criteria:

```text
User can manually match PayPal rows when fuzzy matching is not enough.
```

---

## Step 6: Reapply Categorization After Enrichment

Implement:

```text
use enriched_description in categorization
reapply rules on enriched transactions
preserve manually confirmed categories
```

Acceptance criteria:

```text
PayPal-enriched transactions categorize better without destroying manual decisions.
```

---

# 15. Non-Goals

Do not build now:

```text
PayPal API integration
automatic PayPal login
exact-only reference matching
currency conversion engine
business PayPal fee accounting
standalone PayPal account import
cloud-based matching
external AI matching
```

---

# 16. Acceptance Criteria

The update is complete when:

```text
PayPal-bank matching does not require exact Verwendungszweck/reference overlap.
Bank transactions with generic PayPal descriptions can be enriched from PayPal CSV rows.
Matching uses amount, date proximity, currency, PayPal markers, and uniqueness.
High-confidence matches can be auto-applied.
Medium-confidence matches require confirmation.
Ambiguous matches are never auto-applied.
Original bank descriptions are preserved.
PayPal enriched descriptions are stored separately.
Categorization prefers enriched descriptions.
The user can manually match unmatched PayPal rows.
The UI explains why a match was suggested.
The app supports calibration using real or anonymized CSV samples.
```

---

# 17. Claude Code Instruction

Implement PayPal CSV matching as fuzzy enrichment.

Do not assume that the bank `Verwendungszweck` and PayPal CSV contain the same reference.

Use this model:

```text
Bank CSV provides the official transaction.
PayPal CSV provides better merchant detail.
Fuzzy matching links them.
Enrichment improves categorization.
Original bank data remains unchanged.
Uncertain matches require review.
```
