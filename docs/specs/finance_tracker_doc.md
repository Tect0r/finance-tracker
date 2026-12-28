# Personal Finance Tracker Desktop App — Claude Build Specification

> **Document structure**
>
> - **Part I — Base Specification (V1).** Sections 1–30. The original spec.
>   Implementation Plan Phases 1–8 (section 22) are **already implemented and
>   must not change**; Phase 9 (Windows build) remains open.
> - **Part II — Update: Smart Categorization, Local ML, Dashboard Charts, and
>   Dark Theme.** Sections 31–41. A coherent V2 layered on top of the existing
>   app. Its work is planned as **Phases 10–15** (section 38), continuing the
>   Part I plan. Where the update's proposed schema or defaults diverge from
>   what Part I already shipped, a *Reconciliation* note explains how to apply
>   it additively without breaking the done phases.

---

# Part I — Base Specification (V1)

## 1. Goal

Build a small local Windows desktop application that helps the user understand and control personal finances.

The app should allow the user to import bank statement files, categorize income and expenses, create and manage categories, define categorization rules, review monthly spending, and export useful summaries.

The app must run locally on the user's PC and should be buildable as a `.exe` for Windows.

## 2. Core Philosophy

The app is not meant to be a complex accounting system.

It should be a clear personal finance mirror:

1. Import transactions.
2. Normalize them into a consistent format.
3. Categorize them automatically where possible.
4. Let the user manually correct unclear or wrong categories.
5. Learn from simple user-defined rules.
6. Show monthly totals, category spending, recurring payments, and leftover money.

Avoid overengineering. The first working version should prioritize clarity, correctness, and local privacy.

## 3. Important Non-Goals

Do not build AI/LLM functionality.

Do not connect directly to bank APIs in the first version.

Do not start with PDF parsing as the main import method. PDF parsing is fragile and bank-specific. The first version should focus on CSV import. PDF support can be added later as an optional feature.

Do not build cloud sync, multi-user accounts, tax reporting, investment tracking, or complex accounting features in V1.

## 4. Recommended Tech Stack

### Primary Recommendation

Use:

- Tauri for the desktop shell and Windows `.exe` packaging.
- React + TypeScript for the UI.
- SQLite for local storage.
- Rust backend commands for file access, database operations, and import processing.

Reasoning:

- The app is local-first and should stay lightweight.
- SQLite is well-suited for local structured storage.
- Tauri can build Windows desktop apps and installers.
- React + TypeScript makes the UI easy to iterate on.

### Simpler Alternative

If Tauri/Rust becomes too slow to implement, use:

- Electron + React + TypeScript.
- SQLite or a local JSON database.
- electron-builder for Windows `.exe` packaging.

Electron is usually easier for pure JavaScript/TypeScript development but produces heavier apps. Tauri is preferred unless it causes too much friction.

## 5. App Name

Working name:

`Local Finance Tracker`

Do not spend much time on branding in the first version.

## 6. Data Privacy Rules

The app must be local-first.

Requirements:

- No cloud upload.
- No analytics.
- No external API calls.
- No AI processing.
- Bank files should only be read locally.
- Imported data should be stored in a local SQLite database.
- Add an export/backup option so the user can copy the database or export CSV summaries.

## 7. Main Navigation

The app should have a persistent left sidebar or top navigation with these sections:

1. Dashboard
2. Import
3. Transactions
4. Categories
5. Rules
6. Reports
7. Settings

Keep navigation simple. Each section should have one clear purpose.

## 8. Core Screens

### 8.1 Dashboard

Purpose:
Show the user's current financial overview quickly.

Display:

- Selected month.
- Total income.
- Total expenses.
- Net balance: income minus expenses.
- Savings rate.
- Top spending categories.
- Number of uncategorized transactions.
- List of likely recurring payments.

Useful controls:

- Month selector.
- Previous month button.
- Next month button.
- Button: `Review uncategorized`.
- Button: `Import statement`.

### 8.2 Import Screen

Purpose:
Import a bank statement file.

The screen should include:

- File input field / file picker.
- Supported file types text: initially `.csv`; optionally `.xlsx` later.
- Button: `Select file`.
- Button: `Preview import`.
- Button: `Import transactions`.
- Button: `Cancel`.

Import flow:

1. User selects a CSV file.
2. App reads the first rows.
3. App shows a preview table.
4. User maps CSV columns to internal fields if automatic detection is not confident.
5. App normalizes transaction data.
6. App checks for duplicates.
7. App applies categorization rules.
8. App shows an import summary.
9. User confirms import.

Import summary should show:

- Number of rows found.
- Number of valid transactions.
- Number of duplicates skipped.
- Number of categorized transactions.
- Number of uncategorized transactions.
- Number of invalid rows.

### 8.3 Transactions Screen

Purpose:
Let the user inspect, filter, and correct transactions.

Table columns:

- Date
- Description
- Amount
- Type: income / expense
- Category
- Account/source
- Import file
- Notes

Controls:

- Search field.
- Month filter.
- Category filter.
- Type filter.
- Toggle: show only uncategorized.
- Button: `Edit selected`.
- Button: `Bulk categorize`.
- Button: `Create rule from selected`.
- Button: `Delete selected`.

Editing a transaction:

- Change category.
- Add note.
- Mark as ignored/excluded from reports.
- Optionally create a rule from the transaction description.

Important design decision:
Manual correction must be easy. The user will only keep using the app if fixing categories is fast.

### 8.4 Categories Screen

Purpose:
Create and manage categories.

Category fields:

- Name
- Type: income / expense / transfer / ignore
- Parent category, optional
- Monthly budget, optional
- Description, optional
- Active/inactive flag

Default categories:

Income:

- Salary
- Refunds
- Other Income

Fixed Costs:

- Rent
- Utilities
- Insurance
- Phone & Internet
- Subscriptions

Living:

- Groceries
- Household
- Pharmacy
- Transport

Lifestyle:

- Eating Out
- Gaming
- Clothing
- Entertainment
- Shopping

Financial Goals:

- Savings
- Investing
- Emergency Fund
- Debt Repayment

Other:

- Cash Withdrawal
- Fees
- Transfers
- Unknown
- Ignored

Buttons:

