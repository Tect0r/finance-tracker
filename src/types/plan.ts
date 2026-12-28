// Budget redesign: top-down monthly plan + monthly-close review.

export type PlanStatus = "ok" | "over" | "under" | "not_planned" | "needs_review";

export const FREQUENCIES = ["monthly", "quarterly", "yearly", "irregular"] as const;
export type Frequency = (typeof FREQUENCIES)[number];

export interface PlanPeriod {
  id: string;
  year: number;
  month: number;
  name: string;
  expectedIncome: number;
  notes: string | null;
}

export interface FixedCommitment {
  id: string;
  name: string;
  linkedCategoryId: string | null;
  linkedCategoryName: string | null;
  /** All linked categories (several allowed). */
  categoryIds: string[];
  categoryNames: string[];
  plannedAmount: number;
  dueDay: number | null;
  frequency: string;
  isActive: boolean;
  notes: string | null;
}

export interface SavingsAllocation {
  id: string;
  name: string;
  linkedGoalId: string | null;
  linkedGoalName: string | null;
  linkedCategoryId: string | null;
  linkedCategoryName: string | null;
  categoryIds: string[];
  categoryNames: string[];
  plannedAmount: number;
}

export interface Envelope {
  id: string;
  name: string;
  plannedAmount: number;
  sortOrder: number;
  isBuffer: boolean;
  notes: string | null;
  categoryIds: string[];
  categoryNames: string[];
  tagNames: string[];
  /** Empty = all accounts. */
  accountIds: string[];
  accountNames: string[];
  /** All linked categories are income categories (inflow budget). */
  isIncome: boolean;
}

export const PAYMENT_FREQUENCIES = ["once", "quarterly", "yearly", "custom"] as const;
export const PAYMENT_TYPES = [
  "irregular", "insurance", "subscription", "tax", "membership", "software",
  "car", "health", "education", "savings", "other",
] as const;
export const PAYMENT_STATUSES = ["planned", "paid", "skipped", "cancelled"] as const;

export interface PlannedPayment {
  id: string;
  name: string;
  categoryId: string | null;
  categoryName: string | null;
  categoryIds: string[];
  categoryNames: string[];
  plannedAmount: number;
  dueDate: string;
  frequency: string;
  paymentType: string;
  includeInPlanning: boolean;
  status: string;
  notes: string | null;
}

export interface UpcomingItem {
  id: string;
  name: string;
  plannedAmount: number;
  paymentType: string;
  categoryName: string | null;
  occurrenceDate: string;
  daysUntil: number;
  severity: "overdue" | "urgent" | "soon" | "normal";
  status: string;
}

export interface UpcomingMonthGroup {
  month: string;
  label: string;
  total: number;
  items: UpcomingItem[];
}

export interface UpcomingSummary {
  nextMonthTotal: number;
  nextMonthCount: number;
  next3MonthsTotal: number;
  items: UpcomingItem[];
  byMonth: UpcomingMonthGroup[];
}

export interface PaymentCloseRow {
  id: string;
  name: string;
  categoryName: string | null;
  planned: number;
  actual: number;
  dueDate: string;
  difference: number;
  status: string;
  matchedCount: number;
  found: boolean;
}

export interface MatchCandidate {
  transactionId: string;
  date: string;
  description: string;
  amount: number;
  categoryName: string | null;
  alreadyMatched: boolean;
}

export interface MonthPlan {
  period: PlanPeriod;
  fixedCommitments: FixedCommitment[];
  savings: SavingsAllocation[];
  envelopes: Envelope[];
  plannedPayments: PlannedPayment[];
  fixedTotal: number;
  savingsTotal: number;
  envelopeTotal: number;
  plannedIrregularTotal: number;
  flexibleMoney: number;
  unassignedFlexible: number;
  warnings: string[];
}

export interface CloseSummary {
  expectedIncome: number;
  actualIncome: number;
  incomeDifference: number;
  plannedFixed: number;
  actualFixed: number;
  fixedDifference: number;
  plannedSavings: number;
  actualSavings: number;
  savingsDifference: number;
  plannedIrregular: number;
  actualIrregular: number;
  irregularDifference: number;
  flexiblePlanned: number;
  flexibleSpent: number;
  flexibleRemaining: number;
  totalPlanned: number;
  totalActual: number;
  monthResult: number;
  flexibleMessage: string;
}

export interface FixedCloseRow {
  id: string;
  name: string;
  linkedCategoryId: string | null;
  linkedCategoryName: string | null;
  planned: number;
  actual: number;
  difference: number;
  usagePercent: number | null;
  status: PlanStatus;
}

export interface SavingsCloseRow {
  id: string;
  name: string;
  linkedGoalName: string | null;
  planned: number;
  actual: number;
  difference: number;
  usagePercent: number | null;
  status: PlanStatus;
}

export interface EnvelopeCloseRow {
  id: string;
  name: string;
  isBuffer: boolean;
  categoryNames: string[];
  planned: number;
  spent: number;
  /** Inflow from linked income categories (never counted as spent). */
  received: number;
  isIncome: boolean;
  remaining: number;
  usagePercent: number | null;
  status: PlanStatus;
}

export interface UnplannedRow {
  categoryId: string | null;
  categoryName: string;
  amount: number;
  transactionCount: number;
}

export interface CloseReview {
  month: string;
  periodName: string;
  summary: CloseSummary;
  fixed: FixedCloseRow[];
  savings: SavingsCloseRow[];
  envelopes: EnvelopeCloseRow[];
  plannedPayments: PaymentCloseRow[];
  unplanned: UnplannedRow[];
  reviewTransactionCount: number;
  reviewAmount: number;
  warnings: string[];
  closeNotes: string | null;
  isClosed: boolean;
  closedAt: string | null;
}
