export interface BudgetPeriod {
  /** Empty string when the month has no saved period yet. */
  id: string;
  year: number;
  month: number;
  name: string;
  expectedIncome: number;
  plannedSavings: number;
  notes: string | null;
}

export type BudgetStatus = "on_track" | "warning" | "over_budget";

export interface BudgetRow {
  categoryId: string;
  categoryName: string;
  parentId: string | null;
  parentName: string | null;
  budget: number | null;
  spent: number;
  remaining: number | null;
  percentUsed: number | null;
  rolloverEnabled: boolean;
  costBehavior: string;
  expectedByNow: number | null;
  projected: number | null;
  status: BudgetStatus | null;
}

export interface BudgetParentRow {
  categoryId: string;
  categoryName: string;
  budget: number;
  spent: number;
  remaining: number;
  percentUsed: number | null;
  projected: number;
  status: BudgetStatus;
}

export interface BudgetTotals {
  totalBudget: number;
  totalSpent: number;
  totalRemaining: number;
  expectedIncome: number;
  plannedSavings: number;
}

export interface BudgetDataQuality {
  reviewCount: number;
  reviewAmount: number;
}

export interface BudgetView {
  period: BudgetPeriod;
  rows: BudgetRow[];
  parents: BudgetParentRow[];
  totals: BudgetTotals;
  dataQuality: BudgetDataQuality;
}
