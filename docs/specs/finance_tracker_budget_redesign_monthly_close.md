# Budget Tool Redesign & Monthly Close Upgrade

## Purpose

This document updates the finance tracker budget system and the existing Monthly Close page.

The current budget tool requires the user to enter a budget value for every subcategory. This is too granular and creates unnecessary friction.

The new design should use a top-down monthly plan:

```text
Expected Income
- Fixed Commitments
- Planned Savings
= Flexible Money / Free To Use

Flexible Money
- Flexible Envelopes / Subgoals
- Buffer
```

The existing Monthly Close page should be redesigned. Do not create a new Reports page.

Monthly Close should no longer show only over-budget items. It should show all planned budget items and compare planned vs actual spending for the selected month.

---

# 1. Core Design Change

## Old Model

The old model is too category-driven:

```text
Groceries: 300 €
Eating Out: 120 €
Gaming: 50 €
Shopping: 100 €
Transport: 80 €
...
```

Problem:

The user must maintain many category budgets, even though not every category needs direct planning.

## New Model

Use a planning-first structure:

```text
Expected Income
Fixed Commitments
Planned Savings
Flexible Money
Flexible Envelopes
Buffer
```

Example:

```text
Expected Income:      2,100 €

Fixed Commitments:     -920 €
Planned Savings:       -250 €

Flexible Money:         930 €

Flexible Envelopes:
- Groceries:            300 €
- Eating Out:           120 €
- Shopping:             150 €
- Leisure:              100 €
- Buffer:               260 €
```

Important distinction:

```text
Categories are for analysis.
Budget plan items are for planning.
```

A flexible envelope may be linked to one category, multiple categories, or a broader spending area.

---

# 2. Budget Page Redesign

The Budget page is where the user plans the month.

The Monthly Close page is where the user reviews the month.

The Budget page should contain:

```text
1. Month Selector
2. Expected Income
3. Fixed Commitments
4. Planned Savings
5. Flexible Money Calculation
6. Flexible Envelopes / Subgoals
7. Buffer
8. Validation Warnings
```

---

# 3. Expected Income

The user enters expected income for the selected month.

Fields:

```text
expected_income
notes
```

MVP behavior:

```text
One expected income amount per month is enough.
```

Example:

```text
Expected Income: 2,100 €
```

---

# 4. Fixed Commitments

Fixed commitments are predictable obligations that should be subtracted before flexible spending is planned.

Examples:

```text
Rent
Electricity
Gas
Internet
Phone
Insurance
Subscriptions
Debt payments
```

Fixed commitments are not flexible envelopes. They are planned obligations.

## Fixed Commitment Fields

Each fixed commitment should have:

```text
id
monthly_plan_id
name
linked_category_id
planned_amount
due_day
frequency
is_active
notes
created_at
updated_at
```

Allowed frequencies:

```text
monthly
quarterly
yearly
irregular
```

MVP can focus on monthly.

Example:

```text
Rent | 650 € | due day 1 | monthly
Electricity | 70 € | due day 5 | monthly
Internet | 35 € | due day 15 | monthly
Phone | 25 € | due day 20 | monthly
```

Fixed commitments should:

```text
reduce flexible money
appear in Monthly Close
be compared against actual transactions
be copyable to next month
```

They should not be treated as ordinary flexible category budgets.

---

# 5. Planned Savings

Savings should be planned before flexible spending.

The app should not treat savings as "whatever is left".

Examples:

```text
Emergency Fund
Investments
Short-Term Savings
Debt Repayment
```

## Savings Allocation Fields

Each savings allocation should have:

```text
id
monthly_plan_id
name
linked_goal_id
linked_category_id
planned_amount
created_at
updated_at
```

Example:

```text
Emergency Fund | 150 €
Investments | 100 €
```

Planned savings should:

```text
reduce flexible money
appear in Monthly Close
be compared against actual savings/investment transactions
optionally link to financial goals
```

Savings and investment transfers should not count as normal spending if they are internal transfers between own accounts.

They should appear in the planning view as goal progress.

---

# 6. Flexible Money / Free To Use

Formula:

```text
flexible_money = expected_income - fixed_commitments_total - planned_savings_total
```

Example:

