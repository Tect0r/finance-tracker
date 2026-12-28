# Finance Tracker Category System

## Goal

This document defines the default category system for the Personal Finance Tracker.

The categories should be detailed enough to create useful financial insights, but not so detailed that the user spends too much time manually sorting transactions.

Use exactly two levels:

```text
Parent Category -> Subcategory
```

Do not create a third category level.

Parent categories are used for dashboard charts and high-level analysis. Subcategories are used for transaction assignment and more detailed filtering.

---

## Core Design Rules

1. Use parent categories for overview.
2. Use subcategories for transaction assignment.
3. Keep the system practical, not accounting-perfect.
4. Do not create one category per merchant.
5. Do not hide unknown transactions.
6. Treat internal transfers separately from real income and expenses.
7. Do not allow more than two category levels.
8. Archive categories instead of deleting them if transactions already use them.

---

## Category Data Model

Each category should use this structure:

```json
{
  "id": "groceries",
  "name": "Groceries",
  "parent_id": "food_groceries",
  "type": "expense",
  "counts_as_expense": true,
  "counts_as_income": false,
  "is_archived": false,
  "sort_order": 41
}
```

### Field Meaning

`id` is the stable internal ID. Use snake_case.

`name` is the user-facing label.

`parent_id` points to the parent category. Parent categories use `null`.

`type` must be one of:

```text
income
expense
internal
review
```

`counts_as_expense` controls whether the category appears in normal expense totals and expense charts.

`counts_as_income` controls whether the category appears in income totals and income charts.

`is_archived` hides categories from normal selection without breaking old transactions.

`sort_order` controls display order.

Important rule:

```text
A category must not count as both income and expense.
```

---

## Recommended Parent Categories

Use these parent categories:

```text
Income
Housing
Insurance & Contracts
Food & Groceries
Transport
Health & Fitness
Shopping
Leisure
Education & Career
Savings & Investments
Transfers & Internal
Other / Review
```

---

## Category List

### 1. Income

Purpose: all incoming money.

Subcategories:

```text
Salary
Refunds
Gifts
Other Income
```

IDs:

```text
income
salary
refunds
gifts
other_income
```

Use for salary payments, reimbursements, gifts, and other incoming money.

---

### 2. Housing

Purpose: core housing and living infrastructure.

Subcategories:

```text
Rent
Electricity
Heating
Internet
Household Fees
```

IDs:

```text
housing
rent
electricity
heating
internet
household_fees
```

Use for rent, utilities, housing-related recurring costs, and internet. Keep internet here rather than under contracts because it belongs to basic housing infrastructure.

---

### 3. Insurance & Contracts

Purpose: recurring contractual costs.

Subcategories:

```text
Insurance
Phone Contract
Subscriptions
Banking Fees
```

IDs:

```text
insurance_contracts
insurance
phone_contract
subscriptions
banking_fees
```

Use for insurance, phone contracts, account fees, and recurring digital services such as Netflix, Spotify, cloud storage, and similar subscriptions.

---

### 4. Food & Groceries

Purpose: food spending.

Subcategories:

```text
Groceries
Eating Out
Delivery
Coffee / Snacks
```

IDs:

```text
food_groceries
groceries
eating_out
delivery
coffee_snacks
```

Rules:

- Supermarkets usually go to `groceries`.
- Restaurants go to `eating_out`.
- Lieferando, Uber Eats, Wolt, and similar services go to `delivery`.
- Bakeries, kiosks, coffee-to-go, and small snacks go to `coffee_snacks`.

This is one of the most important dashboard categories.

---

### 5. Transport

Purpose: mobility costs.

Subcategories:

```text
Public Transport
Fuel
Parking
Car Maintenance
Taxi / Rideshare
```

IDs:

```text
transport
public_transport
fuel
parking
car_maintenance
taxi_rideshare
```

Rules:

- DB, VRR, DSW21, Deutschlandticket, and similar transactions go to `public_transport`.
- Gas stations usually go to `fuel`.
- Repairs, inspections, tires, and car service go to `car_maintenance`.

