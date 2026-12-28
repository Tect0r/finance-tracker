# Finance Tracker UI/UX Redesign Spec

## Goal

Redesign the local finance tracker UI so it is easier to understand, easier to navigate, and usable for the main user as well as possible future users.

Do not remove existing functionality. Features may be moved, grouped, renamed, or visually reorganized, but they must remain accessible.

The current dark teal color scheme should mostly stay. Small changes for readability, contrast, spacing, and hierarchy are allowed.

---

## 1. Core decisions

### 1.1 Language support

Add a language setting in Settings:

```text
Language
- English
- Deutsch
```

Default can stay English.

Use a simple frontend i18n dictionary first. Do not over-engineer.

Suggested structure:

```text
src/i18n/en.ts
src/i18n/de.ts
src/i18n/index.ts
```

Translate visible UI labels, navigation items, buttons, helper texts, warnings, tutorial text, and empty states.

Important:

```text
Internal IDs stay English.
Stored category IDs stay English.
Only displayed labels change.
```

Example:

```text
category id: groceries
English label: Groceries
German label: Lebensmittel
```

---

## 2. Navigation redesign

The current sidebar has too many ungrouped top-level items.

Replace it with grouped navigation sections.

Recommended sidebar:

```text
Overview
- Dashboard
- Reports
- Monthly Close

Planning
- Budget
- Upcoming & Recurring
- Accounts
- Goals

Transactions
- Transactions
- Review
- Import
- PayPal Matching

Configuration
- Categories
- Rules
- Settings
- Help
```

Rename display labels:

```text
Close -> Monthly Close
Upcoming -> Upcoming & Recurring
Imports -> Import
PayPal Review -> PayPal Matching
```

Routes can stay unchanged internally. Only the displayed labels need to change if changing routes would be risky.

Groups may be collapsible. Active item should be clearer with stronger background, brighter text, and a small left accent border.

---

## 3. Global layout rules

Every page should use the same page header pattern:

```text
Page title
Short description
Primary actions on the top right
Optional filters below
```

Use consistent layout components:

```text
PageHeader
Card
DataTable
EmptyState
Toolbar
SectionHeader
StatusBadge
```

Avoid overly stretched content. Use a centered max width around:

```text
1440px to 1600px
```

Allow full width only for large tables when necessary.

Tables should have:

```text
sticky header
consistent row height
clear hover state
right-aligned amounts
tabular numbers for currency
truncated long text with tooltip
clear row click behavior
```

Every empty page/section should show:

```text
short explanation
primary action button
optional Help link
```

---

## 4. Help page

Add a new page:

```text
Help
```

Place it under Configuration.

Purpose:

```text
explain how to use the app
explain bank CSV import
explain PayPal CSV enrichment
explain review workflow
explain categories and rules
explain budgeting and monthly close
explain backup/restore
```

### PayPal CSV tutorial

Add this tutorial in German and English through the i18n system.

German text:

```text
PayPal CSV richtig exportieren

Damit PayPal-Zahlungen sauber mit den Bankumsätzen abgeglichen werden können, muss der PayPal-Export als guthabenrelevanter Aktivitätsbericht heruntergeladen werden.

Vorgehen in PayPal:
1. Öffne PayPal.
2. Gehe zu „Aktivitäten“.
3. Klicke auf den Download-Button.
4. Wähle „Benutzerdefiniert“.
5. Wähle „Aktivitäten“.
6. Wähle „Aktivitätsbericht“.
7. Setze „Transaktionstyp“ auf „Guthaben-relevant“.
8. Wähle als Startdatum 7 Tage vor dem eigentlichen Startdatum.
9. Wähle als Enddatum das gewünschte Enddatum.
10. Setze das Format auf „CSV“.
11. Lade die Datei herunter und importiere sie im Programm über „Import PayPal CSV“.

Warum 7 Tage früher?

PayPal-Zahlungen werden im Bankkonto oft einige Tage später gebucht. Eine Zahlung Ende Dezember kann zum Beispiel erst Anfang Januar im Bankkonto erscheinen. Durch die 7 zusätzlichen Tage kann das Programm solche Zahlungen trotzdem richtig zuordnen.

Wichtig:

Die Bankumsätze bleiben die Grundlage. Die PayPal-Datei wird nur genutzt, um unklare PayPal-Buchungen aus dem Bankkonto mit besseren Namen und Details anzureichern.
```

---

## 5. Dashboard redesign

The Dashboard is already one of the better pages, but it should be clearer and more structured.

Keep:

```text
month/year controls
import statement button
income
expenses
balance / left over
savings rate
needs review
fixed costs
variable spending
money to live on
income vs expenses chart
expense breakdown
largest expenses
savings rate trend
category spending trend
recurring payments
unusual spending
```

Recommended layout:

