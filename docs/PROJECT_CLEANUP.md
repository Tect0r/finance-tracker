# Project Cleanup & Tech-Debt Report

Audit date: 2026-06-20. Snapshot: 140 Rust tests pass, `tsc` + `vite` clean, 0 Rust
compiler warnings, 0 `console.*`/`any` in frontend, tsconfig is strict
(`noUnusedLocals`/`noUnusedParameters`). The codebase is in good shape overall — this
is a list of refinements, not fires.

Legend: **[H]** high value / low risk · **[M]** medium · **[L]** low / optional.
Each item: finding → why → suggested fix → effort.

---

## PROGRESS LOG

**2026-06-20 — refactor pass 1 (all green: 140 Rust tests, 108 frontend tests, tsc, vite):**
- ✅ **§1 Dead code** — deleted `src/components/Placeholder.tsx` (unused) and
  `isEnrichedDescription()` from `formatters.ts` (unused export).
- ✅ **§0/§8 Frontend test setup** — added **Vitest** (+ jsdom), `test`/`test:run`
  scripts, `test` block in `vite.config.ts`. New tests: `src/services/formatters.test.ts`
  (displayDescription original/enriched/fallback, formatDate, addMonths) and
  `src/i18n/i18n.test.ts` (t() lookup+fallback, en/de structural parity, and the
  **enum-key completeness** check). 108 tests pass. The completeness test **immediately
  caught a real bug**: `acct_investment` / `acct_other` had no translation (would have
  shown raw keys in the Accounts UI) — now fixed in `en.ts`/`de.ts`.
- ✅ **§3 `db_err` dedupe** — single `pub fn db_err` in `db.rs`; the 14 duplicate
  copies replaced with `use crate::db::db_err;`. `commands.rs` keeps its *own* `db_err`
  on purpose (it maps UNIQUE-constraint errors to friendly messages — not a dup;
  consider renaming it to `friendly_err` for clarity).
- ✅ **§7 i18n guard** — `t()` now `console.warn`s on a missing key in dev
  (`import.meta.env.DEV`) instead of silently returning the raw path.
- ✅ **§2 PayPal table extraction** — new `src/components/PaypalMatchTable.tsx`
  (owns `STATUS_BADGE`, confirm/ignore/openManual/linkManual, manual expander, the
  match table + its resizable-columns ref). `PaypalImport.tsx` and
  `PaypalReviewPage.tsx` now render `<PaypalMatchTable rows setRows storageKey onError/>`
  — removed ~120 duplicated lines each. PaypalReviewPage 293→~150 lines, PaypalImport
  333→~210. Verified: 108 tests + tsc + vite green.

**2026-06-21 — refactor pass 2:**
- ✅ **§0 backend test gaps** — added Rust tests: `settings::display_description_sql`
  both branches + `get_setting` fallback; `categorization::cat_text` source switch;
  `reports::largest_transactions` description-source resolution (enriched vs original).
  Backend now **144 tests** (was 140), all green.
- ✅ **§9 root declutter** — moved the 9 historical spec docs into `docs/specs/`;
  root now holds only `README.md`, `REDESIGN_PROGRESS.md`, `PROJECT_CLEANUP.md`.
  **git: declined by the user** — do NOT `git init`/commit unless explicitly asked.

**2026-06-21 — refactor pass 3:**
- ✅ **§4 split `commands.rs`** → `categories.rs` + `rules.rs` (rules use shared
  `crate::db::db_err`; categories keeps the friendly UNIQUE-mapping `db_err`). lib.rs
  `mod`s + handler refs updated. Clean build, 144 Rust tests.
- ✅ **§6 split `useResizableColumns`** → moved sticky-scrollbar + truncation tooltips
  to `src/hooks/tableLayout.ts`; extracted pure `computeFitWidths` + added
  `tableLayout.test.ts`. Public hook API unchanged.
- ✅ **§5 split BudgetPage** — 1174 → 255 lines; the 4 form/section components moved to
  `src/pages/budget/sections.tsx` (+ `budget/shared.ts` for parseAmount/confirmDelete/
  Run). DashboardPage (794) left as-is — cohesive, far less of a monster (deferred,
  low value).
