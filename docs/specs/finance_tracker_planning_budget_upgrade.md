# Finance Tracker Planning & Budget Upgrade

## Purpose

This document extends the existing Personal Finance Tracker specification with planning and budgeting features.

The existing specs already cover:

- Transaction import
- Categories
- Rule-based categorization
- Learned categorization
- Optional local ML
- Dashboard charts
- Dark theme

This upgrade adds the missing planning layer.

The goal is to turn the app from a passive tracker into a practical decision tool.

The app should help the user answer:

```text
How much money can I safely spend right now?
Which fixed costs are coming up?
Am I on track with my monthly budget?
Which categories are likely to go over budget?
How much money is actually left after obligations?
Am I building savings or just moving money around?
```

Build this upgrade incrementally. Do not try to implement everything at once.

---

# 1. Core Planning Principles

## 1.1 Tracking Is Not Planning

Tracking answers:

```text
What happened?
```

Planning answers:

```text
What can I still do safely?
```

This upgrade must focus on planning.

The most important new concepts are:

```text
Fixed vs variable costs
Monthly budgets
Upcoming payments
Safe-to-spend balance
Financial goals
Monthly close workflow
```

---

## 1.2 Keep the System Simple

Do not build a complex accounting system.

The app is for personal financial control, not business accounting.

Avoid:

```text
double-entry accounting
tax accounting
complex forecasting
portfolio tracking
bank API integration
multi-user workflows
```

Prefer clear, explainable calculations.

---

## 1.3 Data Quality Comes First

Planning features are only useful when transaction data is clean.

The app must keep review issues visible.

If too many transactions are uncategorized, budget and planning views should show a warning.

Example:

```text
Planning data may be incomplete.
18 transactions still need review.
Unreviewed amount: 324.82 €
```

---

# 2. Integration With Existing Specs

This file depends on the existing category and transaction system.

Required existing concepts:

```text
categories
transactions
counts_as_expense
counts_as_income
internal transfers
review categories
recurring payment detection
dashboard
```

This upgrade adds additional metadata and planning tables.

Do not replace the existing category system.

Extend it.

---

# 3. New Category Metadata

## Step 1: Add Cost Behavior

Add a new field to categories:

```text
cost_behavior
```

Allowed values:

```text
fixed
variable
irregular
internal
income
review
```

Meaning:

```text
fixed      = recurring or predictable cost
variable   = normal flexible spending
irregular  = rare or uneven expense
internal   = money movement, not real spending
income     = money coming in
review     = unclear or incomplete category
```

Examples:

```text
Rent -> fixed
Internet -> fixed
Phone Contract -> fixed
Subscriptions -> fixed
Groceries -> variable
Eating Out -> variable
Shopping -> variable
One-Time Expense -> irregular
Own Account Transfer -> internal
Salary -> income
Unknown -> review
```

Database migration:

```sql
ALTER TABLE categories ADD COLUMN cost_behavior TEXT NOT NULL DEFAULT 'variable';
```

After migration, update seed categories with correct values.

Acceptance criteria:

```text
Every category has a cost_behavior.
Dashboard can separate fixed, variable, irregular, internal, income, and review categories.
Internal and review categories do not distort budget calculations.
```

---

## Step 2: Add Spending Role

Add a second planning dimension:

```text
spending_role
```

Allowed values:

```text
need
want
goal
internal
income
review
```

Meaning:

```text
need     = necessary life cost
want     = optional lifestyle cost
goal     = savings, investment, or debt goal
internal = account movement
income   = income
review   = unclear
```

Examples:

```text
Rent -> need
Electricity -> need
Groceries -> need
Gaming -> want
Eating Out -> want
Shopping -> want
Savings -> goal
Investments -> goal
Debt Repayment -> goal
Own Account Transfer -> internal
Salary -> income
Unknown -> review
```

Database migration:

```sql
ALTER TABLE categories ADD COLUMN spending_role TEXT NOT NULL DEFAULT 'want';
```

Acceptance criteria:

```text
Each category has a spending_role.
Dashboard can show need/want/goal split.
Transactions inherit spending_role through their category.
```

