# PayPal Matching Update: Bank CSV As Ground Truth With PayPal Date Buffer

## Purpose

Update the PayPal enrichment workflow so the bank CSV is treated as the source of truth.

PayPal CSV exports should be allowed to include extra days before and after the selected bank month, because PayPal payment date and bank booking date can differ. However, the app must only enrich transactions that actually exist in the imported bank CSV.

The PayPal CSV must not create additional transactions by default.

---

# 1. Core Rule

The bank CSV is the ground truth.

Meaning:

```text
Bank CSV decides which transactions exist in the selected month.
PayPal CSV only provides enrichment data for matching bank transactions.
```

The PayPal CSV should never decide that a transaction belongs to the selected bank month unless there is a matching bank transaction.

---

# 2. Why A PayPal Date Buffer Is Needed

PayPal transaction date and bank booking date can differ.

Examples:

```text
PayPal payment on 2025-12-29
Bank booking on 2026-01-02

PayPal payment on 2026-05-30
Bank booking on 2026-06-03
```

Therefore, when matching a bank month, the PayPal export should include extra days around the bank month.

Recommended buffer:

```text
PayPal export start = bank month start - 7 days
PayPal export end = bank month end + 7 days
```

Example for January bank CSV:

```text
Bank CSV range:    2026-01-01 to 2026-01-31
PayPal CSV range:  2025-12-25 to 2026-02-07
```

---

# 3. Matching Scope

When enriching a selected bank month:

```text
Only bank transactions inside the imported bank CSV/month may be enriched.
PayPal rows outside the bank month may be used only if they match a bank transaction inside the bank CSV.
Unmatched PayPal rows must be ignored for this month.
```

This means:

```text
A PayPal row from late December can enrich a January bank transaction.
A PayPal row from late January that books in February must not be imported into January if there is no January bank transaction for it.
A PayPal row from late May that books in June should remain unmatched when only January-May bank CSVs are imported.
```

---

# 4. Import Workflow

## 4.1 Bank Import

Bank CSV import creates the actual transactions.

```text
Import bank CSV
Create bank transactions
Preserve original bank description / Verwendungszweck
```

## 4.2 PayPal Import

PayPal CSV import enriches existing bank transactions.

```text
Import PayPal CSV with date buffer
Build canonical PayPal payment entries
Match only against existing bank transactions
Apply enrichment only to matched bank transactions
Ignore unmatched PayPal entries by default
```

---

# 5. Do Not Create PayPal Transactions By Default

If a PayPal row has no matching bank transaction:

```text
do not create a new transaction
do not add it to the selected month
do not count it as spending
```

Reason:

It may belong to another bank month, may have used PayPal balance, or may be paid from another funding source.

Store it only as unmatched import data if needed for review/debugging.

---

# 6. Handling Buffer Rows

## 6.1 Start Buffer Rows

PayPal rows from the 7 days before the bank month should only be used if they match a bank transaction inside the selected bank month.

Example:

```text
PayPal date: 2025-12-29
Bank booking: 2026-01-02
Bank month: January
Result: enrich January bank row
```

If no matching January bank row exists:

```text
ignore for January
```

---

## 6.2 End Buffer Rows

PayPal rows from the 7 days after the bank month should only be used if they match a bank transaction inside the selected bank month.

Example:

```text
PayPal date: 2026-02-02
Bank booking: 2026-01-31
Bank month: January
Result: possible but suspicious, require review
```

More common:

```text
PayPal date: 2026-01-30
Bank booking: 2026-02-03
Bank month: January
Result: do not add to January unless there is a matching January bank row
```

If the bank row appears in February, it will be enriched when February bank CSV is processed.

---

# 7. Preferred Matching Key

For this bank/PayPal setup, use `Bankreferenz` as the primary match key.

Pipeline:

```text
Bank Verwendungszweck
-> extract leading numeric reference
-> match to PayPal Bankreferenz
-> use PayPal Bankgutschrift row
-> follow Zugehöriger Transaktionscode
-> find linked PayPal purchase row
-> enrich bank transaction
```

Example:

```text
Bank Verwendungszweck:
1049937712059/PP.3573.PP/. , Ihr Einkauf bei

Extracted bank reference:
1049937712059

PayPal Bankgutschrift:
Bankreferenz = 1049937712059
Zugehöriger Transaktionscode = related purchase code

Linked purchase row:
Name / Artikelbezeichnung / Betreff / Hinweis
```

This is high-confidence matching.

---

# 8. Canonical PayPal Entry Construction

Use PayPal `Guthaben relevante` exports if possible.

Build canonical PayPal entries from:

```text
Typ = Bankgutschrift auf PayPal-Konto
Auswirkung auf Guthaben = Haben
Bankreferenz is not empty
Brutto is positive
```

Important:

```text
Bankgutschrift rows may have Status = Ausstehend.
Do not reject them only because the status is Ausstehend.
```

For each Bankgutschrift row:

```text
bank_reference = Bankreferenz
bank_match_amount = Brutto
funding_transaction_code = Transaktionscode
purchase_transaction_code = Zugehöriger Transaktionscode
```

Then find the linked purchase row:

```text
purchase.Transaktionscode == Bankgutschrift.Zugehöriger Transaktionscode
```