- `Create category`
- `Edit category`
- `Deactivate category`
- `Merge categories`

Important design decision:
Keep categories broad at first. Too many categories create friction and false precision.

### 8.5 Rules Screen

Purpose:
Allow simple automatic categorization without AI.

Rule fields:

- Pattern text
- Match type: contains / starts with / exact / regex
- Target category
- Priority
- Active/inactive flag
- Optional note

Example rules:

- If description contains `REWE`, category = `Groceries`
- If description contains `LIDL`, category = `Groceries`
- If description contains `NETFLIX`, category = `Subscriptions`
- If description contains `SPOTIFY`, category = `Subscriptions`
- If description contains `MIETE`, category = `Rent`
- If description contains `GEHALT`, category = `Salary`

Rule behavior:

- Rules are applied during import.
- Rules can also be re-applied manually to existing uncategorized transactions.
- Higher priority rules should win when multiple rules match.
- Manual category changes should not automatically be overwritten unless the user explicitly chooses `Reapply rules`.

Buttons:

- `Create rule`
- `Edit rule`
- `Disable rule`
- `Apply rules to uncategorized`
- `Apply rules to all transactions` with confirmation warning

Important design decision:
Rules must be visible and editable. Hidden automation creates confusion.

### 8.6 Reports Screen

Purpose:
Show useful monthly and category-based summaries.

Reports for V1:

1. Monthly overview
2. Category breakdown
3. Top merchants/descriptions
4. Recurring payments
5. Uncategorized transactions
6. Budget comparison if budgets are configured

Monthly overview should show:

- Income
- Expenses
- Net balance
- Savings rate
- Fixed costs total
- Variable costs total

Category breakdown should show:

- Category name
- Amount this month
- Percentage of expenses
- Difference from previous month
- Budget, if configured
- Remaining budget, if configured

Recurring payments report:

- Description pattern
- Estimated amount
- Frequency
- Last occurrence
- Category

Charts:

- Bar chart for spending by category.
- Line chart for net balance over months.
- Optional pie/donut chart for expense distribution.

Do not overload the UI with charts. Tables are more important than visual polish in V1.

### 8.7 Settings Screen

Purpose:
Configure the app.

Settings:

- Currency, default `EUR`.
- Date format, default `DD.MM.YYYY`.
- Database location display.
- Backup database button.
- Export all transactions as CSV.
- Import/export rules as JSON.
- Import/export categories as JSON.
- Reset demo/test data, if implemented.

Danger zone:

- Delete all imported transactions.
- Delete database.

Danger actions require confirmation.

## 9. Internal Transaction Model

Every imported row should become a normalized transaction.

Fields:

```ts
type Transaction = {
  id: string;
  date: string; // ISO format: YYYY-MM-DD
  description: string;
  amount: number; // negative for expenses, positive for income
  type: "income" | "expense" | "transfer" | "unknown";
  categoryId: string | null;
  accountName: string | null;
  sourceFile: string | null;
  sourceRowHash: string;
  notes: string | null;
  ignored: boolean;
  createdAt: string;
  updatedAt: string;
};
```

Important design decision:
Store the amount as a signed number. Positive values are income, negative values are expenses. This simplifies reporting.

## 10. Database Schema

Use SQLite.

### transactions

```sql
CREATE TABLE transactions (
  id TEXT PRIMARY KEY,
  date TEXT NOT NULL,
  description TEXT NOT NULL,
  amount REAL NOT NULL,
  type TEXT NOT NULL,
  category_id TEXT,
  account_name TEXT,
  source_file TEXT,
  source_row_hash TEXT NOT NULL UNIQUE,
  notes TEXT,
  ignored INTEGER NOT NULL DEFAULT 0,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (category_id) REFERENCES categories(id)
);
```

### categories

```sql
CREATE TABLE categories (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  type TEXT NOT NULL,
  parent_id TEXT,
  monthly_budget REAL,
  description TEXT,
  active INTEGER NOT NULL DEFAULT 1,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (parent_id) REFERENCES categories(id)
);
```

### categorization_rules

```sql
CREATE TABLE categorization_rules (
  id TEXT PRIMARY KEY,
  pattern TEXT NOT NULL,
  match_type TEXT NOT NULL,
  category_id TEXT NOT NULL,
  priority INTEGER NOT NULL DEFAULT 100,
  active INTEGER NOT NULL DEFAULT 1,
  note TEXT,
  created_at TEXT NOT NULL,
  updated_at TEXT NOT NULL,
  FOREIGN KEY (category_id) REFERENCES categories(id)
);
```

### import_batches

```sql
CREATE TABLE import_batches (
  id TEXT PRIMARY KEY,
  file_name TEXT NOT NULL,
  imported_at TEXT NOT NULL,
  rows_total INTEGER NOT NULL,
  rows_imported INTEGER NOT NULL,
  rows_duplicate INTEGER NOT NULL,
  rows_invalid INTEGER NOT NULL
);
```

## 11. Duplicate Detection

Duplicates must be avoided.

Create a stable transaction hash from normalized values:

- Date
- Amount
- Normalized description
- Optional account/source

Pseudo-logic:

```text
source_row_hash = sha256(date + amount + normalized_description + account_name)
```

If the hash already exists, skip the row as duplicate.

Important design decision:
Never import the same transaction twice. Duplicate imports destroy user trust in the numbers.

## 12. CSV Import Design

CSV files differ between banks. The importer must be flexible.

Required internal fields:

- Date
- Description
- Amount

Optional fields:

- Account
- Counterparty
- Booking text
- Currency

Import should support common German/European formats:

- Decimal comma: `12,34`
- Decimal point: `12.34`
- Negative expenses: `-12,34`
- Separate debit/credit columns, if present
- Dates like `31.05.2026` and `2026-05-31`

Column mapping:

- Try automatic mapping by header names.
- If not confident, show a mapping UI.
- Save successful column mappings as reusable import presets.

Example mapping preset:

```json
{
  "bankName": "Generic CSV",
  "dateColumn": "Buchungstag",
  "descriptionColumns": ["Verwendungszweck", "Beguenstigter/Zahlungspflichtiger"],
  "amountColumn": "Betrag",
  "decimalSeparator": ",",
  "dateFormat": "DD.MM.YYYY"
}
```