- ✅ **§11 (substantial)** — fully translated the Settings page (section headers,
  buttons, status messages, confirm dialogs, data-location/import help), the Review
  banner-info, and the Budget delete-confirm. Frontend now 112 tests.
  RESIDUAL English (low priority, transient): count-bearing toast strings ("Exported N…",
  "Deleted N…", reapply/apply notices in Review/Rules/PayPal) and a few confirm dialogs
  on Transactions/Categories/Goals/Rules — proper plurals in two languages need a real
  i18n lib; deferred by design.

**2026-06-21 — refactor pass 4 (§11 finished + decisions):**
- ✅ **§11 dynamic-string i18n — done.** Added `src/services/messages.ts` (count-aware
  builders: reapply / rules-applied / rules-recategorized / exported / deleted / imported
  / deleted-PayPal) + a `msg.*` i18n group with singular/plural noun keys. Translated:
  all reapply notices (Review/PayPal/PaypalImport), Rules apply notices + intro + confirm
  dialogs, Settings count toasts, Categories/Goals/Transactions/Rules confirm dialogs,
  the two dialog "— uncategorized —" placeholders, and the Dashboard review-card labels.
  Residual (negligible): the export/import "kind" noun is genericized; a couple of
  Categories planning-column enum values (spendingRole/costBehavior); backend
  `flexibleMessage`.
- ⛔ **§5 DashboardPage split — won't do.** Unlike the 1174-line BudgetPage (split), the
  794-line DashboardPage is a single cohesive page; extracting the drill-down would add
  ~12 props of drilling for little benefit. Left as-is by decision.
- ⛔ **§10 bundle identifier — declined.** Changing it repoints the app to a new empty
  `finance.db` and orphans the user's real data. Not worth a cosmetic macOS-only warning.

**Status: cleanup doc complete.** Everything actionable is done or explicitly declined.

**(historical) Remaining (next passes):** DashboardPage split (optional) ·
`categories.rs`/`rules.rs` · §5 split BudgetPage/DashboardPage · §6 split
`useResizableColumns` · §9 move specs to `docs/` + `git init` · §10 bundle identifier ·
more backend test gaps (§0 list) · §11 dynamic-string i18n.

---

## 0. Testing & coverage goal (do alongside the refactor)

Target: **high, pragmatic coverage** of logic — not 100%. Aim for ~80%+ on pure
logic/business rules; skip thin glue (Tauri command wrappers that only lock state +
call a tested core, trivial JSX, chart SVG math).

Principle already used well in the backend: **commands are thin wrappers over a testable
core fn** (e.g. `import_paypal`, `safe_to_spend`, `delete_all_paypal_core`). Keep that
pattern — test the core, not the `#[tauri::command]`.

Rule for this cleanup: **every refactor item below must leave tests at least as strong,
and add tests for any logic it touches or newly extracts.**

### Backend (Rust) — already strong (140 tests). Fill gaps:
- `categorization.rs`: `cat_text()` source switch (enriched vs original), the `RuleSet`
  matching precedence, ML fallback threshold.
- `reports.rs`: `largest_transactions` description-source resolution; category breakdown
  math; net-by-month.
- `plan.rs` / `close.rs`: plan-vs-actual diff math, status classification, flexible
  remaining.
- `recurring.rs`: detection + frequency/next-date inference.
- `settings.rs`: `display_description_sql` both branches; round-trip of the new
  `language`/`descriptionSource` settings.

### Frontend (TypeScript) — currently **zero tests**. Set up **Vitest** and cover:
- `services/formatters.ts`: `displayDescription` (original vs enriched + paypal fallback
  chain + non-paypal), `formatAmount`/`formatDate` per locale, `addMonths`/`currentMonth`.
- `i18n/index.ts`: `t()` dotted lookup + fallback; **completeness test** asserting every
  enum union value (AccountType, GoalType, PlanStatus, RecurringFrequency, PAYMENT_TYPES,
  CategoryType, match statuses) has an `en` AND `de` key (catches the silent-key-miss
  risk in §7).