```text
Top:
- Month/Year controls
- Import statement button

KPI row:
- Income
- Expenses
- Balance / left over
- Savings rate
- Needs review

Planning row:
- Fixed costs
- Variable spending
- Money to live on
- Upcoming irregular payments / next month warning

Charts:
- Income vs Expenses
- Expense Breakdown

Analysis:
- Largest Expenses
- Category Spending Trend

Lower cards:
- Recurring Payments
- Unusual Spending
- Savings Rate Trend
```

Add a compact Dashboard card for upcoming irregular payments:

```text
next month total
next 3 months total
top 3 upcoming payments
```

---

## 6. Import page redesign

Current Import page is sparse and uneven.

Use two equal cards on desktop:

```text
Import Bank CSV
Import PayPal CSV for Enrichment
```

### Bank card

```text
Import Bank CSV
Upload one or more bank statement CSV files. Bank transactions are the source of truth.

[Select bank CSV]
```

### PayPal card

```text
Import PayPal CSV for Enrichment
Use a Guthaben-relevant PayPal activity report to improve PayPal transaction descriptions.

[Select PayPal CSV]
[How to export PayPal CSV]
```

Add a simple stepper after file selection:

Bank:

```text
1. Select file
2. Preview columns
3. Import
4. Review results
```

PayPal:

```text
1. Select PayPal CSV
2. Validate export type
3. Match to bank transactions
4. Review matches
```

---

## 7. PayPal Matching page redesign

Rename:

```text
PayPal Review -> PayPal Matching
```

Add summary cards at the top:

```text
Matched
Needs confirmation
Unmatched
Ignored / outside bank scope
```

Add filters:

```text
All
Matched
Needs confirmation
Ambiguous
Unmatched
Ignored
```

Add search:

```text
merchant / article / bank reference
```

Recommended table columns:

```text
PayPal date
PayPal merchant
Article / note
Amount
Bank date
Bank merchant
Bank amount
Confidence
Status
Actions
```

Move long reason text into a tooltip, expandable row, or Details button.

For unmatched rows:

```text
Find bank transaction
Ignore
```

For matched rows:

```text
Details
Ignore
```

Avoid showing too many primary-looking row buttons.

---

## 8. Transactions page redesign

Keep the current filters, but group them into a clearer toolbar:

```text
Search
Year
Month
Category
Type
Account
Status filters
Reset
```

Status filters:

```text
Only uncategorized
Needs review
Show ignored
PayPal enriched
```

Improve transaction description display:

```text
main line: enriched/display description
badges: PayPal, Manual, Rule, ML, Review
secondary line: original bank description if different
```

Clicking a row should open a side panel or detail view with:

```text
original bank description
enriched PayPal description
category
rule source
match confidence
notes
edit actions
```

---

## 9. Review page redesign

When there is nothing to review, show a useful empty state:

```text
Nothing to review.
All imported transactions currently have a confident category.

[Import transactions]
[View transactions]
[Reapply rules]
```

When there are review items, table columns should include:

```text
date
description
suggested category
confidence
reason/source
actions
```

Actions:

```text
Confirm
Change category
Create rule
Ignore
```

---

## 10. Rules page redesign

Add top summary:

```text
Active rules
Learned rules
Static rules
Disabled rules
```

Add filters:

```text
source: all/static/learned/manual
status: active/disabled
category
search pattern
```

Keep table columns:

```text
Match type
Pattern
Target category
Source
Priority
Confidence
Status
Actions
```

Move long notes into expandable row/details.

Default sort:

```text
created_at descending
newest first
```

New rules must appear at the top.

---

## 11. Categories page redesign

Make the category hierarchy clearer.

Parent categories should look like group headers.

Example:

```text
Food & Groceries    GROUP
  Groceries
  Eating Out
  Delivery
```

Keep actions:

```text
Create category
Customize quick picks
Show archived
Edit
Archive
Delete
```

Allow creating parent categories:

```text
parent_id = null
```

Max category depth:

```text
2 levels
```

The edit/create category form should make clear whether the category is a parent category or subcategory.

---

## 12. Budget page redesign

The Budget page has the right concept, but too much vertical stacking.

### Top planning card

Use a two-column layout.

Left:

```text
expected income input
budget calculation
expected income
fixed commitments
planned savings
planned irregular payments
flexible money
flexible envelopes
unassigned flexible
```

Right:

```text
planned allocation pie chart
legend
amount + percentage labels
```

The pie chart should stay next to the breakdown on desktop, not below it. On small screens it can stack.

### Budget sections

Keep:

```text
Fixed commitments
Planned savings
Planned irregular payments
Flexible envelopes
```

Each section should have:

```text
section title
short explanation
total on top right
add button
table/list
```

Improve empty states:

```text
No savings planned yet.
[Add savings allocation]
```

```text
No planned irregular payments due this month.
[Add planned payment]
```

---

## 13. Upcoming & Recurring page redesign

Rename display label:

```text
Upcoming -> Upcoming & Recurring
```

Use tabs or clearly separated cards:

```text
Detected recurring candidates
Confirmed recurring payments
Upcoming planned payments
```

Add better empty states:

```text
No confirmed recurring payments yet.
Confirm a detected candidate to track it here.
```

