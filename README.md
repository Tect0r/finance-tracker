# Local Finance Tracker

A small, **local-first** Windows desktop app for understanding and controlling
personal finances. Import bank statement CSVs, categorize income and expenses,
define simple categorization rules, review monthly spending, and export
summaries — all stored locally on your machine.

> Status: **Feature complete — all phases done (Part I 1–9, Part II 10–15).**
> Part I core features: Categories, Rules, **CSV import**, **automatic
> categorization**, the **Transactions review screen**, the **Dashboard +
> Reports**, **Settings**, and a Windows `.exe` + MSI/NSIS installers.
> Part II (smart categorization, local ML, richer dashboard, dark theme):
> **Phase 10** shipped the fixed **dark UI theme** (no light mode) and the
> extended data model. **Phase 11** added the **hybrid rule pipeline** —
> prediction source (`rule`/`unknown`), confidence, and a `needs_review` flag
> (confidence < 0.75 → review), feeding a working **Review** queue with plain-
> language explanations and one-click confirm/correct. **Phase 12** adds
> **learning from corrections**: every manual category change is logged, and you
> can opt in to create a merchant-specific **learned rule** that auto-categorizes
> similar future transactions. Learned rules appear on the Rules screen (tagged
> *Learned*, with confidence) and can be edited or disabled. **Phase 13**
> rebuilds the **Dashboard** for the selected month: five summary cards (Income,
> Expenses, Balance, Savings rate, and a clickable **Needs review** card that
> opens the queue), an income-vs-expenses bar chart over the last 6 months, an
> expense-breakdown chart (top categories + "Other", income excluded), and a
> largest-expenses table showing each transaction's prediction source and a
> confirmed indicator. **Phase 14** adds an **optional local ML classifier**
> (Naive Bayes over description + amount/direction features, fully on-device — no
> cloud, no LLM). It stays off until you have enough confirmed data (≥100
> transactions across ≥3 categories), runs only as a fallback after rules,
> auto-assigns above a configurable confidence threshold (default 80%) and sends
> the rest to review, and never overwrites a category you confirmed. Enable it,
> set the threshold, train it, and see its status/accuracy under
> **Settings → Smart categorization**. **Phase 15** rounds out the dashboard
> with a **savings-rate trend**, a **category-spending trend** (toggle the
> categories to compare), a conservative **recurring-payments** list, and
> non-spammy **unusual-spending** alerts (expenses well above a category's
> historical norm). The app is now feature-complete against the specification.
>
> **Since then (June–Sept 2026):** 65-category two-level system; top-down
> **Budget** (fixed commitments, savings, flexible envelopes) and **Monthly
> Close**; **Upcoming & Recurring** payments (merchant-based detection, rename);
> **Accounts / Safe-to-spend**; **Goals**; **PayPal CSV matching** (enrichment,
> fuzzy matching with configurable amount tolerance, PayPal Review page);
> manual **New transaction** dialog; restore-database; resizable/sortable
> tables; full **EN/DE UI** (language switch in Settings) and a **Help** page.
> Detailed progress: `docs/REDESIGN_PROGRESS.md`, `docs/PROJECT_CLEANUP.md`;
> historical specs in `docs/specs/`.
>
> _Upgrading an existing database:_ transactions imported before Phase 11 start
> flagged for review; open **Rules → Apply rules to all** once to recompute
> their prediction source, confidence, and review status.

## What this app does

- Runs entirely locally — your financial data never leaves your computer.
- Stores everything in a local SQLite database.
- Manages spending/income **categories** (create, edit, deactivate, reactivate).
- Ships with a sensible set of default categories on first run.
- Manages **categorization rules** (contains / starts with / exact / regex,
  with priorities) and **auto-categorizes** transactions during import, with an
  `Unknown` fallback. Rules can be reapplied to uncategorized transactions
  (safe) or to all transactions (overwrites manual edits, with confirmation).
- **Reviews transactions** in a searchable, filterable table (by month,
  category, type, uncategorized-only, show-ignored): correct categories, add
  notes, mark as ignored, bulk-categorize or delete selections, and create a
  rule directly from a transaction's description.
- **Dashboard & Reports**: monthly income/expenses/net/savings rate, top
  spending categories, uncategorized count, category breakdown with
  month-over-month change and budget tracking, top merchants, simple recurring
  -payment detection, and a net-balance trend chart. Transfers and ignored
  transactions are excluded from totals; savings rate is N/A when income is 0.