## 13. Categorization Logic

Apply categorization in this order:

1. Ignore rules.
2. Exact match rules.
3. Starts-with rules.
4. Contains rules.
5. Regex rules.
6. Fallback to `Unknown`.

Use priority inside each group.

Normalize text before matching:

- Uppercase/lowercase consistently.
- Trim whitespace.
- Collapse repeated spaces.
- Remove obvious noise where safe.

Example:

```text
"REWE SAGT DANKE 123456" -> "rewe sagt danke 123456"
```

Important design decision:
Do not over-normalize bank text. Too much cleanup can accidentally merge different transactions.

## 14. Manual Review Workflow

The app should make uncategorized transactions easy to process.

Recommended workflow:

1. User opens Dashboard.
2. Sees `14 uncategorized transactions`.
3. Clicks `Review uncategorized`.
4. App opens Transactions filtered to unknown category.
5. User selects a transaction.
6. User chooses a category.
7. App asks: `Create rule for similar transactions?`
8. User can create a rule from the description.

This creates a positive feedback loop:

- First import requires more manual work.
- Future imports become faster.

## 15. Budget Design

Budgets are optional.

Each expense category may have a monthly budget.

Reports should show:

- Budget amount.
- Actual spending.
- Difference.
- Percentage used.

Do not block the user from spending. The app should inform, not judge.

Example:

```text
Groceries budget: 300 €
Actual: 265 €
Remaining: 35 €
Used: 88 %
```

## 16. Transfers and Ignored Transactions

Transfers between own accounts can distort reports.

The app should include:

- Category type: `transfer`
- Category type: `ignore`
- Transaction flag: `ignored`

Ignored transactions should not count toward income, expenses, or savings rate.

Transfers should be shown separately from real income/expenses.

## 17. Savings Rate Calculation

Basic formula:

```text
savings_rate = (income - expenses) / income * 100
```

Rules:

- Exclude ignored transactions.
- Exclude transfers.
- Use only selected month.
- If income is 0, show `N/A`.

## 18. Recurring Payment Detection

Implement simple recurring payment detection after V1 import works.

A recurring payment candidate is:

- Similar description.
- Similar amount.
- Appears monthly or nearly monthly.

Show it as a report only. Do not automatically modify transactions based on this.

## 19. Error Handling

The app should handle:

- Invalid CSV file.
- Missing required columns.
- Empty file.
- Invalid date format.
- Invalid amount format.
- Duplicate import.
- Database errors.

Error messages should explain what the user can do next.

Bad:

```text
Import failed.
```

Good:

```text
The file could not be imported because no amount column was found. Please map the correct column manually.
```

## 20. UX Principles

The UI should be boring, fast, and clear.

Priorities:

1. Easy import.
2. Easy category correction.
3. Clear monthly overview.
4. No hidden automation.
5. No guilt-based language.

Avoid:

- Too many charts.
- Too many categories.
- Complex setup wizard.
- Financial advice language.
- Motivational gamification.

## 21. Suggested Project Structure

Example for Tauri + React + TypeScript:

```text
local-finance-tracker/
  src/
    components/
      Navigation.tsx
      TransactionTable.tsx
      CategorySelect.tsx
      MonthSelector.tsx
    pages/
      DashboardPage.tsx
      ImportPage.tsx
      TransactionsPage.tsx
      CategoriesPage.tsx
      RulesPage.tsx
      ReportsPage.tsx
      SettingsPage.tsx
    services/
      api.ts
      formatters.ts
      validators.ts
    types/
      transaction.ts
      category.ts
      rule.ts
    App.tsx
    main.tsx
  src-tauri/
    src/
      main.rs
      db.rs
      import.rs
      categorization.rs
      reports.rs
      commands.rs
    tauri.conf.json
  docs/
    decisions.md
    import_format_examples.md
  README.md
```

## 22. Implementation Plan

### Phase 1 — Project Setup

- Create Tauri + React + TypeScript project.
- Add SQLite dependency.
- Create database initialization code.
- Create app shell with navigation.
- Add empty pages for Dashboard, Import, Transactions, Categories, Rules, Reports, Settings.

Acceptance criteria:

- App starts locally.
- Navigation works.
- Database file is created locally.

### Phase 2 — Database and Default Data

- Implement SQLite schema.
- Add default categories.
- Add CRUD for categories.
- Add CRUD for categorization rules.

Acceptance criteria:

- Categories screen can create, edit, deactivate categories.
- Rules screen can create, edit, disable rules.
- Default categories exist after first app start.

### Phase 3 — CSV Import Preview

- Add file picker.
- Read CSV file.
- Show preview rows.
- Detect possible date, description, and amount columns.
- Add manual column mapping if detection fails.

Acceptance criteria:

- User can select a CSV file.
- App shows rows before importing.
- User can map required fields.

### Phase 4 — Import Transactions

- Normalize dates.
- Normalize amounts.
- Build descriptions.
- Generate duplicate hash.
- Store transactions in SQLite.
- Create import batch record.
- Show import summary.

Acceptance criteria:

- Valid CSV rows become transactions.
- Duplicate transactions are skipped.
- Invalid rows are reported.

### Phase 5 — Categorization Rules

- Apply active rules during import.
- Add `Unknown` fallback category.
- Add button to reapply rules to uncategorized transactions.
- Add `Create rule from selected transaction` action.

Acceptance criteria:

- Transactions are categorized when rules match.
- Manual corrections are possible.
- User can create new rules from real transactions.

### Phase 6 — Transactions Review

- Build transactions table.
- Add filters and search.
- Add edit transaction dialog.
- Add bulk categorization.
- Add ignored flag.

Acceptance criteria:

- User can quickly review unknown transactions.
- User can update categories manually.
- Reports update after changes.

### Phase 7 — Dashboard and Reports

- Implement monthly totals.
- Implement category breakdown.
- Implement savings rate.
- Implement top spending categories.
- Implement uncategorized count.
- Add simple charts only where useful.

Acceptance criteria:

- Dashboard shows meaningful monthly overview.
- Reports show category totals and month comparisons.

### Phase 8 — Settings, Export, Backup

- Add export transactions as CSV.
- Add export categories/rules as JSON.
- Add backup database button.
- Add danger zone actions with confirmation.

