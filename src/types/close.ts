import type { CategorySpend } from "./report";

export interface OverBudgetRow {
  categoryId: string;
  categoryName: string;
  budget: number;
  spent: number;
  overBy: number;
}

export interface MonthlyCloseSummary {
  month: string;
  incomeTotal: number;
  expenseTotal: number;
  leftoverAmount: number;
  savingsRate: number | null;
  fixedCostTotal: number;
  variableSpendingTotal: number;
  topCategories: CategorySpend[];
  overBudget: OverBudgetRow[];
  reviewTransactionCount: number;
  reviewAmount: number;
  uncategorizedAmount: number;
  isClosed: boolean;
  closedAt: string | null;
  warnings: string[];
}

export type ActionStatus = "open" | "done" | "dismissed";

export interface PlanningAction {
  id: string;
  title: string;
  status: ActionStatus;
  month: string;
}