---

### 6. Health & Fitness

Purpose: health, body, and fitness costs.

Subcategories:

```text
Pharmacy
Doctor
Fitness
Supplements
Personal Care
```

IDs:

```text
health_fitness
pharmacy
doctor
fitness
supplements
personal_care
```

Rules:

- Gym memberships go to `fitness`.
- Medication goes to `pharmacy`.
- DM/Rossmann can be ambiguous. If the exact items are unknown, use `personal_care`.
- Supplements go to `supplements`.

---

### 7. Shopping

Purpose: non-food purchases that are not contracts, housing, education, or health.

Subcategories:

```text
Clothing
Electronics
Household Items
Online Shopping
Misc Shopping
```

IDs:

```text
shopping
clothing
electronics
household_items
online_shopping
misc_shopping
```

Rules:

- Use `online_shopping` for generic Amazon/PayPal purchases if the exact content is unknown.
- Use a more specific category if the transaction content is clear.
- Do not create one category per online shop.

---

### 8. Leisure

Purpose: entertainment, hobbies, and non-essential enjoyment.

Subcategories:

```text
Gaming
Streaming
Events
Hobbies
Books / Media
```

IDs:

```text
leisure
gaming
streaming
events
hobbies
books_media
```

Rules:

- Steam, PlayStation, Xbox, Nintendo, and similar services go to `gaming`.
- One-time media purchases go to `books_media`.
- Recurring Netflix/Spotify payments should usually go to `subscriptions`, not `streaming`, if the app treats subscriptions as contracts.
- Use `streaming` only if the user wants entertainment subscriptions separated from other subscriptions.

---

### 9. Education & Career

Purpose: learning, job search, software, and career-related spending.

Subcategories:

```text
Courses
Books
Software
Applications
Work Equipment
```

IDs:

```text
education_career
courses
books
software
applications
work_equipment
```

Rules:

- Course platforms, certificates, and learning material go here.
- Career-related books go to `books`.
- Entertainment books go to `books_media`.
- Tools used for work or learning go to `work_equipment` or `software`.

---

### 10. Savings & Investments

Purpose: financial goals and wealth-building movements.

Subcategories:

```text
Savings
Investments
Emergency Fund
Debt Repayment
```

IDs:

```text
savings_investments
savings
investments
emergency_fund
debt_repayment
```

Important:

Savings and investment transfers should not be treated like normal spending if they are just transfers between the user's own accounts.

Recommended behavior:

```text
savings -> internal by default
investments -> internal by default
emergency_fund -> internal by default
debt_repayment -> expense by default
```

Reason:

Moving money to savings or investments is not the same as consuming money. It should be visible, but it should not distort normal expense charts.

Optional later feature:

```text
counts_as_financial_goal = true
```

---

### 11. Transfers & Internal

Purpose: money movements that are not real income or real expenses.

Subcategories:

```text
Own Account Transfer
Cash Withdrawal
Credit Card Payment
```

IDs:

```text
transfers_internal
own_account_transfer
cash_withdrawal
credit_card_payment
```

Required behavior:

```text
counts_as_expense = false
counts_as_income = false
```

Examples:

- Checking account to savings account.
- Savings account to checking account.
- ATM cash withdrawal.
- Credit card monthly settlement.
- Movement between accounts owned by the user.

Dashboard behavior:

- Exclude from normal income charts.
- Exclude from normal expense charts.
- Show separately as internal movements if needed.

This category is important. Without it, the app may falsely show transfers as spending.

---

### 12. Other

Purpose: fallback and data-quality categories.

Subcategories:

```text
One-Time Expense
Correction Needed
```

IDs:

```text
other_review
one_time_expense
correction_needed
```

### 13. Review

Purpose: Transactions that need reviewing

```text
Unknown
Uncategorized
```

IDs:

```text
unknown
uncategorized
```

Rules:

- Use `unknown` when the app cannot categorize a transaction.
- Use `uncategorized` when no category has been assigned yet.
- Use `correction_needed` when conflicting rules matched or confidence is too low.
- Use `one_time_expense` for rare expenses that do not deserve their own category.

