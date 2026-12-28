# Local Finance Tracker – Multi-Account, Budget Tags, Updates and Full Backup Upgrade

## Claude Code Implementation Specification

This specification extends the existing, completed Local Finance Tracker. It is an incremental upgrade, not a rewrite.

Implement the work in small, independently testable slices. Preserve all existing behavior unless this document explicitly changes it. Inspect the repository before choosing concrete table, component, command, or file names; adapt the design to the existing architecture instead of creating a parallel system.

---

## 1. Goals

Add the following capabilities:

1. Multiple financial accounts in one local installation.
2. Explicit account selection during every CSV import.
3. A persistent account dropdown in the left sidebar with an aggregate view.
4. Correct handling of transfers between the user's own accounts.
5. Budgets linked to one or more tags and scoped to selected accounts or all accounts.
6. Rules that can automatically assign tags.
7. Application updates that preserve all user data without manual export/import.
8. A complete one-file backup and restore workflow containing all user data.

The user's brother will run a separate local installation and wants to manage approximately five accounts. Do not add multi-user authentication, shared databases, cloud synchronization, or permissions.

---

## 2. Non-goals

- Do not rewrite the application.
- Do not introduce accounts for app login or user identities. “Account” means a financial account.
- Do not add cloud storage or cloud APIs.
- Do not require export/import for normal application updates.
- Do not merge two independent full backups in the first implementation.
- Do not silently delete transactions, categories, rules, budgets, reports, or settings during migration.
- Do not store online-banking credentials, PINs, passwords, or full payment authentication data.

---

## 3. Mandatory reconnaissance before implementation

Before changing code, inspect and document briefly:

- Current framework and Tauri version.
- Current SQLite access layer and schema.
- Existing migration or schema-version mechanism.
- Current location of the production database and settings.
- Current transaction, import, rule, category, tag, budget, planned-payment, monthly-close, PayPal, and ML-related models.
- Existing CSV duplicate-detection logic.
- Existing installer/update behavior.
- Existing tests and the commands required to run them.

Then map the terms in this specification to the actual repository. Do not create duplicate models or services when an existing implementation can be extended.

If production data is currently stored inside the installation directory, treat moving it to a persistent OS application-data directory as a required migration. Never move or overwrite the only copy without first creating and validating a safety copy.

---

## 4. Core invariants

These rules must remain true throughout the implementation:

1. Every transaction belongs to exactly one financial account.
2. Existing transactions remain accessible after migration.
3. The aggregate view combines all active accounts without double-counting transfers.
4. A transfer between owned accounts changes account balances but is not income or spending.
5. A transaction counts at most once toward a specific budget, even if it matches multiple linked tags.
6. A budget's calculated scope is defined by the budget itself, not by the currently selected sidebar view.
7. Normal app updates replace application binaries but preserve the persistent data directory.
8. Every destructive restore or schema migration creates a recoverable safety backup first.
9. All migrations are ordered, transactional where SQLite permits it, and safe to resume or diagnose after failure.
10. Color must never be the only carrier of status information because the user has red–green color weakness.

---

## 5. Financial account model

Extend the existing data model with an `accounts` entity. Use the repository's current ID conventions and naming style.

Required logical fields:

- stable ID
- display name
- account type, such as checking, savings, credit card, PayPal, cash, or other
- optional institution/provider name
- optional identifying suffix such as the last four IBAN digits
- optional icon
- accessible color token
- sort order
- active/archived state
- creation and update timestamps where the current schema uses them

Do not require a full IBAN. If the existing application already stores additional bank metadata, associate it with the account and include it in full backups.

Every transaction must receive a non-null `account_id` foreign key. Choose an appropriate deletion policy:

- An account containing transactions cannot be hard-deleted through normal UI.
- Such accounts can be archived.
- An empty account may be deleted after confirmation.

### Migration of existing data

For existing databases:

1. Create one default account, for example `Bisheriges Hauptkonto`.
2. Assign every existing transaction and relevant account-bound record to it.
3. Add and enforce the non-null foreign key only after all rows are assigned.
4. Preserve all current calculations before introducing aggregate behavior.
5. Make the generated account editable in the account-management screen.

The migration must be tested with a representative copy of the pre-upgrade schema.

---

## 6. Account management UI

Add a small account-management screen reachable from the sidebar dropdown.

Supported actions:

- Create an account.
- Edit name, type, provider, suffix, icon, and accessible color.
- Reorder accounts.
- Archive and reactivate accounts.
- Delete only empty accounts after confirmation.

Archived accounts remain available in historical data and backups but are hidden from the primary dropdown by default.

Do not use color alone to distinguish accounts. Always show the account name and optionally an icon or short type label.

---

## 7. Global sidebar account selector

Add a persistent dropdown in the left sidebar:

```text
Gesamtübersicht
────────────────
Girokonto
Tagesgeld
PayPal
Kreditkarte
Gemeinschaftskonto
────────────────
Konten verwalten
```

Behavior:

- `Gesamtübersicht` represents all active accounts.
- Selecting an account sets a global view filter.
- Persist the last selected view locally.
- If the persisted account is archived or missing, fall back to `Gesamtübersicht`.
- The current account context must be visually and textually clear.

Apply the global view to screens where an account filter is meaningful, including:

- Dashboard totals and charts
- Transaction lists and search
- Monthly views and reports
- Planned-payment views
- Import history
- Other existing transaction-derived screens discovered during reconnaissance

Do not silently apply this UI filter to the stored definition of a budget. Budget progress is calculated from the budget's own scope. On an individual account view, either show budgets whose scope includes that account or label cross-account budgets clearly; never recalculate their official progress merely because the sidebar selection changed.

---

## 8. Simpler CSV import with mandatory account selection

Every CSV import must be associated with a target account before any transaction is committed.

Recommended flow:

1. Choose CSV file.
2. Select target account.
3. Parse and display the import preview.
4. Show the target account prominently in the preview.
5. Confirm import.

If import starts while a specific sidebar account is selected, preselect that account. The user must still be able to see and change it before confirmation. If `Gesamtübersicht` is selected, require an explicit account choice.

Requirements:

- Store `account_id` on the import batch and every created transaction.
- Include `account_id` in duplicate-detection boundaries so equal transactions on two different accounts are not treated as the same record.
- Reuse existing CSV mapping/profile logic.
- Allow an import profile to be reused where appropriate, but remember account-specific choices when that reduces repeated work.
- Preserve current bank and PayPal import behavior.
- Support moving a mistakenly assigned transaction or import batch to another account when this can be done safely.
- Keep the existing import preview and validation protections.
- If import undo exists, ensure it remains account-aware. If it does not exist, do not add it unless the repository structure makes it low risk.

Add tests for importing the same amount/date/description into two different accounts without false duplicate rejection.

---

## 9. Transfers between owned accounts

Introduce an explicit transfer relationship between two transactions on different owned accounts.

The implementation may use a dedicated transfer table or a stable transfer-group/link ID, whichever best fits the current schema. Preserve both original transactions.

Required behavior:

- Manually link two transactions as a transfer.
- Unlink an incorrect transfer.
- Display both sides as `Umbuchung` or the application's equivalent.
- Exclude linked transfers from income, expense, category-spending, and budget calculations.
- Include each side in the relevant account's balance flow.
- In `Gesamtübersicht`, the internal transfer has a net income/expense effect of zero.

Optional after the manual workflow is correct:

- Suggest possible transfer pairs using opposite signs, equal absolute amount, different accounts, and a small date window.
- Never auto-link silently. Require user confirmation.

Refunds are not internal transfers unless explicitly linked or classified as such by existing logic.

---

## 10. Tags and rule integration