```text
Expected Income:       2,100 €
Fixed Commitments:      -920 €
Planned Savings:        -250 €

Flexible Money:          930 €
```

If flexible money is negative, show:

```text
Your fixed commitments and planned savings exceed your expected income.
```

If flexible envelopes exceed flexible money, show:

```text
Your flexible envelopes exceed your available flexible money by X €.
```

---

# 7. Flexible Envelopes / Subgoals

Flexible envelopes are user-defined spending targets inside the flexible money amount.

They replace the idea of requiring a budget for every subcategory.

Examples:

```text
Groceries
Eating Out
Shopping
Leisure
Transport
Buffer
```

These are soft targets, not hard restrictions.

## Flexible Envelope Fields

Each flexible envelope should have:

```text
id
monthly_plan_id
name
planned_amount
linked_category_ids
sort_order
is_buffer
notes
created_at
updated_at
```

Important:

```text
linked_category_ids can contain one or more category IDs.
```

Example:

```text
Envelope: Groceries
Linked categories:
- groceries
- coffee_snacks
```

Example:

```text
Envelope: Lifestyle
Linked categories:
- eating_out
- gaming
- events
- hobbies
```

Flexible envelopes should:

```text
use actual transactions from linked categories
show planned vs actual in Monthly Close
allow overspending in one envelope as long as total flexible spending remains okay
support a Buffer envelope
```

Do not create one envelope automatically for every category.

The user should decide which envelopes matter.

---

# 8. Buffer

The Buffer is a flexible envelope with:

```text
is_buffer = true
```

Purpose:

```text
absorb small deviations
avoid overreacting to one category exceeding its target
make the monthly plan realistic
```

Example:

```text
Flexible Money: 930 €
Groceries: 300 €
Eating Out: 120 €
Shopping: 150 €
Leisure: 100 €
Buffer: 260 €
```

If Eating Out is 48 € over plan, the month may still be okay if the Buffer or other envelopes compensate.

---

# 9. Database Design

## monthly_plans

```sql
CREATE TABLE IF NOT EXISTS monthly_plans (
    id TEXT PRIMARY KEY,
    year INTEGER NOT NULL,
    month INTEGER NOT NULL,
    expected_income REAL NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(year, month)
);
```

## fixed_commitments