Dashboard behavior:

- Show review categories clearly.
- Do not hide them.
- The dashboard should show how many transactions still need review.

---

## Seed Category Data

Use this JSON as the default seed data.

```json
[
  { "id": "income", "name": "Income", "parent_id": null, "type": "income", "counts_as_expense": false, "counts_as_income": true, "is_archived": false, "sort_order": 10 },
  { "id": "salary", "name": "Salary", "parent_id": "income", "type": "income", "counts_as_expense": false, "counts_as_income": true, "is_archived": false, "sort_order": 11 },
  { "id": "refunds", "name": "Refunds", "parent_id": "income", "type": "income", "counts_as_expense": false, "counts_as_income": true, "is_archived": false, "sort_order": 12 },
  { "id": "gifts", "name": "Gifts", "parent_id": "income", "type": "income", "counts_as_expense": false, "counts_as_income": true, "is_archived": false, "sort_order": 13 },
  { "id": "other_income", "name": "Other Income", "parent_id": "income", "type": "income", "counts_as_expense": false, "counts_as_income": true, "is_archived": false, "sort_order": 14 },

  { "id": "housing", "name": "Housing", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 20 },
  { "id": "rent", "name": "Rent", "parent_id": "housing", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 21 },
  { "id": "electricity", "name": "Electricity", "parent_id": "housing", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 22 },
  { "id": "heating", "name": "Heating", "parent_id": "housing", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 23 },
  { "id": "internet", "name": "Internet", "parent_id": "housing", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 24 },
  { "id": "household_fees", "name": "Household Fees", "parent_id": "housing", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 25 },

  { "id": "insurance_contracts", "name": "Insurance & Contracts", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 30 },
  { "id": "insurance", "name": "Insurance", "parent_id": "insurance_contracts", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 31 },
  { "id": "phone_contract", "name": "Phone Contract", "parent_id": "insurance_contracts", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 32 },
  { "id": "subscriptions", "name": "Subscriptions", "parent_id": "insurance_contracts", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 33 },
  { "id": "banking_fees", "name": "Banking Fees", "parent_id": "insurance_contracts", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 34 },

  { "id": "food_groceries", "name": "Food & Groceries", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 40 },
  { "id": "groceries", "name": "Groceries", "parent_id": "food_groceries", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 41 },
  { "id": "eating_out", "name": "Eating Out", "parent_id": "food_groceries", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 42 },
  { "id": "delivery", "name": "Delivery", "parent_id": "food_groceries", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 43 },
  { "id": "coffee_snacks", "name": "Coffee / Snacks", "parent_id": "food_groceries", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 44 },

  { "id": "transport", "name": "Transport", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 50 },
  { "id": "public_transport", "name": "Public Transport", "parent_id": "transport", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 51 },
  { "id": "fuel", "name": "Fuel", "parent_id": "transport", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 52 },
  { "id": "parking", "name": "Parking", "parent_id": "transport", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 53 },
  { "id": "car_maintenance", "name": "Car Maintenance", "parent_id": "transport", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 54 },
  { "id": "taxi_rideshare", "name": "Taxi / Rideshare", "parent_id": "transport", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 55 },

  { "id": "health_fitness", "name": "Health & Fitness", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 60 },
  { "id": "pharmacy", "name": "Pharmacy", "parent_id": "health_fitness", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 61 },
  { "id": "doctor", "name": "Doctor", "parent_id": "health_fitness", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 62 },
  { "id": "fitness", "name": "Fitness", "parent_id": "health_fitness", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 63 },
  { "id": "supplements", "name": "Supplements", "parent_id": "health_fitness", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 64 },
  { "id": "personal_care", "name": "Personal Care", "parent_id": "health_fitness", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 65 },

  { "id": "shopping", "name": "Shopping", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 70 },
  { "id": "clothing", "name": "Clothing", "parent_id": "shopping", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 71 },
  { "id": "electronics", "name": "Electronics", "parent_id": "shopping", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 72 },
  { "id": "household_items", "name": "Household Items", "parent_id": "shopping", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 73 },
  { "id": "online_shopping", "name": "Online Shopping", "parent_id": "shopping", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 74 },
  { "id": "misc_shopping", "name": "Misc Shopping", "parent_id": "shopping", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 75 },

  { "id": "leisure", "name": "Leisure", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 80 },
  { "id": "gaming", "name": "Gaming", "parent_id": "leisure", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 81 },
  { "id": "streaming", "name": "Streaming", "parent_id": "leisure", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 82 },
  { "id": "events", "name": "Events", "parent_id": "leisure", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 83 },
  { "id": "hobbies", "name": "Hobbies", "parent_id": "leisure", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 84 },
  { "id": "books_media", "name": "Books / Media", "parent_id": "leisure", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 85 },

  { "id": "education_career", "name": "Education & Career", "parent_id": null, "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 90 },
  { "id": "courses", "name": "Courses", "parent_id": "education_career", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 91 },
  { "id": "books", "name": "Books", "parent_id": "education_career", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 92 },
  { "id": "software", "name": "Software", "parent_id": "education_career", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 93 },
  { "id": "applications", "name": "Applications", "parent_id": "education_career", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 94 },
  { "id": "work_equipment", "name": "Work Equipment", "parent_id": "education_career", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 95 },

  { "id": "savings_investments", "name": "Savings & Investments", "parent_id": null, "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 100 },
  { "id": "savings", "name": "Savings", "parent_id": "savings_investments", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 101 },
  { "id": "investments", "name": "Investments", "parent_id": "savings_investments", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 102 },
  { "id": "emergency_fund", "name": "Emergency Fund", "parent_id": "savings_investments", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 103 },
  { "id": "debt_repayment", "name": "Debt Repayment", "parent_id": "savings_investments", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 104 },

  { "id": "transfers_internal", "name": "Transfers & Internal", "parent_id": null, "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 110 },
  { "id": "own_account_transfer", "name": "Own Account Transfer", "parent_id": "transfers_internal", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 111 },
  { "id": "cash_withdrawal", "name": "Cash Withdrawal", "parent_id": "transfers_internal", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 112 },
  { "id": "credit_card_payment", "name": "Credit Card Payment", "parent_id": "transfers_internal", "type": "internal", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 113 },

  { "id": "other_review", "name": "Other / Review", "parent_id": null, "type": "review", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 120 },
  { "id": "unknown", "name": "Unknown", "parent_id": "other_review", "type": "review", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 121 },
  { "id": "uncategorized", "name": "Uncategorized", "parent_id": "other_review", "type": "review", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 122 },
  { "id": "one_time_expense", "name": "One-Time Expense", "parent_id": "other_review", "type": "expense", "counts_as_expense": true, "counts_as_income": false, "is_archived": false, "sort_order": 123 },
  { "id": "correction_needed", "name": "Correction Needed", "parent_id": "other_review", "type": "review", "counts_as_expense": false, "counts_as_income": false, "is_archived": false, "sort_order": 124 }
]
```