Create one canonical PayPal entry:

```text
bank_reference
bank_match_amount
funding_transaction_code
purchase_transaction_code
paypal_merchant_name
paypal_article_name
paypal_subject
paypal_note
```

---

# 9. Matching To Bank Rows

For every PayPal-looking bank transaction inside the imported bank CSV:

1. Extract the leading numeric reference from `Verwendungszweck`.

Example:

```text
1049937712059/PP.3573.PP/. , Ihr Einkauf bei
-> 1049937712059
```

2. Match this number to canonical PayPal entry `bank_reference`.

3. Verify amount:

```text
abs(bank amount) == paypal.bank_match_amount
```

4. Verify that the bank row is PayPal-related:

```text
Beguenstigter/Zahlungspflichtiger contains PayPal
or Verwendungszweck contains /PP.
or Verwendungszweck contains PAYPAL
```

If all checks pass:

```text
match_status = matched
match_confidence = 1.0
match_source = bank_reference
```

---

# 10. Fallback Matching

Use fuzzy matching only if Bankreferenz matching fails.

Fallback criteria:

```text
bank row is PayPal-related
amount matches
date is close
currency matches
candidate is unique
```

Fallback matches should usually require confirmation.

Do not use fuzzy matching to create transactions not found in the bank CSV.

---

# 11. Enrichment Display

The goal is to fix bank descriptions like:

```text
1049937712059/PP.3573.PP/. , Ihr Einkauf bei
```

The enriched display should use PayPal data.

Display priority:

For normal purchases:

```text
paypal_merchant_name
paypal_article_name
paypal_subject
paypal_note
```

For person/general payments:

```text
paypal_merchant_name
paypal_note
paypal_subject
paypal_article_name
```

If only a name is available:

```text
display = paypal_merchant_name
```

Example:

```text
Original bank Verwendungszweck:
1049937712059/PP.3573.PP/. , Ihr Einkauf bei

PayPal merchant:
Carla Grewe

Enriched display:
Carla Grewe
```

If article/subject/note exists:

```text
Steam Games · Game purchase
```

or

```text
Merchant · Artikelbezeichnung
```

---

# 12. Data Preservation

Never overwrite original bank data.

Store:

```text
original_bank_description
bank_reference
extracted_bank_merchant
paypal_merchant_name
paypal_article_name
paypal_subject
paypal_note
paypal_purchase_transaction_code
paypal_funding_transaction_code
enriched_display_name
match_status
match_confidence
match_source
```

The UI should show both:

```text
Original bank description
Enriched PayPal description
```

---

# 13. Unmatched PayPal Entries

Unmatched PayPal entries should be classified, not imported as spending.

Possible states:

```text
matched_to_bank_transaction
outside_bank_scope
paypal_balance_or_other_funding
pending_next_bank_month
unmatched_review
ignored
```

For month-based enrichment, default behavior:

```text
unmatched PayPal entries are ignored for spending totals
```

Optional debug/review display:

```text
Show unmatched PayPal entries in import summary
```

But they must not affect budgets, reports, or transaction lists unless explicitly converted by the user.

---

# 14. Import Summary

After PayPal import, show:

```text
PayPal rows imported
Canonical PayPal entries created
Matched to bank transactions
Unmatched PayPal entries ignored
Possible next-month entries
Ambiguous fallback candidates
```

Example:

```text
PayPal rows imported: 442
Canonical PayPal entries: 203
Matched to bank transactions: 195
Ignored / outside bank scope: 8
Ambiguous fallback candidates: 0
```

The exact numbers depend on the imported bank CSV scope.

---

# 15. User Guidance In App

When importing PayPal CSV, show helper text:

```text
For best matching, export PayPal as "Guthaben relevante" and include 7 extra days before and after the bank statement month. The bank CSV remains the source of truth. PayPal rows without matching bank transactions will not be imported as spending.
```

If the PayPal CSV date range does not include the recommended buffer, show a warning:

```text
The PayPal export does not include a 7-day buffer around the bank month. Some PayPal bank transactions may not be enriched.
```

---

# 16. Acceptance Criteria

This update is complete when:

```text
Bank CSV is treated as the source of truth.
PayPal CSV is used only for enrichment by default.
PayPal export buffer of +/- 7 days is supported.
PayPal rows from buffer periods are only used if they match bank rows inside the imported bank CSV.
Unmatched PayPal rows are ignored and do not create spending transactions.
Bankreferenz is the primary matching key.
Bankgutschrift rows are used as bank-match anchors.
Linked purchase rows provide merchant/article/subject/note enrichment.
Rows like "1049937712059/PP.3573.PP/. , Ihr Einkauf bei" can be enriched with PayPal merchant/name/details.
Fuzzy matching is only a fallback.
Original bank Verwendungszweck is preserved.
Import summary clearly shows matched and ignored PayPal entries.
```

---

# 17. Claude Code Instruction

Implement PayPal matching using this model:

```text
Bank CSV = source of truth.
PayPal CSV = enrichment source.
PayPal export may include date buffer.
Only enrich existing bank transactions.
Never create PayPal spending transactions by default.
Use Bankreferenz as primary match key.
Ignore unmatched PayPal entries for spending and budget calculations.
```
