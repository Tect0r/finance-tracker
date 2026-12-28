export interface MonthlyOverview {
  month: string;
  income: number;
  expenses: number; // positive
  net: number;
  savingsRate: number | null; // null = N/A
  transactionCount: number;
  uncategorizedCount: number;
}

export interface CategorySpend {
  categoryId: string | null;
  categoryName: string;
  amount: number; // positive spend
}

export interface CategoryBreakdownRow {
  categoryId: string | null;
  categoryName: string;
  amount: number;
  prevAmount: number;
  percentOfExpenses: number;
  budget: number | null;
  remaining: number | null;
}

export interface MerchantRow {
  description: string;
  total: number;
  count: number;
}

export interface RecurringRow {
  description: string;
  estimatedAmount: number; // positive
  occurrences: number;
  months: number;
  lastOccurrence: string;
  frequency: string;
}

export interface MonthNet {
  month: string;
  net: number;
}

export interface MonthIncomeExpense {
  month: string;
  income: number;
  expenses: number; // positive
  balance: number;
}

export interface ExpenseSlice {
  categoryId: string | null;
  categoryName: string;
  amount: number; // positive spend
  percent: number;
}

export interface ExpenseGroupRow {
  categoryId: string;
  categoryName: string;
  amount: number;
  count: number;
  /** True when the row drills into child categories; false → straight to transactions. */
  hasChildren: boolean;
}

export interface LargestTx {
  id: string;
  date: string;
  description: string;
  amount: number;
  categoryName: string | null;
  predictionSource: string;
  isUserConfirmed: boolean;
}

export interface ReviewSummary {
  total: number;
  unknown: number;
  uncategorized: number;
  correctionNeeded: number;
  uncertainAmount: number;
}

export interface PlanningSummary {
  fixedCostTotal: number;
  variableSpendingTotal: number;
  irregularTotal: number;
  incomeTotal: number;
  incomeIsEstimated: boolean;
  incomeIncomplete: boolean;
  fixedCostRatio: number | null;
  plannedSavings: number;
  moneyToLiveOn: number;
  weeklyAvailable: number;
  dailyAvailable: number | null;
}

export interface Dashboard {
  overview: MonthlyOverview;
  topCategories: CategorySpend[];
  recurring: RecurringRow[];
  review: ReviewSummary;
  incomeExpense: MonthIncomeExpense[];
  expenseBreakdown: ExpenseSlice[];
  largest: LargestTx[];
  planning: PlanningSummary;
}

/** Whole-year dashboard: the year-meaningful subset of the dashboard. */
export interface YearDashboard {
  overview: MonthlyOverview; // overview.month carries the "YYYY" string
  review: ReviewSummary;
  topCategories: CategorySpend[];
  incomeExpense: MonthIncomeExpense[];
  expenseBreakdown: ExpenseSlice[];
  largest: LargestTx[];
}

export interface MonthSavings {
  month: string;
  savingsRate: number | null;
}

export interface CategoryTrendSeries {
  categoryId: string;
  categoryName: string;
  values: number[];
}

export interface CategoryTrend {
  months: string[];
  series: CategoryTrendSeries[];
}

export interface UnusualRow {
  id: string;
  date: string;
  description: string;
  amount: number;
  categoryName: string | null;
  typicalAmount: number;
}
