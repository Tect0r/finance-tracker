# Planned Payments & Upcoming Irregular Payments Upgrade

## Purpose

This document extends the finance tracker with planned future payments.

The goal is to help the user prepare for known upcoming expenses that do not happen every month, such as yearly insurance, annual software subscriptions, taxes, memberships, car-related costs, or other irregular payments.

This upgrade should not create a new Reports page.

It should integrate with:

```text
Budget
Dashboard
Monthly Close
Transactions
Categories
```

The key dashboard feature is a small notification-style dashboard section that shows unusual upcoming payments for next month and the next three months.

This should be a dashboard card or corner panel, not an operating-system notification and not a separate popup window.

---

# 1. Problem

Normal monthly budgets often fail because known but irregular payments are forgotten.

Examples:

```text
Yearly car insurance
Annual liability insurance
Annual software license
Car tax
Membership fee
Semester fee
Yearly domain renewal
Quarterly utility bill
Large planned medical payment
```

A monthly budget may look fine until one of these payments appears.

The app should make these payments visible before they happen.

---

# 2. Terminology

Use the term:

```text
Planned Payments
```

For dashboard display, use:

```text
Upcoming Irregular Payments
```

Avoid the term "incoming payments" for this feature, because "incoming payments" usually means money received. This feature is mainly about upcoming outgoing payments that are due in the future.

If incoming money needs to be planned later, it should be handled separately as "Expected Income".

---

# 3. Conceptual Model

There are three different payment types in the app.

## 3.1 Fixed Commitments

Predictable monthly obligations.

Examples:

```text
Rent
Phone contract
Internet
Monthly insurance
Monthly subscriptions
```

These are part of the normal monthly budget.

## 3.2 Flexible Envelopes

Spending targets inside flexible money.

Examples:

```text
Groceries
Eating Out
Shopping
Leisure
Buffer
```

These are soft spending targets.

## 3.3 Planned Irregular Payments

Known future payments that are not normal monthly costs.

Examples:

```text
Yearly insurance
Annual software license
Quarterly utility payment
Car tax
Membership fee
One-time planned expense
```

These should reduce planning money in the month where they are due.

---

# 4. Data Model

## 4.1 planned_payments Table

Create a new table:

```sql
CREATE TABLE IF NOT EXISTS planned_payments (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    category_id TEXT,
    planned_amount REAL NOT NULL,
    due_date TEXT NOT NULL,
    frequency TEXT NOT NULL DEFAULT 'once',
    payment_type TEXT NOT NULL DEFAULT 'irregular',
    include_in_planning INTEGER NOT NULL DEFAULT 1,
    status TEXT NOT NULL DEFAULT 'planned',
    notes TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```

## 4.2 Allowed Frequency Values

```text
once
monthly
quarterly
yearly
custom
```

MVP should support:

```text
once
quarterly
yearly
```

Monthly payments should usually be handled as Fixed Commitments, not Planned Irregular Payments.

## 4.3 Allowed Payment Type Values

```text
irregular
insurance
subscription
tax
membership
software
car
health
education
savings
other
```

Use `payment_type` for filtering and dashboard grouping.

## 4.4 Allowed Status Values

```text
planned
paid
skipped
cancelled
```

Meaning:

```text
planned   = payment is expected
paid      = payment has been matched or manually marked as paid
skipped   = payment was intentionally skipped
cancelled = payment no longer applies
```

## 4.5 Example Planned Payment

```json
{
  "name": "Car Insurance",
  "category_id": "insurance",
  "planned_amount": 420.00,
  "due_date": "2026-07-15",
  "frequency": "yearly",
  "payment_type": "insurance",
  "include_in_planning": true,
  "status": "planned"
}
```

---

# 5. Planned Payments UI

## 5.1 Location

Add planned payment management to one of these locations:

Recommended MVP:

```text
Budget page -> Planned Payments section
```

Optional later:

```text
Separate Planned Payments page
```

Do not create a new Reports page for this.

## 5.2 Required UI Actions

The user must be able to:

```text
Create planned payment
Edit planned payment
Delete or cancel planned payment
Mark as paid
Mark as skipped
Set due date
Set planned amount
Set frequency
Set category
Set payment type
Toggle include_in_planning
```

## 5.3 Form Fields

Create/edit form:

```text
Name
Amount
Due Date
Frequency
Category
Payment Type
Include in Planning
Notes
Status
```

Example:

```text
Name: Car Insurance
Amount: 420 €
Due Date: 2026-07-15
Frequency: Yearly
Category: Insurance
Payment Type: Insurance
Include in Planning: Yes
Status: Planned
```

---

# 6. Dashboard Upgrade

## 6.1 Dashboard Card

Add a dashboard card/corner section:

```text
Upcoming Irregular Payments
```

This should be visually similar to a notification area, but it is part of the dashboard layout.

It is not an OS-level notification.

It is not a separate popup window.

## 6.2 Dashboard Card Content

The card should show:

```text
Next month total
Next 3 months total
List of upcoming unusual payments
Days until due
Status
```

Example:

```text
Upcoming Irregular Payments

Next month: 509 €
Next 3 months: 569 €

Car Insurance
420 € · due in 26 days

Software License
89 € · due in 33 days

Membership Fee
60 € · due in 72 days
```

## 6.3 Dashboard Filtering

Only show payments where:

```text
include_in_planning = true
status = planned
frequency != monthly
due_date is within preview range
```

Default preview ranges:

```text
Next month
Next 3 months
```

The dashboard should focus on irregular or unusual payments.

Do not include normal rent, phone, internet, and other standard monthly fixed commitments in this card. Those belong to fixed commitments.

## 6.4 Dashboard Severity

Use calm visual states.

Suggested states:

```text
normal      = due later than 30 days
soon        = due within 30 days
urgent      = due within 7 days
overdue     = due date passed and not paid
```

Example display:

```text
Car Insurance · 420 € · due in 26 days
Software License · 89 € · due in 33 days
Domain Renewal · 18 € · overdue
```

Do not make the whole dashboard feel alarming.

---

# 7. Next Month and Next 3 Months Planning

## 7.1 Next Month Preview

Calculate:

```text
next_month_planned_irregular_total =
sum(planned_amount)
where due_date is inside next calendar month
and include_in_planning = true
and status = planned
```

Example:

```text
Next month planned irregular payments: 509 €
```

## 7.2 Next 3 Months Preview

Calculate:

```text
next_3_months_planned_irregular_total =
sum(planned_amount)
where due_date is between today and today + 3 months
and include_in_planning = true
and status = planned
```

Example:

```text
Next 3 months planned irregular payments: 569 €
```

## 7.3 Month Grouping

In the dashboard card or a details view, group upcoming payments by month.

Example:

```text
July 2026
- Car Insurance: 420 €
- Software License: 89 €
Total: 509 €

August 2026
- Membership Fee: 60 €
Total: 60 €

September 2026
- No unusual planned payments
Total: 0 €
```

This helps the user see which future month will be expensive.

---

# 8. Budget Integration

## 8.1 Current Month Budget

Planned irregular payments due in the selected budget month should reduce available flexible money.

Updated formula:

```text
flexible_money =
expected_income
- fixed_commitments_total
- planned_savings_total
- planned_irregular_payments_due_this_month
```

Where:

```text
planned_irregular_payments_due_this_month =
sum(planned_amount)
where due_date is inside selected month
and include_in_planning = true
and status = planned
```

## 8.2 Budget Page Display

The Budget page should show:

```text
Expected Income
Fixed Commitments
Planned Savings
Planned Irregular Payments
Flexible Money
Flexible Envelopes
Buffer
```

Example:

```text
Expected Income:               2,100 €
Fixed Commitments:              -920 €
Planned Savings:                -250 €
Planned Irregular Payments:     -420 €

Flexible Money:                  510 €
```

This makes it clear why one month has less flexible spending money than usual.

## 8.3 Next Month Budget Warning

If next month has planned irregular payments, show a calm planning warning on the dashboard:

```text
Next month includes 420 € in planned irregular payments.
Flexible money may be lower than usual.
```

If multiple payments:

```text
Next month includes 509 € in planned irregular payments across 2 items.
```

---

# 9. Monthly Close Integration

## 9.1 Add Section To Existing Monthly Close

Add a section:

```text
Planned Irregular Payments: Planned vs Actual
```

This should be part of the existing Monthly Close page.

Do not create a new Reports page.

## 9.2 Table Columns

Show all planned irregular payments due in the selected month.

Columns:

```text
Name
Planned
Actual
Due Date
Difference
Status
Matched Transaction
Category
```

Example:

```text
Car Insurance     planned 420 € | actual 420 € | due 2026-07-15 | paid
Software License  planned 89 €  | actual 0 €   | due 2026-07-22 | not found
```