Reuse the existing tag model if one exists. Otherwise add normalized tags and a many-to-many transaction/tag relationship.

Required behavior:

- Add and remove tags manually on a transaction.
- Assign multiple tags to one transaction.
- Filter transactions by tags.
- Preserve tags during transaction edits, account moves, backups, and restores.

Extend classification rules so a matching rule can assign one or more tags in addition to the existing category actions. Tag assignment must be idempotent: reapplying rules must not create duplicate relations.

Respect the current rule-priority and conflict behavior. Do not independently redesign the existing classification engine.

---

## 11. Budgets linked to tags

Extend each budget with a clearly defined account and tag scope.

Required logical properties:

- name
- amount
- existing period/recurrence definition
- all accounts or one/more selected accounts
- one or more linked tags
- existing category linkage, if already supported
- active/archived state if consistent with the current model

Use normalized many-to-many relations for budget/tag and, when multiple selected accounts are supported, budget/account membership. Do not store comma-separated IDs.

### Tag matching semantics

For the first implementation, linked tags use **OR semantics**:

> A transaction matches the budget when it contains at least one tag linked to that budget.

Even if a transaction contains several matching tags, it contributes only once to that budget. Use distinct transaction IDs or equivalent aggregation protection.

Do not add AND/exclusion expressions in the first implementation unless the existing filter engine already supports them cleanly.

### Budget calculation

A transaction contributes to budget consumption only when all applicable conditions are true:

- It falls inside the budget period.
- Its account is inside the budget's stored account scope.
- It contains at least one of the budget's tags.
- It is an expense according to existing sign/type conventions.
- It is not an internal transfer.
- It is not excluded by existing budget rules.

Refunds or reversals should reduce consumption according to the existing transaction semantics. Document and test the chosen behavior rather than adding a second incompatible refund model.

Overlapping budgets are allowed. If one transaction matches two distinct budgets, it may count once in each. The UI should make overlapping scopes understandable and may warn during budget editing, but must not silently change the definitions.

### Budget UI

For each budget show:

- budget amount
- amount consumed
- amount remaining
- percentage consumed
- accessible progress indicator
- linked tags
- account scope
- click-through list of the exact transactions included in the calculation

Progress and warning states must combine text/symbols with color. Do not rely on red versus green alone.

The transaction drill-down total must exactly reproduce the budget's displayed consumed amount.

---

## 12. Persistent data location and application updates

Normal application updates must never require a manual export/import cycle.

Store the database and all persistent user-generated data in the operating system's application-data directory, not beside the executable or inside a versioned installation directory. Use the Tauri path APIs appropriate to the installed version instead of hard-coded usernames or absolute paths.

Separate:

- application binaries and static assets
- persistent user database
- persistent settings and import profiles
- cache and logs
- backups

Installing a newer application version over the existing one must replace only application files. On first launch, the application runs any missing schema migrations.

### Migration runner

Maintain an explicit schema version and ordered migrations.

Before applying migrations to a production database:

1. Close or checkpoint active SQLite WAL state safely.
2. Create a validated pre-migration backup.
3. Apply required migrations in order.
4. Run integrity and foreign-key checks.
5. Commit and record the new schema version only after success.
6. On failure, preserve diagnostics and restore or offer recovery from the safety backup without destroying the original.

Test upgrading across skipped versions, not only from the immediately previous version.

Automatic signed Tauri updates are optional for this tranche. A newer signed installer that upgrades in place is acceptable initially, provided persistent data survives. Do not implement an insecure unsigned updater.

---

## 13. Complete backup and restore

Add a simple data-management area containing at least:

- `Vollständiges Backup erstellen`
- `Vollständiges Backup wiederherstellen`
- existing or optional human-readable transaction export

The full backup is the supported method for moving the complete installation state to another PC or recovering from data loss. It is distinct from importing bank CSV files.

### Backup contents

A full backup must include every persistent user-owned item required to reproduce the application state, including:

- financial accounts and stored bank metadata
- all transactions and import batches
- PayPal matching/import information
- categories and subcategories
- tags and tag assignments
- classification rules and learned corrections
- budgets and budget scopes
- planned and recurring payments
- monthly closes and stored reports where applicable
- application settings relevant to behavior
- CSV import profiles and mappings
- local ML model/state if it is required to preserve learned behavior
- any other persistent domain data discovered during reconnaissance

Exclude disposable cache, temporary files, crash dumps, and ordinary logs.

### Backup format

Create one portable file, for example:

```text
FinanceTracker-Backup-YYYY-MM-DD.financebackup
```

Internally it should contain:

- a consistent SQLite backup created through a safe backup/checkpoint mechanism
- required auxiliary persistent files
- a manifest containing backup format version, app version, database schema version, creation timestamp, included components, file sizes, and checksums

Do not copy a live SQLite database naively while uncheckpointed WAL data may exist.

Treat the backup as sensitive financial data. If reliable password-based authenticated encryption can be added with a well-maintained dependency and a recovery-safe UX, support it. Do not invent custom cryptography. At minimum, show an explicit privacy warning for unencrypted backups and never include credentials.

### Restore workflow

Restoring a full backup replaces the current application state; it does not merge records in the first implementation.

Required sequence:

1. Select backup file.
2. Read and validate the manifest and checksums before touching current data.
3. Reject unsupported future backup formats with a clear message.
4. Create a safety backup of the current state.
5. Extract into a temporary location.
6. Open the restored database there and run integrity checks.
7. Apply required migrations to the temporary restored data.
8. Validate required files and schema.
9. Atomically replace the active data only after all checks succeed.
10. Restart or reload the application cleanly.

If any step fails, leave the current active data unchanged and report a useful, privacy-safe error.

### Human-readable export

Do not confuse full backup with analytical export. Existing CSV exports may remain. If a general data export already exists, extend it to include account identifiers and tags. A human-readable export is not required to be restorable and must not be presented as a replacement for full backup.

---

## 14. Diagnostics for feedback and bug reports

If the application already has diagnostics or this can be added with low risk, provide an optional `Diagnosebericht exportieren` action containing:

- app version
- schema version
- operating-system version
- migration status
- recent error codes and sanitized logs
- import type and parser version where relevant

Do not include transaction descriptions, names, amounts, full paths containing usernames, IBANs, account numbers, category content, rules, or other financial data by default.

This is secondary to the main upgrade and must not block it.

---

## 15. Implementation slices

Complete and verify one slice before starting the next. Keep commits narrowly scoped where repository workflow permits.

### Slice 0 – Reconnaissance and safety baseline

- Map current architecture and schema.
- Locate all persistent data.
- Confirm test commands.
- Add or verify a safe database-copy/test fixture workflow.
- Produce a short implementation mapping, not a broad rewrite plan.

### Slice 1 – Schema migrations and account domain

- Add accounts.
- Migrate existing data into the default account.
- Add required foreign keys and repositories/services.
- Add account CRUD/archive behavior.
- Test migration and data preservation.

### Slice 2 – Sidebar selector and account-aware queries

- Add global account context.
- Add sidebar dropdown and management entry.
- Update dashboards, transactions, reports, and relevant queries.
- Verify aggregate and single-account calculations.

### Slice 3 – Account-aware CSV import

- Add mandatory/preselected account choice.
- Make import batches and duplicate detection account-aware.
- Preserve bank and PayPal flows.
- Add cross-account duplicate tests.

### Slice 4 – Internal transfers

- Add manual link/unlink workflow.
- Exclude transfers from aggregate income/expense and budgets.
- Verify account-level balance flow.
- Add optional suggestions only after manual behavior is correct.

### Slice 5 – Tags, rules, and tag-based budgets

