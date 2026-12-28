import type { CategoryType } from "./category";

export type TransactionType = "income" | "expense" | "transfer" | "unknown";

export type PredictionSource =
  | "manual"
  | "rule"
  | "learned_rule"
  | "ml_model"
  | "unknown";

export interface Transaction {
  id: string;
  date: string; // YYYY-MM-DD
  description: string;
  amount: number;
  type: TransactionType;
  categoryId: string | null;
  categoryName: string | null;
  accountName: string | null;
  /** Owning financial account. */
  accountId: string;
  /** Tag names (Slice 5). */
  tags: string[];
  /** Internal-transfer link this transaction belongs to (Umbuchung), if any. */
  transferLinkId: string | null;
  transferPartnerId: string | null;
  transferPartnerAccountId: string | null;
  sourceFile: string | null;
  notes: string | null;
  ignored: boolean;
  // Phase 10 hybrid-categorization fields (populated from Phase 11 onward).
  normalizedDescription: string | null;
  merchantName: string | null;
  predictedCategoryId: string | null;
  predictionSource: PredictionSource;
  predictionConfidence: number;
  needsReview: boolean;
  isUserConfirmed: boolean;
  // PayPal CSV enrichment.
  originalDescription: string | null;
  enrichedDescription: string | null;
  externalSource: string | null;
  externalTransactionId: string | null;
  enrichmentStatus: string;
  enrichmentConfidence: number;
  // Split PayPal enrichment fields (matching-rules update §12).
  paypalArticleName: string | null;
  extractedBankMerchant: string | null;
  paypalRelatedTransactionId: string | null;
  enrichmentReason: string | null;
  createdAt: string;
  updatedAt: string;
}

export interface TransactionFilter {
  month: string | null;
  year: string | null;
  categoryId: string | null;
  txType: TransactionType | null;
  search: string | null;
  onlyUncategorized: boolean;
  onlyNeedsReview: boolean;
  includeIgnored: boolean;
  /** Only transactions carrying this tag (id). */
  tagId?: string | null;
}

export interface NewTransaction {
  date: string; // YYYY-MM-DD
  description: string;
  amount: number;
  categoryId: string | null;
  accountName: string | null;
  accountId?: string | null;
  note: string | null;
}

export interface TransactionUpdate {
  id: string;
  categoryId: string | null;
  note: string | null;
  ignored: boolean;
  /** When true and the category changed, also create a learned rule. */
  createLearnedRule?: boolean;
}

// Re-export for convenience where a category type union is handy.
export type { CategoryType };
