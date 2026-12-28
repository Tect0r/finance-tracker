export type GoalType =
  | "emergency_fund"
  | "savings"
  | "investment"
  | "debt_repayment"
  | "custom";

export const GOAL_TYPES: GoalType[] = [
  "emergency_fund",
  "savings",
  "investment",
  "debt_repayment",
  "custom",
];

export const GOAL_TYPE_LABELS: Record<GoalType, string> = {
  emergency_fund: "Emergency fund",
  savings: "Savings",
  investment: "Investment",
  debt_repayment: "Debt repayment",
  custom: "Custom",
};

export interface FinancialGoal {
  id: string;
  name: string;
  goalType: GoalType;
  targetAmount: number;
  currentAmount: number;
  monthlyContribution: number;
  linkedCategoryId: string | null;
  linkedCategoryName: string | null;
  targetDate: string | null;
  isActive: boolean;
  progressPercent: number;
  remainingAmount: number;
  monthsRemaining: number | null;
  projectedCompletionDate: string | null;
}

export interface NewGoal {
  name: string;
  goalType: GoalType;
  targetAmount: number;
  currentAmount?: number;
  monthlyContribution?: number;
  linkedCategoryId?: string | null;
  targetDate?: string | null;
}

export interface GoalUpdate {
  id: string;
  name: string;
  goalType: GoalType;
  targetAmount: number;
  currentAmount: number;
  monthlyContribution: number;
  linkedCategoryId?: string | null;
  targetDate?: string | null;
  isActive: boolean;
}