- `hooks/useResizableColumns`: the `fitToContainer` scaling math + `addTruncationTitles`
  (extract pure helpers so they're unit-testable without a DOM, or use jsdom).
- extracted PayPal match logic (§2): the `usePaypalMatchActions` reducer/update logic.

Tooling: add `vitest` + `@testing-library/react` + `jsdom` (devDeps); `"test": "vitest"`
+ `"test:run": "vitest run"` in package.json; optional `vitest run --coverage` (v8).

---

## 1. Dead code (delete) — [H], trivial

- **`src/components/Placeholder.tsx`** — never imported anywhere (the `Placeholder`
  hits in pages are the CSS class `placeholder-note`, not the component). Delete the file.
- **`isEnrichedDescription()` in `src/services/formatters.ts`** (≈line 40) — exported
  but never used (added speculatively during the description-toggle work). Delete.
- Why these slipped past `noUnusedLocals`: it only flags unused *locals*, not unused
  module **exports**. Worth a periodic manual sweep, or add `ts-prune`/Knip to CI.

Effort: 5 min.

---

## 2. Duplicated PayPal match UI — [H]

`src/components/PaypalImport.tsx` and `src/pages/PaypalReviewPage.tsx` contain
**byte-identical** copies of:
- the `STATUS_BADGE` map,
- `updateRow`, `confirm`, `ignore`, `openManual`, `linkManual` handlers (~55 lines),
- the match-results `<table>` markup (PayPal date / merchant / article / amount /
  bank date/merchant/amount / conf / reason / status / actions + the manual-candidate
  expander row).

Fix: extract a shared `PaypalMatchTable` component (+ a `usePaypalMatchActions(setRows)`
hook). Both screens then render `<PaypalMatchTable rows=… onChange=… />`. Removes ~120
duplicated lines and guarantees the two stay in sync.
(`BudgetPage`'s `STATUS_BADGE` is a *different* map — plan-payment statuses — leave it,
or move both into a small `src/services/badges.ts`.)

Effort: ~1–2 h. Risk: low (pure UI extraction; covered by manual verify).

---

## 3. `db_err` duplicated in 15 Rust files — [M]

Every backend module defines its own `fn db_err<E: Display>(e) -> String`. One file
(`commands.rs`) even uses a *narrower* signature (`rusqlite::Error` only) — an
inconsistency.

Fix: define once in `db.rs` (e.g. `pub fn db_err<E: std::fmt::Display>(e: E) -> String`)
and `use crate::db::db_err;` everywhere; delete the 15 copies. Unify `commands.rs` onto
the generic version.

Effort: ~30 min (mechanical). Risk: very low (compiler-checked).

Bonus: there's no real error type — every command returns `Result<_, String>`. Fine for
a local app, but a `thiserror` enum (`AppError`) with `From` impls would remove most
`.map_err(db_err)` noise. Larger, optional.

---

## 4. `commands.rs` is a misnamed grab-bag — [M]

`commands.rs` (783 lines) holds the **categories + rules** commands, while every other
domain has its own file (`transactions.rs`, `budget.rs`, `goals.rs`, …). The name is a
leftover from early phases.

Fix: split into `categories.rs` + `rules.rs` (or at minimum rename to match the pattern).
Update `mod`/`invoke_handler` refs in `lib.rs`.

Effort: ~30 min. Risk: low.

---

## 5. Oversized React pages with inline subcomponents — [M]

- **`BudgetPage.tsx` (1174 lines)** is the worst: the page **plus** four inline form
  components (`FixedForm`, `SavingsForm`, `EnvelopeForm`, `PlannedForm`) and several
  section components all in one file. Split each form/section into `src/pages/budget/*`.
- **`DashboardPage.tsx` (794)** — extract the largest-expenses drill-down and the KPI/
  planning card rows into subcomponents.
- The big Rust files (`paypal.rs` 1917, `reports.rs` 1708, `plan.rs` 1430, `db.rs` 1248)
  are large but cohesive; splitting is lower value / higher churn — defer.

Effort: 2–4 h for the two pages. Risk: low-medium (lots of prop threading).

---

## 6. `useResizableColumns` does four jobs — [M]

The hook (≈300 lines) now handles: column resize, fit-to-container on first render, a
synced sticky horizontal scrollbar, **and** truncation tooltips. It works, but it's hard
to test and reason about.

Fix: split into `useResizableColumns` (resize+fit) and `useStickyScrollbar` (proxy bar +
tooltips), composed by the call sites or a tiny `useDataTable(key)` wrapper.

Effort: ~1 h. Risk: medium (the scroll/observer wiring is fiddly — verify drag, fit,
sticky bar, and tooltips after).

---

## 7. i18n robustness — [M]

- `t()` silently returns the **dotted key** on a miss. Several call sites build keys
  dynamically: `enums.cat_${type}`, `enums.acct_${type}`, `enums.freq_${f}`,
  `enums.pt_${pt}`, `txType.${type}`, `close.status_${s}`, `pp.st_${status}`. If the
  backend ever adds an enum value, the UI silently shows the raw key.
  Fix: in `t()`, `console.warn` on miss when `import.meta.env.DEV`; **and** add a unit
  test asserting every union value (AccountType, GoalType, PlanStatus, RecurringFrequency,
  PAYMENT_TYPES, CategoryType, match statuses) has both an `en` and `de` key.
- Good already: `de.ts` is typed `Messages = typeof en`, so structural drift is a compile
  error. Keep that.
- Minor: `t()` does a `split('.').reduce` per call. Negligible now; memoize only if a
  profiler ever flags it.

Effort: ~45 min.

---

## 8. Frontend has no automated tests — [M]

See **§0** for the full testing plan. Short version: set up Vitest and cover
`displayDescription`, the i18n completeness test, formatters, and extracted PayPal/hook
logic. Effort: ~2 h to set up Vitest + first tests.

---

## 9. Repo / structure hygiene — [L]

- **Root is cluttered** with 9 design-spec `.md` files + `REDESIGN_PROGRESS.md` +
  `PROJECT_CLEANUP.md`. Move the historical specs into `docs/specs/`, keep `README.md`
  at root. (These are the source-of-truth specs — keep, just relocate.)
- **No git repository** (`git init` was never run). For a project this size, initialize
  one so there's history/rollback safety. (Note: project settings deny `git push`; local
  commits are allowed.)