Acceptance criteria:

- User can backup and export data.
- Dangerous actions require explicit confirmation.

### Phase 9 — Windows Build

- Configure Windows build target.
- Build `.exe` or installer.
- Test app on Windows.
- Write README instructions.

Acceptance criteria:

- A Windows executable or installer is produced.
- App can be installed or started on a Windows PC.
- Local database persists after restart.

## 23. Testing Plan

Add tests for:

- Amount parsing.
- Date parsing.
- CSV column mapping.
- Duplicate hash generation.
- Categorization rule matching.
- Monthly report calculations.
- Savings rate calculation.

Manual test cases:

1. Import valid CSV.
2. Import same CSV twice; duplicates must be skipped.
3. Import CSV with decimal comma.
4. Import CSV with missing amount column; app should request mapping.
5. Create category.
6. Create rule.
7. Apply rule to uncategorized transactions.
8. Change category manually.
9. Export transactions.
10. Restart app and verify data persists.

## 24. Example CSV Test Data

Create a small test file:

```csv
Date,Description,Amount
2026-06-01,Salary June,2000.00
2026-06-02,REWE SAGT DANKE,-42.35
2026-06-03,NETFLIX,-12.99
2026-06-04,RENT PAYMENT,-650.00
2026-06-05,SPOTIFY,-10.99
2026-06-06,DB TICKET,-19.90
```

Expected result:

- Salary June -> Salary
- REWE -> Groceries
- NETFLIX -> Subscriptions
- RENT PAYMENT -> Rent
- SPOTIFY -> Subscriptions
- DB TICKET -> Transport

## 25. Recommended Claude Workflow

Claude should implement this incrementally.

Rules for Claude:

- Do not implement all phases at once.
- Finish one phase before starting the next.
- Keep the app runnable after every phase.
- Add small tests as soon as parsing or calculation logic exists.
- Prefer simple, readable code over clever abstractions.
- Do not add AI features.
- Do not add cloud features.
- Do not add bank API integration.
- Do not start with PDF import.

## 26. README Requirements

The README should include:

- What the app does.
- What the app does not do.
- How to run in development.
- How to build the Windows `.exe`.
- Where local data is stored.
- How to backup data.
- Supported import formats.
- Known limitations.

## 27. Known Limitations for V1

- CSV formats differ between banks.
- PDF import is not supported initially.
- No bank API connection.
- No automatic exchange-rate handling.
- No multi-currency support unless added later.
- Categorization depends on rules and manual correction.
- Reports are only as accurate as imported and categorized data.

## 28. Future Improvements

Only add these after V1 works:

- PDF import for specific bank formats.
- XLSX import.
- Import presets per bank.
- Rule suggestions based on repeated manual corrections.
- Recurring payment alerts.
- Budget warnings.
- Month-to-month trend analysis.
- Portable mode.
- Encrypted local database.
- Multi-account support.
- Better merchant normalization.

## 29. Final Acceptance Criteria

The project is successful when:

- The user can open the desktop app on Windows.
- The user can select a CSV bank statement file.
- The user can preview and import transactions.
- Duplicate imports are prevented.
- The user can create and edit categories.
- The user can create and edit categorization rules.
- Transactions can be manually corrected.
- A monthly dashboard shows income, expenses, net balance, savings rate, and top categories.
- Reports provide useful category breakdowns.
- Data is stored locally.
- The app can be built into a Windows `.exe` or installer.

## 30. First Task for Claude

Start by creating the project skeleton and database foundation only.

Do not build the full app immediately.

First implementation target:

1. Create Tauri + React + TypeScript project.
2. Add navigation with all pages as placeholders.
3. Add SQLite database initialization.
4. Create categories table.
5. Insert default categories on first startup.
6. Build Categories page with list/create/edit/deactivate functionality.
7. Add README with setup and run instructions.

After this works, continue with CSV import preview.

---

# Part II — Update: Smart Categorization, Local ML, Dashboard Charts, and Dark Theme

## 31. Update Overview and Scope

This part extends Part I. It does not replace it. The application must remain a
local Windows desktop app. It must not use cloud AI, external LLM APIs, or
online banking APIs for this update.

The update adds:

1. A hybrid categorization system using deterministic rules, learned user
   corrections, and an optional local machine learning classifier.
2. A useful dashboard with meaningful financial charts.
3. A fixed dark-mode UI theme based on the provided color palette.
4. Additional implementation guidance so the feature can be built
   incrementally without overengineering.

### 31.1 Updated Product Direction

The app should help the user understand their personal finances by importing
bank transactions, categorizing them, reviewing uncertain entries, and showing
clear monthly insights.

The core product idea is not automation for its own sake. The app should create
a reliable financial mirror:

- What came in?
- What went out?
- Where did the money go?
- Which expenses are recurring?
- Which categories are growing?
- Which transactions need review?
- How much money is left after regular expenses?

The app should prefer clarity, explainability, and correction over "smart" but
opaque predictions.

### 31.2 Updated Feature Scope

**Must Have**

- Rule-based transaction categorization.
- Learned categorization rules from manual user corrections.
- Confidence score for every automatic category assignment.
- Review workflow for uncertain transactions.
- Dashboard with financial summary cards.
- Dashboard charts for income, expenses, category spending, savings rate, and
  recurring payments.
- Fixed dark-mode UI theme using the provided color palette.
- Local data storage only.
- No cloud AI.
- No external banking API.
- No automatic overwriting of user-confirmed categories.

**Should Have**

- Optional local ML classifier interface.
- ML classifier disabled until enough manually confirmed training data exists.
- Clear display of prediction source: rule, learned rule, ML model, or manual.
- Dashboard date filters.
- Dashboard category filters.
- Transaction review queue.
- Category management screen.
- Rule management screen.
- Basic model evaluation metrics when ML is enabled.

**Could Have Later**

- Budget planning.
- Forecasting.
- Export as CSV/Markdown.
- Account grouping.
- Bank API integration.
- PDF import.
- Multiple currencies.
- Encrypted database.

These are not part of this update unless the core features are already stable.

---

## 32. Hybrid Categorization System (Update)

