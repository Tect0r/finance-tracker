export interface Tag {
  id: string;
  name: string;
  usageCount: number;
}

/** A transaction counted by a budget section, with the reason it counts. */
export interface EnvelopeTx {
  id: string;
  date: string;
  description: string;
  amount: number;
  accountName: string | null;
  categoryName: string | null;
  matchedBy: "category" | "tag" | "both";
  direction: "expense" | "income";
}