---

## Step 3: Add Budgetability

Add:

```text
is_budgetable
```

Recommended behavior:

```text
true  = category can receive a monthly budget
false = category should not be budgeted directly
```

Examples:

```text
Groceries -> true
Eating Out -> true
Shopping -> true
Subscriptions -> true
Rent -> true
Own Account Transfer -> false
Unknown -> false
Salary -> false
```

Database migration:

```sql
ALTER TABLE categories ADD COLUMN is_budgetable INTEGER NOT NULL DEFAULT 1;
```

Acceptance criteria:

```text
Budget screens only show budgetable categories by default.
Internal, income, and review categories are not budgetable by default.
```

---

# 4. Accounts and Balances

## Step 4: Add Accounts

Safe-to-spend calculations need an account balance.

Add an `accounts` table.

```sql
CREATE TABLE IF NOT EXISTS accounts (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    type TEXT NOT NULL,
    currency TEXT NOT NULL DEFAULT 'EUR',
    opening_balance REAL NOT NULL DEFAULT 0,
    current_balance REAL NOT NULL DEFAULT 0,
    include_in_safe_to_spend INTEGER NOT NULL DEFAULT 1,
    is_archived INTEGER NOT NULL DEFAULT 0,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed account types:

```text
checking
savings
credit_card
cash
investment
other
```

MVP requirement:

```text
Support at least one checking account.
```

Acceptance criteria:

```text
User can create one account.
User can set or edit current balance manually.
Imported transactions can be associated with an account.
Dashboard can display current balance.
```

---

## Step 5: Balance Strategy

Because the MVP uses file import and not a bank API, the app needs a clear balance strategy.

Recommended MVP behavior:

```text
The user manually enters the current account balance.
Imported transactions are used for analysis.
The app does not pretend to always know the live bank balance.
```

Optional later behavior:

```text
current_balance = opening_balance + sum(imported transactions)
```

But this only works if imports are complete.

Acceptance criteria:

```text
The UI clearly shows whether balance is manually entered or derived.
The app does not silently assume imported data is complete.
```

---

# 5. Monthly Budget System

## Step 6: Add Budget Periods

Create a `budget_periods` table.

```sql
CREATE TABLE IF NOT EXISTS budget_periods (
    id TEXT PRIMARY KEY,
    year INTEGER NOT NULL,
    month INTEGER NOT NULL,
    name TEXT NOT NULL,
    expected_income REAL NOT NULL DEFAULT 0,
    planned_savings REAL NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(year, month)
);
```

Example:

```text
June 2026
Expected income: 2100 €
Planned savings: 200 €
```

Acceptance criteria:

```text
App can create a budget period for the selected month.
Each month has at most one budget period.
Dashboard can load the selected month's budget period.
```

---

## Step 7: Add Category Budgets

Create a `category_budgets` table.

```sql
CREATE TABLE IF NOT EXISTS category_budgets (
    id TEXT PRIMARY KEY,
    budget_period_id TEXT NOT NULL,
    category_id TEXT NOT NULL,
    amount REAL NOT NULL,
    rollover_enabled INTEGER NOT NULL DEFAULT 0,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    UNIQUE(budget_period_id, category_id)
);
```

Budget can be set on parent categories or subcategories.

Recommended MVP rule:

```text
Allow budgets on both parent categories and subcategories.
Do not allow duplicate budget logic.
If a parent category has a budget, child categories should roll up into it.
If child categories have individual budgets, use those instead.
```

Simpler MVP alternative:

```text
Only allow budgets on subcategories.
Parent category totals are calculated automatically.
```

Recommended decision for first version:

```text
Use subcategory budgets only.
Calculate parent totals from subcategories.
```

Acceptance criteria:

```text
User can set a monthly budget for a subcategory.
Budget view shows spent, remaining, and percentage used.
Parent category budget totals are calculated automatically.
```

---

## Step 8: Budget Defaults

Add a way to copy budgets from the previous month.

Function:

```text
Copy previous month budgets
```

Behavior:

```text
Create current month budget_period.
Copy category_budgets from previous month.
Allow user to edit copied amounts.
```

Acceptance criteria:

```text
User does not need to recreate budgets every month manually.
Copied budgets can be edited before saving.
```

---

# 6. Budget Calculations

## Step 9: Calculate Spent Per Budget

For each budgeted category:

```text
spent = sum(abs(transaction.amount))
where transaction.category_id = category_id
and category.counts_as_expense = true
and transaction.date is inside selected month
and transaction.needs_review = false
```

Important:

```text
Internal transfers must be excluded.
Income must be excluded.
Review categories must be excluded.
```

Acceptance criteria:

```text
Budget spending matches filtered transactions.
Internal transfers do not count against budgets.
Unknown transactions do not silently count against budgets.
```

---

## Step 10: Budget Remaining

Formula:

```text
remaining = budget_amount - spent
```

Status:

```text
on_track
warning
over_budget
```

Suggested thresholds:

```text
spent <= expected_progress + 10% -> on_track
spent > expected_progress + 10% and spent <= budget -> warning
spent > budget -> over_budget
```

Acceptance criteria:

```text
Budget cards show budget amount, spent, remaining, and status.
Over-budget categories are visible.
```

---

## Step 11: Budget Pace / Projection

Add simple projection.

Formula:

```text
elapsed_ratio = day_of_month / days_in_month
expected_spend_by_today = budget_amount * elapsed_ratio
projected_month_end = spent / elapsed_ratio
```

Example:

```text
Budget: 120 €
Spent: 96 €
Day: 12 of 30
Elapsed ratio: 0.4
Projected month-end: 240 €
```

Acceptance criteria:

```text
Budget view shows projected month-end spending.
Categories likely to exceed budget are marked early.
Projection handles first day of month safely.
```

Guardrail:

```text
Do not overreact to one-time yearly or irregular costs.
Projection should be most useful for variable categories.
```

---

# 7. Fixed Costs and Variable Spending

## Step 12: Fixed Cost Summary

Use `cost_behavior = fixed`.

Calculate:

```text
fixed_cost_total = sum(expenses in fixed categories for selected month)
fixed_cost_ratio = fixed_cost_total / income_total
```

Dashboard card:

```text
Fixed Costs
1,120 €
53 % of income
```

Acceptance criteria:

```text
Dashboard shows fixed cost total.
Dashboard shows fixed cost ratio.
Fixed costs are separated from variable spending.
```

---

## Step 13: Variable Spending Summary

Use `cost_behavior = variable`.

Calculate:

```text
variable_spending_total = sum(expenses in variable categories for selected month)
```

Dashboard card:

```text
Variable Spending
620 €
```

Acceptance criteria:

```text
Dashboard shows variable spending separately.
User can see whether spending pressure comes from fixed costs or variable spending.
```

---

## Step 14: Money To Live On

Formula:

```text
money_to_live_on = income_total - fixed_cost_total - planned_savings
```

Also calculate:

```text
weekly_available = money_to_live_on / 4.33
daily_available = remaining_money_to_live_on / days_left_in_month
```

Acceptance criteria:

```text
Dashboard shows money_to_live_on.
Dashboard shows weekly available budget.
Dashboard shows daily available budget for remaining month.
```

Important:

If income is unknown or incomplete, show:

```text
Income data incomplete. Planning numbers may be inaccurate.
```

---

# 8. Recurring Payments as Planning Entities

## Step 15: Create Recurring Payments Table

The existing dashboard may detect recurring payments visually. This upgrade turns them into planning entities.

```sql
CREATE TABLE IF NOT EXISTS recurring_payments (
    id TEXT PRIMARY KEY,
    merchant_name TEXT NOT NULL,
    normalized_description TEXT NOT NULL,
    category_id TEXT,
    average_amount REAL NOT NULL,
    frequency TEXT NOT NULL,
    next_expected_date TEXT,
    status TEXT NOT NULL DEFAULT 'candidate',
    include_in_planning INTEGER NOT NULL DEFAULT 1,
    first_seen_date TEXT,
    last_seen_date TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed statuses:

```text
candidate
confirmed
ignored
ended
```

Allowed frequencies:

```text
weekly
monthly
quarterly
yearly
irregular
```

Acceptance criteria:

```text
Recurring candidates can be detected.
User can confirm, ignore, or mark them ended.
Confirmed recurring payments appear in planning views.
```

---

## Step 16: Upcoming Payments

Create upcoming payments from confirmed recurring payments.

```sql
CREATE TABLE IF NOT EXISTS upcoming_payments (
    id TEXT PRIMARY KEY,
    recurring_payment_id TEXT,
    name TEXT NOT NULL,
    category_id TEXT,
    expected_amount REAL NOT NULL,
    expected_date TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'planned',
    account_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed statuses:

```text
planned
paid
skipped
ignored
```

Acceptance criteria:

```text
Dashboard can show upcoming fixed costs.
Safe-to-spend calculation can subtract upcoming payments.
Paid upcoming payments can be matched to imported transactions later.
```

---

## Step 17: Recurring Payment Yearly Cost

For each confirmed recurring payment, calculate:

```text
yearly_cost = average_amount * frequency_multiplier
```

Frequency multipliers:

```text
weekly -> 52
monthly -> 12
quarterly -> 4
yearly -> 1
```

Acceptance criteria:

```text
User can see monthly and yearly cost of subscriptions/contracts.
```

---

# 9. Safe-To-Spend / True Balance

## Step 18: Safe-To-Spend Formula

Add a central dashboard metric:

```text
safe_to_spend = current_balance
                - upcoming_required_payments_until_next_income
                - planned_savings_remaining
                - budget_reserve_for_remaining_month
```

Definitions:

```text
current_balance = account current balance
upcoming_required_payments_until_next_income = fixed upcoming payments before next salary/income
planned_savings_remaining = planned savings not yet moved
budget_reserve_for_remaining_month = remaining variable budget for the month
```

Simpler MVP formula:

```text
safe_to_spend = current_balance - upcoming_payments_until_month_end - planned_savings_remaining
```

Recommended implementation order:

```text
Start with simple MVP formula.
Add budget reserve later.
```

Acceptance criteria:

```text
Dashboard shows safe-to-spend amount.
Calculation explanation is visible.
User can see which upcoming payments were subtracted.
```

---

## Step 19: Next Income Date

Safe-to-spend is more useful when the app knows when income is expected.

MVP options:

```text
Manual next income date
or
Detect recurring salary transaction
```

Start with manual input.

Add field to budget period:

```sql
ALTER TABLE budget_periods ADD COLUMN next_income_date TEXT;
```

Acceptance criteria:

```text
User can set expected next income date.
Upcoming payments can be filtered until next income date.
```

---

## Step 20: Low Balance Warning

Calculate:

```text
if safe_to_spend < 0:
    show high warning
elif safe_to_spend < warning_threshold:
    show warning
else:
    show normal
```

Default threshold:

```text
100 €
```

Example message:

```text
Low buffer warning:
Your safe-to-spend balance is 74 € after planned payments.
```

Acceptance criteria:

```text
Dashboard warns when safe-to-spend is low or negative.
Warning is calm and factual, not dramatic.
```

---

# 10. Financial Goals

## Step 21: Add Financial Goals Table

Create:

```sql
CREATE TABLE IF NOT EXISTS financial_goals (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    goal_type TEXT NOT NULL,
    target_amount REAL NOT NULL,
    current_amount REAL NOT NULL DEFAULT 0,
    monthly_contribution REAL NOT NULL DEFAULT 0,
    linked_category_id TEXT,
    target_date TEXT,
    is_active INTEGER NOT NULL DEFAULT 1,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed goal types:

```text
emergency_fund
savings
investment
debt_repayment
custom
```

Acceptance criteria:

```text
User can create a financial goal.
Goal can track current amount and target amount.
Goal progress is shown visually.
```

---

## Step 22: Emergency Fund Goal

Add a predefined goal type:

```text
Emergency Fund
```

Inputs:

```text
monthly_income
target_months
current_amount
monthly_contribution
```

Formula:

```text
target_amount = monthly_income * target_months
months_remaining = (target_amount - current_amount) / monthly_contribution
```

Default target options:

```text
1 month
2 months
3 months
6 months
```

Acceptance criteria:

```text
User can create an emergency fund goal.
Dashboard shows progress percentage.
Dashboard shows missing amount and estimated months remaining.
```

---

# 11. Monthly Close Workflow

## Step 23: Add Monthly Close Table

Create:

```sql
CREATE TABLE IF NOT EXISTS monthly_closes (
    id TEXT PRIMARY KEY,
    budget_period_id TEXT NOT NULL,
    income_total REAL NOT NULL,
    expense_total REAL NOT NULL,
    fixed_cost_total REAL NOT NULL,
    variable_spending_total REAL NOT NULL,
    savings_rate REAL,
    leftover_amount REAL,
    review_transaction_count INTEGER NOT NULL,
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Acceptance criteria:

```text
User can close a month.
Closed month stores summary numbers.
Closed month can be reopened or recalculated.
```

---

## Step 24: Monthly Close Screen

The screen should show:

```text
Income
Expenses
Left over
Savings rate
Fixed costs
Variable spending
Top spending categories
Over-budget categories
Unreviewed transactions
```

Before closing, warn if:

```text
transactions still need review
income appears missing
large uncategorized amount exists
```

Acceptance criteria:

```text
Monthly close gives a clean summary.
User sees what went well and what needs adjustment.
```

---

## Step 25: Next Month Actions

At the end of monthly close, let the user create up to three next-month actions.

Examples:

```text
Reduce eating out budget by 50 €
Review subscriptions
Increase planned savings to 200 €
Keep groceries below 300 €
```

Create table:

```sql
CREATE TABLE IF NOT EXISTS planning_actions (
    id TEXT PRIMARY KEY,
    budget_period_id TEXT NOT NULL,
    title TEXT NOT NULL,
    status TEXT NOT NULL DEFAULT 'open',
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

Allowed statuses:

```text
open
done
dismissed
```

Acceptance criteria:

```text
User can create simple next-month planning actions.
Open actions appear on dashboard.
```

---

# 12. Need / Want / Goal Dashboard

## Step 26: Add Need / Want / Goal Split

Use category `spending_role`.

Calculate for selected month:

```text
Needs total
Wants total
Goals total
Internal total
Review total
```

Display:

```text
Needs: 62 %
Wants: 21 %
Goals: 17 %
```

Acceptance criteria:

```text
Dashboard shows need/want/goal split.
Internal and review categories are displayed separately or excluded depending on context.
```

Important:

Do not make this moralizing.

Use neutral wording:

```text
Money direction
Needs / Wants / Goals
```

Avoid:

```text
Bad spending
Good spending
```

---

# 13. Cash and Credit Card Rules

## Step 27: Cash Handling Rule

MVP decision:

```text
Cash withdrawals are internal movements by default.
The app does not track individual cash spending unless the user manually enters it.
```

Reason:

The bank statement only shows the cash withdrawal, not what the cash was spent on.

Add note in UI:

```text
Cash withdrawal does not show how the cash was spent.
You can manually add cash expenses later if needed.
```

Acceptance criteria:

```text
Cash withdrawals do not count as normal expenses by default.
The limitation is documented in the UI.
```

---

## Step 28: Credit Card Handling Rule

Important distinction:

```text
If credit card transactions are imported separately:
    credit card payment/settlement is internal.

If only the credit card settlement appears:
    settlement must be reviewed manually.
```

Reason:

If the app ignores the settlement as internal but never imports the actual card transactions, spending disappears.

Acceptance criteria:

```text
Credit card settlements go to review unless the related card transactions are imported.
The app does not silently hide credit card spending.
```

---

# 14. Dashboard Additions

## Step 29: Planning Dashboard Cards

Add these cards:

```text
Safe To Spend
Fixed Costs
Variable Spending
Money To Live On
Budget Status
Upcoming Payments
Emergency Fund
Needs Review
```

Minimum MVP cards:

```text
Safe To Spend
Fixed Costs
Variable Spending
Budget Status
Upcoming Payments
Needs Review
```

Acceptance criteria:

```text
Dashboard shows planning-focused information before decorative charts.
```

---

## Step 30: Budget View

Create a dedicated Budget screen.

Required sections:

```text
Selected month
Expected income
Planned savings
Category budgets
Spent so far
Remaining
Projected month-end
Budget status
Copy previous month budgets
```

Acceptance criteria:

```text
User can create and edit monthly budgets.
User can see which categories are on track, warning, or over budget.
```

---

## Step 31: Upcoming Payments View

Create a simple Upcoming Payments screen.

Required sections:

```text
Confirmed recurring payments
Upcoming payments until next income
Upcoming payments until month end
Yearly cost overview
Ignore/confirm recurring candidates
```

Acceptance criteria:

```text
User can see upcoming obligations before spending money.
```

---

# 15. Suggested Implementation Order

Build in this exact order.

## Phase 1: Category Planning Metadata

Implement:

```text
cost_behavior
spending_role
is_budgetable
seed updates
dashboard filters updated
```

Do not move on until category metadata works.

---

## Phase 2: Budget MVP

Implement:

```text
budget_periods
category_budgets
budget screen
spent / remaining / percentage used
copy previous month budgets
```

This is the first major planning feature.

---

## Phase 3: Budget Projection

Implement:

```text
budget pace
projected month-end spending
on_track / warning / over_budget statuses
```

This turns budgets from passive limits into early warnings.

---

## Phase 4: Fixed vs Variable Dashboard

Implement:

```text
fixed cost total
variable spending total
fixed cost ratio
money to live on
weekly available amount
```

This gives the user a realistic view of where pressure comes from.

---

## Phase 5: Recurring Payments as Planning Entities

Implement:

```text
recurring_payments table
confirmed/ignored candidates
next expected date
yearly cost
upcoming_payments generation
```

---

## Phase 6: Safe-To-Spend

Implement:

```text
accounts
manual current balance
next income date
safe-to-spend formula
low balance warning
calculation explanation
```

Do not implement this before upcoming payments exist.

---

## Phase 7: Financial Goals

Implement:

```text
financial_goals
emergency fund
goal progress
monthly contribution
estimated completion time
```

---

## Phase 8: Monthly Close

Implement:

```text
monthly close screen
monthly summary snapshot
review warnings
next-month actions
```

---

## Phase 9: Cash and Credit Card Guardrails

Implement:

```text
cash withdrawal explanation
credit card settlement review rule
manual cash expense option later
```

---

# 16. Non-Goals For This Upgrade

Do not build these in this upgrade:

```text
Bank API integration
PDF import
Cloud sync
LLM/AI planning assistant
Investment portfolio performance tracking
Tax optimization
Multi-user accounts
Mobile app
Complex forecasting
```

These can be considered later, but they are distractions now.

---

# 17. Acceptance Criteria For The Whole Upgrade

The upgrade is complete when:

```text
Categories support cost_behavior, spending_role, and is_budgetable.
The user can create monthly budgets.
Budget screen shows spent, remaining, and projected spending.
Dashboard separates fixed and variable costs.
Dashboard shows money to live on.
Recurring payments can be confirmed and used for planning.
Upcoming payments are visible.
Safe-to-spend is calculated and explained.
Emergency fund goal can be created and tracked.
Monthly close workflow summarizes the month.
Internal transfers do not distort planning.
Cash and credit card limitations are handled explicitly.
```

---

# 18. Claude Code Instruction

Implement this as a planning upgrade on top of the existing finance tracker specs.

Do not rewrite the existing app.

Do not change the category system unnecessarily.

Work in small phases.

After each phase:

```text
run tests
verify migrations
verify dashboard calculations
verify internal transfers are excluded correctly
verify review categories remain visible
```

The correct priority is:

```text
budget clarity first
safe-to-spend second
goals and monthly close later
```

The app should help the user make better spending decisions before money is spent, not only analyze the damage afterward.
