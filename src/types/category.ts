export type CategoryType = "income" | "expense" | "internal" | "review";

export const CATEGORY_TYPES: CategoryType[] = [
  "income",
  "expense",
  "internal",
  "review",
];

export type CostBehavior =
  | "fixed"
  | "variable"
  | "irregular"
  | "internal"
  | "income"
  | "review";

export const COST_BEHAVIORS: CostBehavior[] = [
  "fixed",
  "variable",
  "irregular",
  "internal",
  "income",
  "review",
];

export type SpendingRole =
  | "need"
  | "want"
  | "goal"
  | "internal"
  | "income"
  | "review";

export const SPENDING_ROLES: SpendingRole[] = [
  "need",
  "want",
  "goal",
  "internal",
  "income",
  "review",
];

export interface Category {
  id: string;
  name: string;
  type: CategoryType;
  parentId: string | null;
  monthlyBudget: number | null;
  description: string | null;
  active: boolean;
  countsAsExpense: boolean;
  countsAsIncome: boolean;
  sortOrder: number;
  costBehavior: CostBehavior;
  spendingRole: SpendingRole;
  isBudgetable: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface NewCategory {
  name: string;
  type: CategoryType;
  parentId: string | null;
  monthlyBudget: number | null;
  description: string | null;
  countsAsExpense?: boolean;
  countsAsIncome?: boolean;
  sortOrder?: number;
  costBehavior?: CostBehavior;
  spendingRole?: SpendingRole;
  isBudgetable?: boolean;
}

export interface CategoryUpdate {
  id: string;
  name: string;
  type: CategoryType;
  parentId: string | null;
  monthlyBudget: number | null;
  description: string | null;
  active: boolean;
  countsAsExpense?: boolean;
  countsAsIncome?: boolean;
  sortOrder?: number;
  costBehavior?: CostBehavior;
  spendingRole?: SpendingRole;
  isBudgetable?: boolean;
}