- Complete normalized tag relationships.
- Extend rules with idempotent tag assignment.
- Add budget tag/account scopes.
- Implement OR matching and distinct counting.
- Add drill-down and accessible progress UI.

### Slice 6 – Persistent updates and full backup/restore

- Separate persistent data from install files.
- Harden schema-version migration flow.
- Implement consistent full backup.
- Implement validated, atomic restore.
- Test in-place application upgrade with real pre-upgrade fixture data.

### Slice 7 – Regression verification and documentation

- Run all automated tests and add missing regression coverage.
- Verify existing CSV, PayPal, category, rule, dashboard, monthly-close, and budget behavior.
- Document account management, imports, transfers, backups, restores, and upgrades for users.
- Document recovery steps for failed migration or restore.

---

## 16. Required test matrix

At minimum, cover:

### Migration

- Existing database upgrades with no data loss.
- Every old transaction receives the generated default account.
- Upgrade can resume or recover safely after simulated failure.
- Upgrade across more than one schema version.

### Accounts and UI

- Aggregate view includes all active accounts.
- Single-account view excludes other accounts.
- Archived accounts remain historically valid.
- Invalid persisted selection falls back safely.

### Import

- Account is required before commit.
- Current sidebar account is preselected.
- Same CSV row can exist on two different accounts when legitimate.
- Reimport on the same account remains protected by duplicate detection.
- PayPal and existing bank formats still work.

### Transfers

- Linked outgoing/incoming pair has zero aggregate income/expense effect.
- Both sides remain visible on their individual accounts.
- Transfer does not consume a budget.
- Unlink restores normal calculation behavior.

### Budgets

- One matching tag includes the expense.
- Two matching tags on one transaction count it once.
- Wrong account excludes the transaction.
- Transfer is excluded.
- Refund behavior matches documented semantics.
- Drill-down total equals displayed consumption.
- Sidebar selection does not mutate official budget progress.

### Backup and restore

- Backup round-trip reproduces every persistent domain record.
- Backup includes accounts, tags, rules, categories, budgets, imports, settings, and ML state where applicable.
- Corrupt checksum is rejected before current data changes.
- Older backup schema migrates successfully in temporary space.
- Unsupported future format is rejected clearly.
- Failed restore leaves current data intact.
- Application upgrade preserves data without manual export/import.

---

## 17. Acceptance criteria

The upgrade is complete only when:

1. A fresh installation can create and manage at least five accounts.
2. An existing installation upgrades without losing or reclassifying existing data unexpectedly.
3. Every CSV import clearly targets one account before commit.
4. The sidebar can switch between every active account and `Gesamtübersicht`.
5. Internal transfers are not counted as income, expenses, or budget consumption in aggregate calculations.
6. Budgets can be linked to multiple tags and one/multiple/all accounts.
7. Matching multiple budget tags never duplicates the transaction amount within that budget.
8. Rules can assign tags idempotently.
9. A normal app update preserves all persistent data automatically.
10. One full backup file can restore the complete state on a clean installation.
11. Failed migrations and restores do not destroy the previous working data.
12. Relevant statuses remain understandable without distinguishing red from green.
13. Existing automated tests pass and the new regression matrix is covered appropriately.

---

## 18. Claude Code working rules

- Work against the existing codebase; do not scaffold a replacement application.
- Implement one slice at a time and verify it before proceeding.
- Prefer small migrations and narrow diffs.
- Preserve existing naming and architectural conventions.
- Do not leave two competing sources of truth for account, tag, budget, or backup data.
- Do not weaken foreign keys, duplicate protection, or migration safety merely to make tests pass.
- Use production-safe SQLite backup and migration mechanisms.
- Do not invent custom encryption.
- Do not expose sensitive financial data in logs, diagnostics, test snapshots, or error messages.
- Add concise documentation for user-visible behavior and recovery.
- If a genuinely blocking product decision remains after repository inspection, stop and ask one focused question. Otherwise choose the least destructive design consistent with this specification and document it.