## 9.3 Monthly Close Summary Update

Include planned irregular payments in the summary.

Add:

```text
Planned Irregular Payments
Actual Irregular Payments
Difference
```

Example:

```text
Expected Income:             2,100 €
Fixed Commitments:            -920 €
Planned Savings:              -250 €
Planned Irregular Payments:   -420 €
Flexible Planned:              510 €
```

## 9.4 Not Found State

If a planned payment has no matching transaction:

```text
Planned payment not found in imported transactions.
```

Do not automatically treat this as failure.

Possible reasons:

```text
It was paid from another account.
The bank statement was not imported yet.
The amount changed.
The payment has not happened yet.
```

---

# 10. Matching Planned Payments To Transactions

## 10.1 MVP Matching

MVP matching can be simple and transparent.

A transaction is a match candidate if:

```text
same or linked category
amount within tolerance
date within due-date window
```

Recommended defaults:

```text
amount tolerance: 5 €
date window: +/- 7 days
```

Example:

```text
Planned: Car Insurance, 420 €, due 2026-07-15
Transaction: HUK COBURG, -421.30 €, 2026-07-16
Result: match candidate
```

## 10.2 User Confirmation

If match confidence is high, the app may suggest a match.

If not high, the user should confirm manually.

Actions:

```text
Confirm match
Ignore candidate
Mark manually paid
Mark skipped
```

Do not silently mark planned payments as paid unless the match is very clear.

## 10.3 Optional Matching Table

Create a table for confirmed links:

```sql
CREATE TABLE IF NOT EXISTS planned_payment_matches (
    id TEXT PRIMARY KEY,
    planned_payment_id TEXT NOT NULL,
    transaction_id TEXT NOT NULL,
    match_confidence REAL NOT NULL DEFAULT 1.0,
    match_source TEXT NOT NULL DEFAULT 'manual',
    created_at TEXT NOT NULL,
    UNIQUE(planned_payment_id, transaction_id)
);
```

Allowed match sources:

```text
manual
auto
suggested
```

---

# 11. Recurring Generation

## 11.1 Yearly Payments

If a payment has:

```text
frequency = yearly
```

the app should be able to create the next expected occurrence after it is marked paid.

Example:

```text
Car Insurance
Due: 2026-07-15
Frequency: Yearly
After paid, create/expect next occurrence: 2027-07-15
```

MVP options:

Option A:

```text
Keep one planned_payment and calculate future occurrences dynamically.
```

Option B:

```text
Create a new planned_payment row for the next occurrence.
```

Recommended MVP:

```text
Use dynamic occurrence calculation first.
```

This avoids duplicate rows and accidental future clutter.

## 11.2 Quarterly Payments

For quarterly payments:

```text
Next occurrence = due_date + 3 months
```

For yearly payments:

```text
Next occurrence = due_date + 1 year
```

For once:

```text
No future occurrence.
```

## 11.3 Occurrence Calculation

Dashboard preview should include generated future occurrences for recurring planned payments.

Example:

```text
Today: 2026-06-19
Payment: Car Insurance, yearly, due 2026-07-15
Next 3 months preview includes 2026-07-15 occurrence.
```

If a yearly payment's due date has already passed this year and it is not relevant anymore, show the next year's due date only if it falls inside the preview range.

---

# 12. UI Placement

## 12.1 Dashboard

Add a card in a right-side column or lower dashboard corner:

```text
Upcoming Irregular Payments
```

Recommended content:

```text
Next month total
Next 3 months total
Top upcoming items
View all link/button
```

## 12.2 Budget Page

Add a section:

```text
Planned Irregular Payments
```

Show payments due in the selected budget month.

This section should appear before Flexible Money calculation or as part of it.

## 12.3 Monthly Close

Add:

```text
Planned Irregular Payments: Planned vs Actual
```

Show due planned payments for the selected month and their actual status.

---

# 13. Visual Design

Use the existing dark theme.

This dashboard card should look like a notification corner, but still be part of the page.

Suggested styling:

```text
compact card
subtle border
small badges for due soon / overdue
calm warning color for next-month impact
```

Do not use bright red unless payment is overdue.

Suggested labels:

```text
Due soon
Due next month
Due in 3 months
Overdue
Paid
Planned
```

---

# 14. Edge Cases

## 14.1 Payment Amount Changes