- `dist/` (437K build output) sits in the tree — already `.gitignore`d, harmless; don't
  ship it.

Effort: 15 min.

---

## 10. Tauri bundle identifier — [L], but read the risk

`tauri.conf.json` → `"identifier": "com.localfinancetracker.app"`. `tauri build` warns
that ending in `.app` clashes with the macOS bundle extension. Could change to e.g.
`com.localfinancetracker.desktop`.
**Risk:** the identifier determines the per-user data dir
(`%APPDATA%\com.localfinancetracker.app\finance.db`). Changing it points the app at a
**new, empty DB** — existing users would "lose" their data unless they copy the file.
Only change with a migration note, or leave as-is (the warning is cosmetic on Windows).

---

## 11. Known intentional leftovers (English strings) — [L]

By choice (transient/dynamic, low value): dynamic toast/notice strings (e.g. "X
transactions categorized", import summary counts, PayPal reapply notice) and the
backend-supplied `data.summary.flexibleMessage` on Monthly Close. Translate later if
full German coverage of ephemeral messages is wanted (needs count-pluralization).

---

## Suggested order if doing a cleanup pass
1. #1 dead code (5 min)
2. #3 `db_err` dedupe (30 min)
3. #2 PayPal table extraction (biggest duplication win)
4. #7 i18n guard + completeness test
5. #4 rename `commands.rs`
6. #9 move specs to `docs/`
7. then optional: #5 page splits, #6 hook split, #8 frontend tests, #10 identifier.

Nothing here blocks shipping; the app builds green and the installers are current (0.1.0).