> **Reconciliation note.** Part I already ships rule-based categorization
> (Phase 5) via the `categorization_rules` table and a priority/match-type
> engine (section 13). This section extends that engine with prediction source,
> confidence, a review queue, and learned rules. Existing rule matching stays;
> the new fields and the learned/ML layers are added on top.

### 32.1 Categorization Pipeline

Every imported transaction should pass through the same categorization
pipeline. The order must be:

```text
Transaction
-> exact user-confirmed match?
-> deterministic keyword rule?
-> learned merchant rule?
-> local ML classifier?
-> unknown / needs review
```

Rules must always override ML. Manual user decisions must override everything.
ML must never silently overwrite a user-confirmed category.

### 32.2 Categorization Sources

Each transaction must store how the category was assigned. Possible values:

```text
manual
rule
learned_rule
ml_model
unknown
```

- `manual` — the user explicitly selected or corrected the category.
- `rule` — a static keyword/category rule matched.
- `learned_rule` — a rule created from a previous user correction.
- `ml_model` — the local ML classifier predicted the category.
- `unknown` — no confident assignment was possible.

### 32.3 Extended Transaction Fields

Extend the transaction model (section 9) with:

```text
id
date
description
normalized_description
merchant_name
amount
direction
account_name
assigned_category_id
predicted_category_id
prediction_source
prediction_confidence
needs_review
is_user_confirmed
source_file
transaction_hash
created_at
updated_at
```

Field meaning:

- `assigned_category_id` — the category currently applied to the transaction.
- `predicted_category_id` — the category suggested by rules or ML.
- `prediction_source` — rule, learned_rule, ml_model, manual, or unknown.
- `prediction_confidence` — numeric value from 0.0 to 1.0.
- `needs_review` — true when confidence is low or no category was found.
- `is_user_confirmed` — true when the user manually confirmed/changed it.

> **Reconciliation note.** Part I's `transactions` table uses `category_id`,
> `type`, `source_row_hash`, and an `ignored` flag. Map the update's fields
> onto the existing row additively: keep `category_id` as
> `assigned_category_id`, reuse `type` for `direction` (income/expense), reuse
> `source_row_hash` for `transaction_hash`, and add the genuinely new columns
> (`normalized_description`, `merchant_name`, `predicted_category_id`,
> `prediction_source`, `prediction_confidence`, `needs_review`,
> `is_user_confirmed`) via an additive migration. Do not drop existing columns.

### 32.4 Static Rules

Static rules are manually created or preconfigured keyword rules.

```json
{
  "pattern": "REWE",
  "match_type": "contains",
  "category": "groceries",
  "confidence": 0.95,
  "enabled": true
}
```

Supported match types: `contains`, `starts_with`, `ends_with`, `exact`,
`regex`.

Recommended default rules:

```text
REWE -> groceries
LIDL -> groceries
ALDI -> groceries
EDEKA -> groceries
NETFLIX -> subscriptions
SPOTIFY -> subscriptions
AMAZON PRIME -> subscriptions
PAYPAL *STEAM -> gaming
STEAM -> gaming
MIETE -> rent
GEHALT -> salary
LOHN -> salary
DB -> transport
DSW21 -> transport
VRR -> transport
ARAL -> car_fuel
SHELL -> car_fuel
```

Keep the default rules editable. The user should be able to disable or modify
them.

### 32.5 Learned Rules From Corrections

When the user changes a transaction category, the app should store the
correction and offer a checkbox:

```text
Apply this category to similar future transactions
```

If selected, create a learned rule. Example — user changes
`PAYPAL *STEAMGAMES -> gaming`, the app creates:

```json
{
  "pattern": "PAYPAL *STEAM",
  "match_type": "contains",
  "category": "gaming",
  "confidence": 0.90,
  "source": "user_correction",
  "enabled": true
}
```

Learned rules must stay visible and editable. Do not create overly broad
learned rules automatically — e.g. do **not** create `PAYPAL -> gaming`, because
PayPal can represent many categories. Prefer merchant-specific or
description-specific patterns.

### 32.6 Review Workflow

Transactions should enter the review queue when:

- No category was found.
- Prediction confidence is below the configured threshold.
- Multiple rules matched different categories.
- The source is ambiguous (generic PayPal, Amazon, card payment entries).
- The amount is unusually high vs. previous transactions in the same category.
- The transaction is recurring but categorized differently than before.

Recommended default threshold:

```text
confidence < 0.75 -> needs_review = true
confidence >= 0.75 -> auto-assign category
```

The threshold can be hardcoded for the first version and made configurable
later.

---

## 33. Optional Local ML Classifier

### 33.1 Purpose

The ML classifier is a fallback for cases where no reliable rule exists. It
should not replace the rule system. It should only be enabled after enough
manually confirmed transactions exist.

### 33.2 Activation Requirement

The ML classifier should stay disabled until at least:

```text
100 manually confirmed transactions total
and
at least 10 confirmed transactions in at least 3 categories
```

With too little training data, ML predictions are mostly noise. The app should
not pretend to be smart before enough user-specific examples exist.

### 33.3 Recommended Model

Use a simple local classifier. Recommended first implementation:

```text
TF-IDF vectorizer over normalized transaction description
+ optional amount bucket
+ optional direction feature
+ Logistic Regression
```

Alternative: `TF-IDF + Multinomial Naive Bayes`.

Do not use: `BERT`, `LLM APIs`, `Cloud AI`, `External AI services`. These are
unnecessary for this use case and add privacy and complexity problems.

### 33.4 ML Input Features

The classifier may use:

```text
normalized_description
merchant_name
amount_bucket
direction
weekday
month
```

Keep the first implementation simple:

```text
normalized_description
amount_bucket
direction
```

Examples:

```text
"paypal steamgames" + expense + amount_20_50 -> gaming
"rewe dortmund" + expense + amount_20_100 -> groceries
"spotify" + expense + amount_5_20 -> subscriptions
```

### 33.5 Amount Buckets

Use amount buckets instead of raw amounts to prevent overfitting to exact
amounts:

```text
0_5
5_20
20_50
50_100
100_250
250_500
500_plus
```

### 33.6 ML Prediction Rules

When ML is enabled:

```text
If static rule matched:
    use static rule
elif learned rule matched:
    use learned rule
elif ML confidence >= 0.80:
    assign ML category
else:
    category = unknown
    needs_review = true
```

