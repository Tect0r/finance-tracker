export interface PaypalMapping {
  date: number | null;
  name: number | null;
  type: number | null;
  status: number | null;
  currency: number | null;
  gross: number | null;
  fee: number | null;
  net: number | null;
  transactionId: number | null;
  relatedTransactionId: number | null;
  balanceImpact: number | null;
  bankReference: number | null;
  description: number | null;
  subject: number | null;
  note: number | null;
  valid: boolean;
  missing: string[];
}

export interface PaypalPreview {
  fileName: string;
  delimiter: string;
  headers: string[];
  rows: string[][];
  totalDataRows: number;
  detected: PaypalMapping;
}

export interface BankRef {
  id: string;
  date: string;
  description: string;
  amount: number;
}

export interface PaypalMatchRow {
  id: string;
  paypalDate: string;
  paypalName: string | null;
  paypalArticleName: string | null;
  paypalType: string | null;
  paypalAmount: number;
  paypalTransactionId: string | null;
  matchStatus: "unmatched" | "candidate" | "matched" | "ignored" | "ambiguous";
  matchConfidence: number;
  matchReason: string;
  /** "bank_reference" (deterministic §9), "fuzzy" (§10), "manual", or "none". */
  matchSource: string;
  matchedTransactionId: string | null;
  bank: BankRef | null;
  /** Merchant extracted from the matched bank row's Verwendungszweck (§6). */
  bankMerchant: string | null;
}

export interface PaypalImportResult {
  importId: string;
  rowCount: number;
  matchedCount: number;
  /** Of matchedCount, how many were deterministic Bankreferenz matches (§9). */
  referenceMatchedCount: number;
  candidateCount: number;
  unmatchedCount: number;
  ambiguousCount: number;
  ignoredCount: number;
  warnings: string[];
  rows: PaypalMatchRow[];
}

export interface PaypalDeleteResult {
  importsDeleted: number;
  transactionsReverted: number;
}
