export type AccountType =
  | "checking"
  | "savings"
  | "credit_card"
  | "paypal"
  | "cash"
  | "investment"
  | "other";

export const ACCOUNT_TYPES: AccountType[] = [
  "checking",
  "savings",
  "credit_card",
  "paypal",
  "cash",
  "investment",
  "other",
];

export interface Account {
  id: string;
  type: AccountType;
  name: string;
  currency: string;
  openingBalance: number;
  currentBalance: number;
  includeInSafeToSpend: boolean;
  isArchived: boolean;
  provider: string | null;
  ibanSuffix: string | null;
  icon: string | null;
  colorToken: string | null;
  sortOrder: number;
  transactionCount: number;
  /** Fallback account for new transactions. */
  isDefault: boolean;
  createdAt: string;
  updatedAt: string;
}

export interface NewAccount {
  name: string;
  type: AccountType;
  currency?: string;
  openingBalance?: number;
  currentBalance: number;
  includeInSafeToSpend?: boolean;
  provider?: string | null;
  ibanSuffix?: string | null;
  icon?: string | null;
  colorToken?: string | null;
}

export interface AccountUpdate {
  id: string;
  name: string;
  type: AccountType;
  currentBalance: number;
  includeInSafeToSpend: boolean;
  isArchived: boolean;
  /** undefined = keep stored value; "" = clear. */
  provider?: string;
  ibanSuffix?: string;
  icon?: string;
  colorToken?: string;
}

export type SafeStatus = "ok" | "low" | "negative";

export interface SafeUpcoming {
  name: string;
  expectedDate: string;
  expectedAmount: number;
}

export interface SafeToSpend {
  currentBalance: number;
  upcomingTotal: number;
  plannedSavingsRemaining: number;
  safeToSpend: number;
  horizonDate: string;
  horizonIsNextIncome: boolean;
  status: SafeStatus;
  warningThreshold: number;
  hasAccounts: boolean;
  upcoming: SafeUpcoming[];
}