```text
No upcoming planned payments generated yet.
Confirm recurring payments or create planned irregular payments.
```

Top-right actions:

```text
Detect again
Generate upcoming
Add planned payment
```

---

## 14. Accounts page redesign

The Accounts page currently looks unfinished.

Split into two cards:

### Safe to Spend

Show:

```text
current total balance
upcoming obligations
money until next income
status
next income date
```

### Accounts

Show account list and manual balances.

Use a proper form or modal instead of cramped inline fields.

Fields:

```text
Name
Type
Current balance
Include in safe-to-spend
Add account
```

---

## 15. Goals page redesign

Current Goals page is too empty.

Empty state:

```text
No financial goals yet.
Track an emergency fund, savings target, debt payoff, or planned purchase.

[New goal]
```

Optional goal templates:

```text
Emergency fund
Vacation
Large purchase
Debt repayment
Custom goal
```

---

## 16. Reports page redesign

Reports should be for deeper monthly analysis. Dashboard should be quick overview.

Keep:

```text
monthly overview
category breakdown
top merchants/descriptions
recurring payments
net balance over months
```

Use clearer section titles:

```text
Monthly Summary
Spending by Category
Top Merchants
Recurring Payments
Balance Trend
```

Reduce duplicate feeling compared to Dashboard by making Reports more detailed and Dashboard more summary-focused.

---

## 17. Monthly Close redesign

Monthly Close is useful but long and dense.

Add top status card:

```text
month status
review status
plan-vs-actual result
close button
```

Example:

```text
June 2026 is ready to close.
All transactions reviewed.
Flexible spending stayed within plan.
```

Use collapsible sections:

```text
Fixed commitments
Savings
Flexible envelopes
Planned irregular payments
Unplanned / not assigned
Notes / lessons
Next-month actions
```

Default open:

```text
Summary
Flexible envelopes
Unplanned / not assigned
```

Keep the plan-vs-actual tables. Improve:

```text
amount alignment
status colors
progress bars
compact spacing
```

---

## 18. Settings redesign

Group Settings into sections:

```text
Preferences
Language & display
Smart categorization
Data location
Backup & export
Import / restore
Danger zone
```

Add language selection:

```text
Language: English / Deutsch
```

Keep Danger Zone visually separated and require confirmation for destructive actions.

---

## 19. Color and visual suggestions

Keep the current dark teal identity.

Suggested tokens:

```text
page background: #071f25
sidebar background: #0c343d
card background: #134f5c
card elevated: #174f5b
border: rgba(159, 197, 232, 0.18)
text primary: #e5f4f7
text secondary: #a9c7cf
accent: #9fc5e8
success: #8fd19e
warning: #f0c674
danger: #ef8f8f
```

Do not make normal expenses visually too aggressive. Use red mainly for negative outcomes, warnings, and destructive actions.

Use tabular numbers for euro amounts.

---

## 20. Implementation phases

### Phase 1: Layout foundation

```text
create shared layout components
standardize page headers
standardize card styling
standardize table styling
standardize empty states
```

### Phase 2: Navigation

```text
group sidebar sections
rename display labels
keep routes where possible
add Help page
```

### Phase 3: i18n

```text
add language setting
add English/German dictionaries
translate navigation and major UI text
keep internal IDs unchanged
```

### Phase 4: Page redesigns

Implement page by page:

```text
Dashboard
Import
PayPal Matching
Transactions
Review
Budget
Upcoming & Recurring
Accounts
Goals
Reports
Monthly Close
Categories
Rules
Settings
```

### Phase 5: Polish

```text
responsive behavior
tooltips
empty states
hover states
contrast checks
table truncation
side panels / details
```

---

## 21. Acceptance criteria

The redesign is complete when:

```text
Sidebar is grouped into Overview, Planning, Transactions, Configuration.
No existing feature has been removed.
All current pages remain reachable.
The app has a Help page.
The app has a language setting for English and German.
Internal IDs remain stable and English.
Dashboard is clearer and less cluttered.
Import page has clear separate bank and PayPal cards.
PayPal Matching page has summary cards and better filtering.
Transactions page shows enriched PayPal data without losing original bank text.
Review page has useful empty state and clear actions.
Rules and Categories pages have clearer hierarchy and filtering.
Budget page keeps the pie chart next to the breakdown.
Upcoming & Recurring page feels complete and has better empty states.
Accounts and Goals pages no longer feel unfinished.
Monthly Close uses clearer status and collapsible sections.
Settings are grouped and include language selection.
Dark teal color scheme remains recognizable.
```

---

## 22. Claude Code instruction

Redesign the app UI/UX according to this spec.

Do not remove functionality.

Prefer moving and grouping existing features over deleting them.

Keep the current dark teal identity, but improve layout, hierarchy, spacing, readability, and onboarding.

Add i18n support with English and German UI language switching.

Add a Help page with tutorials, especially the PayPal CSV export workflow.

Use the bank CSV as the source of truth and keep the PayPal workflow language consistent with the existing PayPal enrichment logic.