```sql
CREATE TABLE IF NOT EXISTS fixed_commitments (
    id TEXT PRIMARY KEY,
    monthly_plan_id TEXT NOT NULL,
    name TEXT NOT NULL,
    linked_category_id TEXT,
    planned_amount REAL NOT NULL,
    due_day INTEGER,
    frequency TEXT NOT NULL DEFAULT 'monthly',
    is_active INTEGER NOT NULL DEFAULT 1,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

## savings_allocations

```sql
CREATE TABLE IF NOT EXISTS savings_allocations (
    id TEXT PRIMARY KEY,
    monthly_plan_id TEXT NOT NULL,
    name TEXT NOT NULL,
    linked_goal_id TEXT,
    linked_category_id TEXT,
    planned_amount REAL NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

## flexible_envelopes

Because an envelope may link to multiple categories, use two tables.

```sql
CREATE TABLE IF NOT EXISTS flexible_envelopes (
    id TEXT PRIMARY KEY,
    monthly_plan_id TEXT NOT NULL,
    name TEXT NOT NULL,
    planned_amount REAL NOT NULL,
    sort_order INTEGER NOT NULL DEFAULT 0,
    is_buffer INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

```sql
CREATE TABLE IF NOT EXISTS flexible_envelope_categories (
    id TEXT PRIMARY KEY,
    flexible_envelope_id TEXT NOT NULL,
    category_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    UNIQUE(flexible_envelope_id, category_id)
);
```

---

# 10. Monthly Close Redesign

## Page Name

Use the existing page:

```text
Monthly Close
```

Do not create a new Reports page.

## Purpose

Monthly Close should answer:

```text
What was planned?
What actually happened?
How much was used from each budget item?
Where did I go over?
Where did I stay under?
Was the month still okay overall?
What should be adjusted next month?
```

It should not only show over-budget items.

## Layout

The page should contain:

```text
1. Month Selector
2. Month Summary
3. Fixed Commitments: Planned vs Actual
4. Savings: Planned vs Actual
5. Flexible Envelopes: Planned vs Actual
6. Budget Usage Chart
7. Review Warnings
8. Notes / Lessons
9. Optional Next Month Adjustments
```

---

# 11. Month Summary

Show:

```text
Expected Income
Actual Income
Income Difference

Planned Fixed Commitments
Actual Fixed Commitments
Fixed Difference

Planned Savings
Actual Savings
Savings Difference

Flexible Money Planned
Flexible Spending Actual
Flexible Remaining

Total Planned
Total Actual
Month Result
```

Example:

```text
Expected Income:        2,100 €
Actual Income:          2,080 €
Difference:               -20 €

Planned Fixed:            920 €
Actual Fixed:             935 €
Difference:               -15 €

Planned Savings:          250 €
Actual Savings:           250 €
Difference:                 0 €

Flexible Planned:         930 €
Flexible Spent:           870 €
Flexible Remaining:        60 €
```

Important:

The summary should make clear whether the whole month was okay, not just whether individual envelopes were exceeded.

Example message:

```text
Eating Out exceeded its target, but total flexible spending stayed within plan.
```

Do not overemphasize isolated over-budget envelopes.

---

# 12. Fixed Commitments: Planned vs Actual

Show all fixed commitments, not only over-budget ones.

Table columns:

```text
Name
Planned
Actual
Difference
Usage %
Status
Linked Category
```

Example:

```text
Rent          planned 650 € | actual 650 € | 0 €    | 100 % | ok
Electricity   planned 70 €  | actual 82 €  | -12 €  | 117 % | over
Internet      planned 35 €  | actual 35 €  | 0 €    | 100 % | ok
Phone         planned 25 €  | actual 25 €  | 0 €    | 100 % | ok
```

MVP actual calculation:

```text
actual_amount = sum(expense transactions in linked_category_id for selected month)
```

Later improvement:

```text
match by merchant / recurring payment / due day
```

Optional later suggestion:

```text
Adjust planned Electricity from 70 € to 82 € next month?
```

---

# 13. Savings: Planned vs Actual

Show all planned savings allocations.

Table columns:

```text
Name
Planned
Actual
Difference
Usage %
Status
Linked Goal
```

Example:

```text
Emergency Fund   planned 150 € | actual 150 € | 0 €   | 100 % | done
Investments      planned 100 € | actual 50 €  | -50 € | 50 %  | under
```

MVP actual calculation:

```text
actual_amount = sum(transactions in linked savings/investment category for selected month)
```

Important:

Savings transfers should not be counted as normal expenses, but they should count against planned savings allocations.

---

# 14. Flexible Envelopes: Planned vs Actual

Show every flexible envelope.

Table columns:

```text
Name
Planned
Spent
Remaining / Over
Usage %
Status
Linked Categories
```

Example:

```text
Groceries    planned 300 € | spent 284 € | remaining 16 €  | 95 %  | ok
Eating Out   planned 120 € | spent 168 € | over 48 €       | 140 % | over
Shopping     planned 150 € | spent 90 €  | remaining 60 €  | 60 %  | ok
Leisure      planned 100 € | spent 75 €  | remaining 25 €  | 75 %  | ok
Buffer       planned 260 € | spent 0 €   | remaining 260 € | 0 %   | ok
```

Do not filter to only over-budget rows.

The point is to show how much of every budget was used.

## Calculation

For each envelope:

```text
spent = sum(abs(transaction.amount))
where transaction.category_id is linked to envelope
and transaction.date is inside selected month
and transaction.counts_as_expense = true
and transaction.needs_review = false
```

Then:

```text
remaining = planned_amount - spent
usage_percent = spent / planned_amount * 100
```

If planned amount is zero:

```text
usage_percent = null
```

Status:

```text
spent <= planned_amount -> ok
spent > planned_amount -> over
```

## Flexible Total

Show total flexible plan and total flexible actual.

```text
Flexible Planned: 930 €
Flexible Spent:   870 €
Flexible Left:     60 €
```

If one envelope is over but flexible total is still within plan, show neutral message:

```text
Some envelopes exceeded their targets, but total flexible spending stayed within plan.
```

If flexible total is over:

```text
Flexible spending exceeded the plan by 42 €.
```

---

# 15. Budget Usage Chart

Use a horizontal bar chart.

The chart should compare:

```text
Planned vs Actual
```

For each flexible envelope.

Recommended:

```text
x-axis: amount
y-axis: envelope name
series:
- planned
- actual/spent
```

Reason:

Horizontal bars are easier to read for category/envelope comparisons than pie charts.

Do not use a pie chart for this.

Chart scope:

```text
If there are 8 or fewer envelopes, show all envelopes.
If there are more than 8, show top 8 by planned amount or actual spent.
The table still shows all envelopes.
```

The table is the source of truth.

The graph is a quick visual overview.

Chart data example:

```json
[
  { "name": "Groceries", "planned": 300, "actual": 284 },
  { "name": "Eating Out", "planned": 120, "actual": 168 },
  { "name": "Shopping", "planned": 150, "actual": 90 },
  { "name": "Leisure", "planned": 100, "actual": 75 },
  { "name": "Buffer", "planned": 260, "actual": 0 }
]
```

---

# 16. Review Warnings

Monthly Close must show data quality warnings.

Examples:

```text
12 transactions still need review.
Unreviewed amount: 286.42 €
Monthly close may be inaccurate.
```

Show this near the top, not hidden at the bottom.

If review count is zero:

```text
All transactions for this month are reviewed.
```

---

# 17. Notes / Lessons

Monthly Close should allow the user to write short notes.

Field:

```text
monthly_close_notes
```

Prompt examples:

```text
What was different this month?
What should be adjusted next month?
Which envelope needs a new planned amount?
```

Do not make this complex.

---

# 18. Optional Next Month Adjustments

Later feature.

The page may suggest changes:

```text
Electricity was 12 € above plan. Adjust next month?
Eating Out exceeded target by 48 €. Keep or change target?
Shopping was 60 € under plan.
```

Actions:

```text
Apply to next month
Ignore
```

This should not be part of the MVP if the base redesign is not stable.

---

# 19. Status and Visual Rules

Use these status values:

```text
ok
over
under
not_planned
needs_review
```

Meaning:

```text
ok = actual is within planned amount
over = actual is above planned amount
under = actual is below planned savings target
not_planned = actual spending exists without linked budget/envelope
needs_review = calculation may be incomplete due to unreviewed transactions
```

Use existing dark theme tokens.

Do not make the page visually aggressive.

Suggested semantic use:

```text
ok: success color
over: warning or danger depending severity
under: warning for savings, neutral for expenses
needs_review: warning
```

Important:

An over-budget envelope should not automatically mean the month failed.

The summary must show total flexible result.

---

# 20. Unplanned Spending

Some transactions may not match any fixed commitment, savings allocation, or flexible envelope.

Show section:

```text
Unplanned / Not Assigned To Budget
```

Columns:

```text
Category
Amount
Transaction Count
```

Example:

```text
Pharmacy: 24 €
Electronics: 89 €
```

This should not be hidden.

It helps the user decide whether to create a new envelope or link the category to an existing one.

---

# 21. Migration From Old Category Budgets

If the app already has category budgets, do not throw them away.

Migration approach:

```text
Create flexible envelopes from existing category budgets.
Each old category budget becomes one flexible envelope linked to that category.
Then the user can merge/delete/adjust envelopes later.
```

Example:

Old:

```text
groceries budget 300 €
eating_out budget 120 €
shopping budget 150 €
```

New:

```text
Envelope Groceries -> linked category groceries -> 300 €
Envelope Eating Out -> linked category eating_out -> 120 €
Envelope Shopping -> linked category shopping -> 150 €
```

Acceptance criteria:

```text
Existing budget values are preserved.
User can edit the new envelope structure.
No budget data is silently lost.
```

---

# 22. Implementation Order

Build this in small steps.

## Step 1: Add Monthly Plan Model

Implement:

```text
monthly_plans
expected_income
selected month support
```

Acceptance criteria:

```text
User can create/edit expected income for a month.
```

---

## Step 2: Add Fixed Commitments

Implement:

```text
fixed_commitments table
Budget page fixed commitments section
sum fixed commitments
```

Acceptance criteria:

```text
User can add/edit/delete fixed commitments.
Fixed commitments reduce flexible money.
```

---

## Step 3: Add Savings Allocations

Implement:

```text
savings_allocations table
Budget page savings section
sum planned savings
```

Acceptance criteria:

```text
User can plan savings.
Planned savings reduce flexible money.
```

---

## Step 4: Add Flexible Envelopes

Implement:

```text
flexible_envelopes
flexible_envelope_categories
Budget page envelope section
category linking
buffer envelope
```

Acceptance criteria:

```text
User can create flexible envelopes.
Each envelope can link to one or more categories.
Envelope total is compared against flexible money.
```

---

## Step 5: Redesign Budget Calculation

Implement:

```text
fixed_total
planned_savings_total
flexible_money
flexible_envelope_total
remaining_unassigned_flexible_money
validation warnings
```

Acceptance criteria:

```text
Budget page clearly shows how flexible money is calculated.
App warns if envelopes exceed flexible money.
```

---

## Step 6: Redesign Monthly Close Summary

Implement:

```text
Month Summary
Expected vs Actual Income
Planned vs Actual Fixed
Planned vs Actual Savings
Flexible Planned vs Flexible Spent
Review warning
```

Acceptance criteria:

```text
Monthly Close gives a full month overview, not just over-budget items.
```

---

## Step 7: Add Fixed Commitments Table To Monthly Close

Implement:

```text
all fixed commitments
planned
actual
difference
usage percentage
status
```

Acceptance criteria:

```text
All fixed commitments are visible.
Over-budget fixed costs are visible but not the only rows shown.
```

---

## Step 8: Add Savings Table To Monthly Close

Implement:

```text
all savings allocations
planned
actual
difference
usage percentage
status
```

Acceptance criteria:

```text
Savings goals are reviewed like planned commitments.
```

---

## Step 9: Add Flexible Envelope Table To Monthly Close

Implement:

```text
all flexible envelopes
planned
spent
remaining/over
usage percentage
status
linked categories
```

Acceptance criteria:

```text
Monthly Close shows how much of every envelope was used.
Rows are not filtered to over-budget only.
```

---

## Step 10: Add Budget Usage Chart

Implement:

```text
horizontal planned vs actual chart
based on flexible envelopes
table remains source of truth
```

Acceptance criteria:

```text
User can visually compare planned vs actual envelope usage.
Chart does not replace the table.
```

---

## Step 11: Add Unplanned Spending Section

Implement:

```text
categories with spending not linked to fixed commitments, savings allocations, or flexible envelopes
amount
transaction count
```

Acceptance criteria:

```text
User can see spending that is not covered by the budget plan.
```

---

## Step 12: Add Notes / Lessons

Implement:

```text
monthly close notes
save notes per month
```

Acceptance criteria:

```text
User can write short monthly close notes.
```

---

# 23. Non-Goals

Do not build now:

```text
new Reports page
complex forecasting
automatic next-month adjustment
bank API
PDF import
cloud AI
LLM advice
investment performance tracking
tax features
```

---

# 24. Acceptance Criteria For Full Redesign

The redesign is complete when:

```text
The Budget page uses Expected Income, Fixed Commitments, Planned Savings, and Flexible Envelopes.
The app no longer requires a budget value for every subcategory.
Flexible Money is calculated clearly.
Flexible Envelopes can link to one or more categories.
A Buffer envelope is supported.
The existing Monthly Close page shows all planned budget items.
Monthly Close does not only show over-budget items.
Monthly Close includes tables for Fixed, Savings, and Flexible Envelopes.
Monthly Close shows planned, actual, difference, usage %, and status.
Monthly Close includes a planned-vs-actual horizontal bar chart.
Monthly Close shows review warnings.
Monthly Close shows unplanned spending.
Old category budgets are migrated into flexible envelopes without data loss.
```

---

# 25. Claude Code Instruction

Apply this as a redesign of the existing budget and Monthly Close systems.

Do not create a new Reports page.

Do not remove existing transaction categories.

Do not force one budget per subcategory.

Use budget planning items:

```text
Fixed Commitments
Savings Allocations
Flexible Envelopes
Buffer
```

Use Monthly Close as the month-end plan-vs-actual review page.

The correct mental model is:

```text
Budget page = plan the month.
Monthly Close page = compare plan against reality.
Categories = classify transactions.
Envelopes = plan flexible spending.
```
