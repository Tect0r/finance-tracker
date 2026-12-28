# UI/UX Redesign — Progress Tracker

Spec: `finance_tracker_ui_ux_redesign_spec.md`. Working **top-down** by spec section.
Update this file as sections complete so work can resume after a restart.

Legend: ✅ done · 🚧 in progress · ⬜ not started

## Foundation / phases
- ✅ §2 Navigation — grouped sidebar (Overview/Planning/Transactions/Configuration), renames, Help item
- ✅ §3 i18n — `src/i18n/{en,de,index}.ts`, `language` setting, live switch; nav/settings/help translated
- ✅ §4 Help page — with EN/DE PayPal CSV export tutorial
- ✅ §18 Settings — "Language & display" section + language selector
- ✅ §19 Colors — dark-teal tokens already match; left as-is

## Page redesigns (top-down)
- ✅ §5 Dashboard — upcoming-irregular card already existed; added section group headers
- ✅ §6 Import — two cards: Bank + PayPal
- ✅ §7 PayPal Matching — renamed, summary cards, search, filters
- ✅ §8 Transactions — enriched display + provenance badges + secondary original line; detail via expandable row + Edit (full side-panel still optional)
- ✅ §9 Review — empty state with actions
- ✅ §10 Rules — summary cards + filters (source/status/category/search), newest-first
- ✅ §11 Categories — already implemented (parent group rows + indented children + "group" tag); verified
- ✅ §12 Budget — verified: `plan-summary-row` flexes breakdown + allocation pie side-by-side, wraps on small screens
- ✅ §13 Upcoming & Recurring — verified: titled "Upcoming & Recurring", separated cards (Detected / Confirmed / Upcoming) with empty states + top-right actions
- ✅ §14 Accounts — verified: "Safe to spend" card + "Accounts" card with add form
- ✅ §15 Goals — improved empty state (placeholder-note + New goal button)
- ✅ §16 Reports — section titles: Monthly Summary / Spending by Category / Top Merchants / Recurring Payments / Balance Trend
- ✅ §17 Monthly Close — status card (ready-to-close headline, review/flexible/result lines, close button) + collapsible sections (default-open: Summary always, Flexible envelopes, Unplanned)

## Polish (§20 phase 5) — after pages
- ✅ shared components — `PageHeader` + `EmptyState` created and adopted on Rules,
  Categories, Goals, Accounts, Reports, Transactions, Review (page titles now i18n
  via nav.* keys). `Card` = existing `.panel`. (Dashboard/Budget/Upcoming/Monthly
  Close/PayPal/Import keep bespoke headers that already follow the pattern.)
- ✅ full per-page i18n threading — all 13 pages' bodies translated (EN/DE), PLUS the
  Budget sub-form field labels (placeholders/Save/Cancel/Active/no-category/no-goal/
  due-day/area/Frequency) and the Dashboard largest-expenses drill-down (crumbs +
  both tables + include-internal toggle). Only enum dropdown VALUES (FREQUENCIES,
  account/payment/category-type, recurring frequency) and dynamic toast strings
  (e.g. "X transactions categorized") + backend `flexibleMessage` remain English —
  accepted as low priority.
  Original (pre-2026-06-20) note retained below:
- (history) full per-page i18n threading — DONE: nav, settings, help, all page titles;
  full body of **Transactions** + **Review**; **Budget** chrome (title, intro, calc
  labels, pie title, section headers, totals, empty states, add buttons) — Budget
  sub-FORM field labels (Name/Due day/category dropdowns/payment type in FixedForm,
  SavingsForm, EnvelopeForm, PlannedForm) still English. Key groups: `tx`, `review`,
  `budget`, `dash`, `reports`, `close`, `upcoming`, `accounts`, `goals`, `categories`,
  `rules`, `txType`, `months`, `common.*`. **Dashboard** chrome + **Reports** +
  **Monthly Close** + **Upcoming & Recurring** + **Accounts** + **Goals** +
  **Categories** + **Rules** (full) done.
  REMAINING page bodies (English): Import, PayPal Matching, the 4 Budget sub-forms,
  Dashboard drill-down table headers, backend-supplied `flexibleMessage` on Close.
  Also still English: category type badge values, account/payment type dropdown
  values, recurring `frequency` values (enum-ish; low priority). NOTE: import i18n as `t as tr` in
  pages whose map var is `t` (TransactionsPage, BudgetPage, DashboardPage; AccountsPage
  has a harmless `ACCOUNT_TYPES.map((t)=>` shadow but uses plain `t` elsewhere).
- ✅ tooltips — global truncation tooltips: `addTruncationTitles()` in useResizableColumns
  sets a `title` on any clipped body cell (removed when it fits). Table truncation
  already handled by fit-to-container + ellipsis. Contrast = dark-teal tokens (good);
  responsive = desktop Tauri app, acceptable.
- ✅ enum dropdown values — `enums.*` group: frequencies, account types, payment types,
  category-type badge, recurring frequency all translated (EN/DE).
- ✅ installers REBUILT + boot-verified 2026-06-20: `npm run tauri build` →
  `Local Finance Tracker_0.1.0_x64_en-US.msi` + `..._x64-setup.exe`; launched the
  release exe, confirmed it stays running.

## STATUS: ✅ COMPLETE
Entire UI/UX redesign + full EN/DE i18n + all polish done, and installers rebuilt &
boot-verified (0.1.0). Nothing outstanding. Only dynamic toast/notice strings and the
backend `flexibleMessage` remain English by choice (transient, low value).

## NEXT WHEN RESUMING
**i18n COMPLETE** — all 13 page bodies + Budget sub-forms + Dashboard drill-down, EN/DE,
building green (140 Rust tests + tsc + vite). Only enum dropdown VALUES + dynamic toast
strings + backend `flexibleMessage` remain English (accepted low priority). The whole
redesign spec (foundation + nav + Help + i18n + shared components + pages §5–§17) is
DONE. Truly remaining = optional only: tooltips on truncated cells, contrast/responsive
review, and rebuilding the installers whenever wanted.

Build checks: `cd src-tauri && cargo test`; `npx tsc --noEmit`; `npm run build`.
All currently green as of this checkpoint.

## Post-completion changes (not part of the original spec)
- 2026-07-01 — Recurring detection reworked (merchant-key grouping, median amount
  cluster); inline **Rename** for recurring payments (`name_customized`).
- 2026-09-22 — Settings: **PayPal fuzzy-match amount tolerance** (`fuzzyAmountTolerance`,
  default 1.00 €, used by `paypal::base_score`); manual **NewTransactionDialog** on the
  Transactions page. Installers rebuilt same day (0.1.0).
- 2026-11-07 — Re-audit: 184 Rust + 119 frontend tests, tsc green.