---

## Dashboard Rules

### Expense Charts

Only include categories where:

```text
counts_as_expense = true
```

Exclude:

```text
Income
Transfers & Internal
Savings
Investments
Emergency Fund
Unknown
Uncategorized
Correction Needed
```

### Income Charts

Only include categories where:

```text
counts_as_income = true
```

### Internal Movement Summary

Internal movements may be shown separately.

Examples:

```text
Own Account Transfer
Cash Withdrawal
Credit Card Payment
Savings
Investments
Emergency Fund
```

They should not distort normal income and expense views.

### Review Summary

The dashboard should always show:

```text
number of unknown transactions
number of uncategorized transactions
number of correction-needed transactions
total amount currently not confidently categorized
```

This keeps data quality visible.

---

## Category Management UI Requirements

The app must allow the user to:

```text
Create parent category
Create subcategory
Rename category
Archive category
Change sort order
Change category type
Set counts_as_expense
Set counts_as_income
```

Restrictions:

```text
Do not allow more than two category levels.
Do not allow deleting categories that are used by transactions.
Archive used categories instead of deleting them.
Do not allow a category to count as both income and expense.
Internal categories should not count as income or expense by default.
Review categories should not count as income or expense by default.
```

---

## Recommended Quick-Pick Categories

To avoid overwhelming the user, show these categories first in dropdowns:

```text
Salary
Rent
Groceries
Eating Out
Subscriptions
Public Transport
Fuel
Fitness
Shopping
Gaming
Savings
Investments
Own Account Transfer
Cash Withdrawal
Unknown
```

All other categories should still be searchable.

---

## Default Categorization Rule Examples

Use these as initial rules.

```json
[
  { "pattern": "GEHALT", "match_type": "contains", "category_id": "salary", "confidence": 0.95 },
  { "pattern": "LOHN", "match_type": "contains", "category_id": "salary", "confidence": 0.95 },

  { "pattern": "MIETE", "match_type": "contains", "category_id": "rent", "confidence": 0.95 },

  { "pattern": "REWE", "match_type": "contains", "category_id": "groceries", "confidence": 0.95 },
  { "pattern": "LIDL", "match_type": "contains", "category_id": "groceries", "confidence": 0.95 },
  { "pattern": "ALDI", "match_type": "contains", "category_id": "groceries", "confidence": 0.95 },
  { "pattern": "EDEKA", "match_type": "contains", "category_id": "groceries", "confidence": 0.95 },

  { "pattern": "NETFLIX", "match_type": "contains", "category_id": "subscriptions", "confidence": 0.95 },
  { "pattern": "SPOTIFY", "match_type": "contains", "category_id": "subscriptions", "confidence": 0.95 },

  { "pattern": "STEAM", "match_type": "contains", "category_id": "gaming", "confidence": 0.90 },
  { "pattern": "PAYPAL *STEAM", "match_type": "contains", "category_id": "gaming", "confidence": 0.90 },

  { "pattern": "DB", "match_type": "contains", "category_id": "public_transport", "confidence": 0.85 },
  { "pattern": "VRR", "match_type": "contains", "category_id": "public_transport", "confidence": 0.90 },
  { "pattern": "DSW21", "match_type": "contains", "category_id": "public_transport", "confidence": 0.90 },

  { "pattern": "ARAL", "match_type": "contains", "category_id": "fuel", "confidence": 0.90 },
  { "pattern": "SHELL", "match_type": "contains", "category_id": "fuel", "confidence": 0.90 },

  { "pattern": "ABHEBUNG", "match_type": "contains", "category_id": "cash_withdrawal", "confidence": 0.90 },
  { "pattern": "CASH WITHDRAWAL", "match_type": "contains", "category_id": "cash_withdrawal", "confidence": 0.90 }
]
```

Important rule:

Do not categorize generic PayPal or Amazon transactions too aggressively.

Bad:

```text
PAYPAL -> Gaming
AMAZON -> Electronics
```

Better:

```text
PAYPAL *STEAM -> Gaming
AMAZON PRIME -> Subscriptions
AMAZON -> Online Shopping with low confidence and needs_review = true
```

---

## Acceptance Criteria

The implementation is correct when:

```text
The default category seed is inserted into the database.
The app supports parent and subcategories.
The app prevents more than two category levels.
Transactions can be assigned to subcategories.
Dashboard expense charts only use counts_as_expense categories.
Dashboard income charts only use counts_as_income categories.
Internal transfers do not distort spending charts.
Unknown and review categories remain visible.
The user can create, rename, archive, and sort categories.
Rules can reference category IDs.
Used categories cannot be deleted, only archived.
```

---

## Claude Code Instruction

Implement this category system as the default foundation for the finance tracker.

Do not overcomplicate the first version.

The correct behavior is:

```text
Use parent categories for overview.
Use subcategories for transaction assignment.
Use internal categories to avoid false spending.
Use review categories to keep data quality visible.
Keep the system editable.
Avoid overly specific categories unless the user explicitly creates them.
```
