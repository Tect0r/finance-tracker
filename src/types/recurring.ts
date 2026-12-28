export type RecurringStatus = "candidate" | "confirmed" | "ignored" | "ended";
export type RecurringFrequency =
  | "weekly"
  | "monthly"
  | "quarterly"
  | "yearly"
  | "irregular";

export interface RecurringPayment {
  id: string;
  merchantName: string;
  normalizedDescription: string;
  categoryId: string | null;
  categoryName: string | null;
  averageAmount: number;
  frequency: RecurringFrequency;
  nextExpectedDate: string | null;
  status: RecurringStatus;
  includeInPlanning: boolean;
  firstSeenDate: string | null;
  lastSeenDate: string | null;
  monthlyCost: number;
  yearlyCost: number;
}

export type UpcomingStatus = "planned" | "paid" | "skipped" | "ignored";

export interface UpcomingPayment {
  id: string;
  recurringPaymentId: string | null;
  name: string;
  categoryId: string | null;
  categoryName: string | null;
  expectedAmount: number;
  expectedDate: string;
  status: UpcomingStatus;
  accountId: string | null;
}