Recommended ML threshold: `0.80`. Use a stricter threshold for ML than for
deterministic rules.

### 33.7 ML Evaluation Screen

Add a small diagnostics section, not a complex ML dashboard. Show:

```text
Training examples
Number of categories with enough examples
Last training date
Accuracy on validation split
Most confused categories
```

The user should not need to understand machine learning. Use plain messages:

```text
The local classifier has enough examples to assist categorization.
```

or:

```text
The local classifier needs more confirmed transactions before it can be used reliably.
```

---

## 34. Database Updates (Update)

> **Reconciliation note.** These are the update's target table shapes. Part I
> already created `transactions`, `categories`, `categorization_rules`,
> `import_batches`, and `settings`. Apply the differences as **additive
> migrations** (new columns and new tables) rather than recreating existing
> tables. The update introduces two genuinely new tables —
> `category_corrections` and `ml_model_runs` — plus the extended transaction
> columns from section 32.3. The update's `category_rules` shape maps onto the
> existing `categorization_rules` table; add `normalized_pattern`,
> `confidence`, and `source` columns there instead of creating a second table.

### transactions

```sql
CREATE TABLE IF NOT EXISTS transactions (
    id TEXT PRIMARY KEY,
    date TEXT NOT NULL,
    description TEXT NOT NULL,
    normalized_description TEXT,
    merchant_name TEXT,
    amount REAL NOT NULL,
    direction TEXT NOT NULL,
    account_name TEXT,
    assigned_category_id TEXT,
    predicted_category_id TEXT,
    prediction_source TEXT NOT NULL DEFAULT 'unknown',
    prediction_confidence REAL NOT NULL DEFAULT 0.0,
    needs_review INTEGER NOT NULL DEFAULT 1,
    is_user_confirmed INTEGER NOT NULL DEFAULT 0,
    source_file TEXT,
    transaction_hash TEXT UNIQUE NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

### categories

```sql
CREATE TABLE IF NOT EXISTS categories (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    parent_id TEXT,
    type TEXT NOT NULL,
    color_token TEXT,
    is_archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

### category_rules

```sql
CREATE TABLE IF NOT EXISTS category_rules (
    id TEXT PRIMARY KEY,
    pattern TEXT NOT NULL,
    normalized_pattern TEXT NOT NULL,
    match_type TEXT NOT NULL,
    category_id TEXT NOT NULL,
    confidence REAL NOT NULL,
    source TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

### category_corrections

```sql
CREATE TABLE IF NOT EXISTS category_corrections (
    id TEXT PRIMARY KEY,
    transaction_id TEXT NOT NULL,
    previous_category_id TEXT,
    new_category_id TEXT NOT NULL,
    previous_prediction_source TEXT,
    created_learned_rule_id TEXT,
    created_at TEXT NOT NULL
);
```

### ml_model_runs

```sql
CREATE TABLE IF NOT EXISTS ml_model_runs (
    id TEXT PRIMARY KEY,
    trained_at TEXT NOT NULL,
    training_example_count INTEGER NOT NULL,
    category_count INTEGER NOT NULL,
    validation_accuracy REAL,
    model_path TEXT,
    notes TEXT
);
```

---

## 35. Dashboard and Charts (Update)

> **Reconciliation note.** Part I already ships a Dashboard and Reports screen
> (Phase 7). This section is the richer dashboard target. Treat the existing
> dashboard cards and CSS/SVG charts as the starting point and extend them.

### 35.1 Dashboard Goal

The dashboard should quickly answer:

```text
How much money came in this month?
How much money went out this month?
How much is left?
What is my savings rate?
Where did my money go?
Which categories are getting worse?
Which recurring payments exist?
Which transactions still need review?
```

The dashboard should be practical, calm, and readable. Do not turn it into a
decoration-heavy analytics product.

### 35.2 Dashboard Layout

```text
Top bar:
- App title
- Current selected month
- Month selector
- Import button
- Review queue button

Summary cards:
- Income
- Expenses
- Balance
- Savings rate
- Transactions needing review

Main chart area:
- Monthly income vs expenses
- Expense breakdown by category
- Category trend
- Recurring payments

Secondary insights:
- Top 5 spending categories
- Largest transactions
- Unusual spending alerts
- Recent imports
```

### 35.3 Summary Cards

Create five summary cards.

- **Income** — total income for the selected month, e.g. `2,150.00 €`.
- **Expenses** — total expenses for the selected month, e.g. `1,540.00 €`.
- **Balance / Left Over** — income minus expenses, e.g. `610.00 €`.
- **Savings Rate** — `savings_rate = (income - expenses) / income * 100`. If
  income is zero, show `No income data`.
- **Needs Review** — number of transactions needing review, e.g.
  `12 transactions`. Clicking the card opens the review queue.

### 35.4 Chart 1: Income vs Expenses Over Time

Type: line chart or grouped bar chart. Recommended first implementation:
grouped bar chart. Purpose: shows whether the user consistently spends less than
they earn.

Data: `month`, `income_total`, `expense_total`, `balance`.

Design:

- Income and expenses should be visually distinct.
- Balance can be shown as a smaller line later.
- Use the last 6 or 12 months. Default: last 6 months.

### 35.5 Chart 2: Expense Breakdown by Category

Type: horizontal bar chart (rankings are easier to compare than a pie chart).
Purpose: shows where money went during the selected month.

Data: `category_name`, `expense_total`, `percentage_of_total_expenses`.

Behavior:

- Show top 8 categories; group the rest as "Other".
- Exclude income categories.
- Clicking a category filters the transaction list.

### 35.6 Chart 3: Category Spending Trend

Type: line chart. Purpose: shows whether a selected category is increasing,
decreasing, or stable.

Data: `month`, `category_expense_total`.

Behavior:

- Default selected categories: groceries, eating_out, subscriptions, shopping.
- User can toggle categories. Show last 6 months by default.

### 35.7 Chart 4: Savings Rate Trend

Type: line chart. Purpose: shows whether the user consistently keeps money
after expenses.

Formula: `savings_rate = (income - expenses) / income * 100`.
Data: `month`, `savings_rate`.

Behavior: show last 6 or 12 months. A target reference line can be added later;
the first version does not need target settings.

### 35.8 Chart 5: Recurring Payments

Type: table plus horizontal bar chart. Purpose: shows regular payments such as
subscriptions, rent, insurance, and phone contracts.

A recurring payment candidate exists if:

```text
same merchant or similar description
same or similar amount
appears at least 2 times
roughly monthly interval
```

Data: `merchant_name`, `category`, `average_amount`, `frequency`,
`last_seen_date`.

First version can use simple matching:

```text
normalized_description similarity
amount difference <= 2.00 €
date distance roughly 25-35 days
```

Do not overbuild recurring payment detection at first.

### 35.9 Chart 6: Largest Transactions

Type: table. Purpose: shows the largest expenses in the selected month.

Columns: `date`, `description`, `amount`, `category`, `prediction_source`.

Behavior:

- Show top 10 expenses.
- Clicking a row opens the transaction detail.
- If a transaction is user-confirmed, show a small confirmed indicator.

### 35.10 Chart 7: Uncategorized / Review Queue Summary

Type: small status card plus table. Purpose: keeps the user honest — the
dashboard should show when the data is not clean yet.

Data: `unknown_count`, `low_confidence_count`, `conflicting_rule_count`.
Example:

```text
12 transactions need review
7 unknown
4 low-confidence ML predictions
1 conflicting rule match
```

This should be visible but not visually aggressive.

### 35.11 Dashboard Chart Priority

Build charts in this order:

```text
1. Summary cards
2. Expense breakdown by category
3. Income vs expenses over time
4. Largest transactions
5. Review queue summary
6. Savings rate trend
7. Category spending trend
8. Recurring payments
```

The first five provide immediate value. The later charts require more
historical data.

---

## 36. Dark UI Theme (Update)

### 36.1 General Direction

The app must always use dark mode. There is no light/dark switch. The UI should
feel calm, focused, and slightly technical, not playful. The provided palette is
the main identity of the app.

Provided colors:

```text
#0c343d  rgb(12, 52, 61)
#134f5c  rgb(19, 79, 92)
#45818e  rgb(69, 129, 142)
#76a5af  rgb(118, 165, 175)
#9fc5e8  rgb(159, 197, 232)
```

### 36.2 Design Tokens

Use CSS variables.

```css
:root {
  --color-bg: #071f25;
  --color-bg-elevated: #0c343d;
  --color-panel: #103f49;
  --color-panel-hover: #134f5c;

  --color-primary: #45818e;
  --color-primary-hover: #76a5af;
  --color-primary-soft: rgba(69, 129, 142, 0.22);

  --color-accent: #9fc5e8;
  --color-accent-soft: rgba(159, 197, 232, 0.16);

  --color-border: rgba(159, 197, 232, 0.18);
  --color-border-strong: rgba(159, 197, 232, 0.35);

  --color-text: #e7f3f6;
  --color-text-muted: #a8c5cc;
  --color-text-subtle: #76a5af;

  --color-success: #8fd6a4;
  --color-warning: #f2c879;
  --color-danger: #ef8f8f;
  --color-info: #9fc5e8;

  --shadow-panel: 0 12px 30px rgba(0, 0, 0, 0.28);
  --radius-sm: 6px;
  --radius-md: 10px;
  --radius-lg: 16px;
}
```

Notes:

- `#071f25` is a deeper background because `#0c343d` is too bright for the
  entire app background.
- Success, warning, and danger colors are added because the provided palette
  has no semantic feedback colors. Use semantic colors sparingly.

### 36.3 Theme Color Usage

- **App background:** `background: var(--color-bg);`
- **Sidebar:** `background: var(--color-bg-elevated); border-right: 1px solid
  var(--color-border);`
- **Cards and panels:** `background: var(--color-panel); border: 1px solid
  var(--color-border); box-shadow: var(--shadow-panel); border-radius:
  var(--radius-lg);`
- **Hover state:** `background: var(--color-panel-hover);`
- **Primary buttons:** `background: var(--color-primary); color:
  var(--color-text);` Hover: `background: var(--color-primary-hover);`
- **Secondary buttons:** `background: transparent; border: 1px solid
  var(--color-border-strong); color: var(--color-accent);`
- **Text:** main `var(--color-text)`, muted `var(--color-text-muted)`, subtle
  labels `var(--color-text-subtle)`.

### 36.4 Chart Colors

Recommended chart color order:

```text
#9fc5e8
#76a5af
#45818e
#134f5c
#0c343d
```

For charts on a dark background, avoid `#0c343d` for thin lines (low contrast);
use it mainly for fills, background bands, or less important series.

Semantic financial colors:

```text
Income: #8fd6a4
Expenses: #ef8f8f
Balance: #9fc5e8
Savings rate: #76a5af
Needs review: #f2c879
```

These are intentionally muted to fit the dark theme.

### 36.5 Component Style Requirements

**Buttons** — compact, readable, not overly rounded:

```text
border-radius: 8px
font-weight: 600
height: 36-40px
```

**Input fields:**

```css
background: #092a31;
border: 1px solid var(--color-border);
color: var(--color-text);
```

Focus: `border-color: var(--color-accent); box-shadow: 0 0 0 3px
var(--color-accent-soft);`

**Tables** — dense but readable:

```text
row height: 42-48px
header background: #0c343d
row hover: #134f5c
border color: var(--color-border)
```

Important columns: `date`, `description`, `amount`, `category`,
`prediction source`, `review status`.

**Badges** — for `manual`, `rule`, `learned_rule`, `ml_model`, `unknown`,
`needs_review`, `confirmed`:

```text
manual: #9fc5e8
rule: #76a5af
learned_rule: #45818e
ml_model: #f2c879
unknown: #ef8f8f
confirmed: #8fd6a4
```

**Sidebar navigation** — recommended items: Dashboard, Transactions, Review,
Categories, Rules, Imports, Settings. Active item:

```css
background: var(--color-primary-soft);
color: var(--color-accent);
border-left: 3px solid var(--color-accent);
```

> **Reconciliation note.** Part I's navigation (section 7) is Dashboard,
> Import, Transactions, Categories, Rules, Reports, Settings. The update adds a
> dedicated **Review** entry and renames Import → Imports. Add the Review entry;
> keep Reports if its content is still wanted, or fold it into the dashboard.

---

## 37. Screen Updates

### 37.1 Dashboard Screen

Must include: summary cards, expense breakdown chart, income vs expenses chart,
largest transactions table, review queue card.

Should later include: savings rate chart, category trend chart, recurring
payments chart/table.

### 37.2 Transactions Screen

Must include: transaction table, search, date range filter, category filter,
prediction source filter, needs review filter, manual category assignment, bulk
category assignment.

### 37.3 Review Screen

The review screen is where uncertain transactions are corrected. Must include:

```text
only transactions with needs_review = true
suggested category if available
confidence
prediction source
category dropdown
confirm button
apply to similar future transactions checkbox
bulk confirm option
```

The review screen should make correction fast. It should not feel like
accounting software.

### 37.4 Categories Screen

Must include: create category, rename category, archive category, set category
type, optional parent category, optional color token.

Category types:

```text
income
fixed_cost
living
lifestyle
financial_goal
other
```

> **Reconciliation note.** Part I uses category types `income | expense |
> transfer | ignore`. The update proposes a richer type taxonomy. If adopting
> it, migrate existing `expense` categories into the appropriate new type and
> preserve `transfer`/`ignore` semantics for the savings-rate calculation
> (sections 16–17).

### 37.5 Rules Screen

Must include: list of static and learned rules, create rule, edit rule, disable
rule, delete rule, test rule against existing transactions, show number of
matches. The user should be able to understand why a transaction was
categorized.

### 37.6 Settings Screen

Must include: confidence threshold, ML enabled/disabled, ML status, database
location, import defaults. Do not include a light/dark mode switch.

---

## 38. Updated Implementation Plan (Phases 10–15)

These phases continue the Part I plan (Phases 1–9). Build incrementally; keep
the app runnable after each phase. Do not jump directly to ML.

Phase mapping from `update.md`: update Phase 1 → **Phase 10**, update Phase 2 →
**Phase 11**, update Phase 3 → **Phase 12**, update Phase 4 → **Phase 13**,
update Phase 5 → **Phase 14**, update Phase 6 → **Phase 15**.

### Phase 10 — Update Data Model and Dark Theme

Implement:

```text
database migrations (extended transaction columns; new tables)
updated transaction model
category rules model (extended)
corrections model
CSS design tokens
dark app shell
sidebar navigation (add Review)
```

Acceptance criteria:

```text
App starts in dark mode
Theme colors are applied consistently
Database tables/columns exist
Navigation works
No light mode exists
```

### Phase 11 — Rule-Based Categorization (Update)

Implement:

```text
normalization function
static rule matching
category assignment
prediction source
confidence score
needs_review logic
```

Acceptance criteria:

```text
Known merchants are categorized automatically
Unknown transactions go to review
Prediction source is stored
Confidence is stored
Manual user-confirmed categories are not overwritten
```

### Phase 12 — Learned Rules From Corrections

Implement:

```text
manual correction workflow
correction history
learned rule creation
apply to similar future transactions checkbox
rules screen visibility
```

Acceptance criteria:

```text
User can correct a transaction
Correction is stored
Optional learned rule is created
Future matching transactions use learned rule
Learned rules can be disabled
```

### Phase 13 — Dashboard MVP (Update)

Implement:

```text
summary cards
expense breakdown chart
income vs expenses chart
largest transactions table
review queue card
```

Acceptance criteria:

```text
Dashboard loads from local database
Selected month is respected
Charts update after import/correction
Review card opens review screen
Expense category chart excludes income
```

### Phase 14 — Optional Local ML

Implement only after Phases 10–13 are stable.

Implement:

```text
training data extraction
minimum data checks
TF-IDF classifier
model training
prediction confidence
model diagnostics
ML fallback in categorization pipeline
```

Acceptance criteria:

```text
ML stays disabled until enough data exists
ML only runs after rules fail
ML predictions below threshold go to review
ML never overwrites user-confirmed categories
Diagnostics show model status clearly
```

### Phase 15 — Advanced Dashboard

Implement:

```text
savings rate trend
category spending trend
recurring payments detection
recurring payments table/chart
unusual spending detection
```

Acceptance criteria:

```text
Savings rate is calculated correctly
Category trend uses selected categories
Recurring payments are detected conservatively
Unusual spending alerts do not spam the user
```

---

## 39. Update Guardrails

### 39.1 Do Not Build Yet

```text
Bank API integration
PDF import
Cloud AI
LLM categorization
Forecasting
Budget automation
Mobile app
User accounts
Cloud sync
```

### 39.2 Privacy

The app must remain local. Do not send transactions, categories, database
content, or imported files to external services.

### 39.3 Explainability

Every automatic category must be explainable. The user should be able to
answer: "Why was this categorized this way?" Possible explanation text:

```text
Matched rule: "REWE" -> Groceries
```

or:

```text
Predicted by local classifier with 84% confidence
```

or:

```text
Learned from your previous correction on 2026-06-12
```

---

## 40. Updated Default Categories

Use these default categories unless the user changes them.

```text
Income
- salary
- refunds
- other_income

Fixed Costs
- rent
- utilities
- insurance
- phone_internet
- subscriptions

Living
- groceries
- household
- pharmacy
- transport

Lifestyle
- eating_out
- gaming
- clothing
- entertainment
- shopping

Financial Goals
- savings
- investing
- emergency_fund
- debt_repayment

Other
- cash_withdrawal
- bank_fees
- taxes
- unknown
```

> **Reconciliation note.** This list largely matches the Part I defaults
> (section 8.4) already seeded on first run. The update adds `taxes`, uses
> `car_fuel` in rule examples (section 32.4), and groups categories under the
> richer type taxonomy (section 37.4). Only seed missing categories on existing
> databases; do not duplicate categories already present.

---

## 41. Update Build Order

Use this update as an extension of the existing project specification. Build
incrementally. Do not jump directly to ML. Start with deterministic
categorization, corrections, learned rules, and dashboard value.

The correct order is:

```text
Make the data clean.
Make categorization explainable.
Make correction fast.
Make the dashboard useful.
Add ML only when enough confirmed data exists.
```

The final result should be a local dark-mode Windows desktop app that can import
transaction files, categorize transactions, learn from corrections, and show
clear dashboard insights.