- **Settings**: choose currency and date format, see the local database path,
  back up the database, export transactions as CSV, import/export categories
  and rules as JSON (matched by name), and a confirmed danger zone to delete
  all transactions or reset the database to defaults.
- **Imports CSV bank statements**: detects the delimiter (comma/semicolon/tab),
  decimal separator, and the Date/Description/Amount columns (with a manual
  mapping fallback), normalizes dates/amounts, **skips duplicate rows**, and
  shows an import summary (found / valid / imported / duplicate / invalid).
  Sample files live in `test-data/`.

## What this app does NOT do

- No cloud sync, no analytics, no external API calls.
- No AI / LLM processing.
- No direct bank-API connections.
- No PDF import (CSV is the planned V1 import format).
- No investment tracking, tax reporting, or multi-user accounts.

## Tech stack

- **Tauri 2** — desktop shell and Windows `.exe` packaging.
- **React + TypeScript + Vite** — UI.
- **Rust** — backend commands for database access.
- **SQLite** (via `rusqlite`, bundled) — local storage.

## Prerequisites

- [Node.js](https://nodejs.org/) 18+ and npm.
- [Rust](https://www.rust-lang.org/tools/install) (stable toolchain).
- On Windows: **Microsoft Visual Studio C++ Build Tools** and the
  **WebView2 runtime** (preinstalled on Windows 11).

## Run in development

```bash
npm install
npm run tauri dev
```

This starts Vite and launches the desktop window. On first start the app
creates the database and seeds the default categories.

## Build the Windows `.exe`

```bash
npm run tauri build
```

This produces (under `src-tauri/target/release/`):

- `local-finance-tracker.exe` — the standalone application.
- `bundle/msi/Local Finance Tracker_<version>_x64_en-US.msi` — MSI installer.
- `bundle/nsis/Local Finance Tracker_<version>_x64-setup.exe` — NSIS setup installer.

Run either installer to install the app, or launch the standalone `.exe`
directly. The local database is created on first launch and persists across
restarts and reinstalls (it lives in `%APPDATA%`, see below).

## Where local data is stored

The SQLite database lives in the OS application-data directory:

```
%APPDATA%\com.localfinancetracker.app\finance.db
```

(`%APPDATA%` is typically `C:\Users\<you>\AppData\Roaming`.)

## How to back up data

Use **Settings → Back up database** to copy the database to a location you
choose. You can also export transactions as CSV and your categories/rules as
JSON from the same screen. To restore, use **Settings → Restore database (.db)** (or copy a
backed-up `finance.db` back to the location above). Manual copying of `finance.db` also works at any time.

## Supported import formats

- Planned for V1: **CSV** bank statements (German/European formats included —
  decimal comma, `DD.MM.YYYY` dates, separate debit/credit columns).
- Not supported: PDF, XLSX, direct bank connections.

## Known limitations (V1)

- CSV formats differ between banks; column mapping may be required.
- PDF import is not supported.
- No automatic exchange-rate handling or multi-currency support.
- Categorization quality depends on user-defined rules and manual correction.
- Reports are only as accurate as the imported and categorized data.

## Project structure

```
finance-tracker/
  src/                      React + TypeScript frontend
    components/             Navigation, forms, dialogs, shared tables
    hooks/ i18n/            Table layout hooks; EN/DE translations
    pages/                  One component per nav section
    services/api.ts         Wrappers around Tauri backend commands
    types/                  Shared TypeScript types
  src-tauri/                Rust backend (Tauri)
    src/
      lib.rs                App setup, state, command registration
      db.rs                 SQLite init, migrations, default seeding
      models.rs             Serializable data models
      categories.rs rules.rs  Category and rule CRUD commands
      transactions.rs reports.rs budget/plan.rs close.rs recurring.rs
      accounts.rs goals.rs paypal.rs ml.rs settings.rs ...
  docs/
    specs/                  Historical build specifications
    REDESIGN_PROGRESS.md    UI/UX redesign tracker
    PROJECT_CLEANUP.md      Tech-debt/cleanup log
    MULTI_ACCOUNT_PROGRESS.md  Multi-account upgrade tracker
  test-data/                Small synthetic sample CSVs
```