If actual differs from planned:

```text
show difference
do not automatically overwrite planned amount
optionally suggest updating future amount
```

Example:

```text
Planned: 420 €
Actual: 437 €
Difference: -17 €
```

## 14.2 Payment Paid Early

If a transaction appears before the due date but inside the date window, allow matching.

Example:

```text
Due date: 2026-07-15
Transaction date: 2026-07-09
Within +/- 7 days -> match candidate
```

## 14.3 Payment Paid Late

If a payment is overdue but later matched, update status to paid.

## 14.4 Payment Not Imported

Do not assume failure.

Show:

```text
Not found in imported transactions
```

The user can manually mark it as paid.

## 14.5 Payment No Longer Relevant

Allow:

```text
cancelled
skipped
```

Cancelled means the planned payment should no longer appear in future previews.

Skipped means this occurrence was intentionally skipped.

---

# 15. Implementation Order

Build this in small steps.

## Step 1: Add planned_payments Table

Implement:

```text
planned_payments table
basic CRUD
status values
frequency values
payment_type values
```

Acceptance criteria:

```text
User can create, edit, and delete planned payments.
User can set yearly, quarterly, and one-time payments.
```

## Step 2: Add Planned Payments UI

Implement:

```text
Budget page Planned Payments section
list payments for selected month
create/edit form
include_in_planning toggle
```

Acceptance criteria:

```text
User can plan yearly insurance or similar payments.
Selected month shows planned payments due that month.
```

## Step 3: Budget Integration

Implement:

```text
planned_irregular_payments_due_this_month
subtract from flexible_money
show calculation clearly
```

Acceptance criteria:

```text
A yearly payment due in the selected month reduces flexible money.
The user can see why flexible money is lower.
```

## Step 4: Dashboard Notification Card

Implement:

```text
Upcoming Irregular Payments card
next month total
next 3 months total
upcoming list
due soon / overdue status
```

Acceptance criteria:

```text
Dashboard shows known unusual payments before they happen.
Next month and next 3 months totals are visible.
```

## Step 5: Recurring Occurrence Calculation

Implement:

```text
yearly occurrence preview
quarterly occurrence preview
once payments
```

Acceptance criteria:

```text
Yearly and quarterly payments appear in future previews without manual duplication.
```

## Step 6: Monthly Close Integration

Implement:

```text
Planned Irregular Payments: Planned vs Actual section
planned amount
actual amount
difference
status
matched transaction
```

Acceptance criteria:

```text
Monthly Close compares planned irregular payments with actual transactions.
Not-found planned payments are visible.
```

## Step 7: Transaction Matching

Implement:

```text
match candidates by category
amount tolerance
date window
manual confirmation
planned_payment_matches table
```

Acceptance criteria:

```text
User can match a planned payment to an imported transaction.
Matched payments can be marked paid.
```

## Step 8: Future Adjustment Suggestions

Optional later.

Implement:

```text
if actual amount differs from planned amount, suggest future update
```

Example:

```text
Car Insurance was 17 € higher than planned.
Update future planned amount to 437 €?
```

This is not required for MVP.

---

# 16. Non-Goals

Do not build now:

```text
OS-level notifications
email reminders
calendar integration
bank API
automatic bill payment
cloud sync
LLM financial advice
complex forecasting
```

---

# 17. Acceptance Criteria For Full Upgrade

The feature is complete when:

```text
User can create planned irregular payments.
User can set one-time, quarterly, and yearly planned payments.
Planned irregular payments due in a budget month reduce flexible money.
Dashboard shows next month and next 3 months upcoming irregular payments.
Dashboard card looks like a notification area but stays inside the dashboard.
Monthly Close includes planned irregular payments planned vs actual.
Payments can be marked paid, skipped, or cancelled.
The app can suggest transaction matches for planned payments.
Yearly and quarterly future occurrences are shown without manual duplication.
Normal monthly fixed commitments do not clutter the irregular payment dashboard card.
```

---

# 18. Claude Code Instruction

Implement this as an upgrade to the existing finance tracker.

Do not create a new Reports page.

Do not create OS notifications.

Do not merge this with normal monthly fixed commitments.

Use the model:

```text
Fixed Commitments = normal monthly obligations.
Planned Payments = known irregular future obligations.
Dashboard Card = early warning for unusual upcoming payments.
Monthly Close = plan-vs-actual review.
```

The feature should prevent known future expenses from surprising the user.
