export type MatchType = "contains" | "starts_with" | "exact" | "regex";

export const MATCH_TYPES: { value: MatchType; label: string }[] = [
  { value: "contains", label: "contains" },
  { value: "starts_with", label: "starts with" },
  { value: "exact", label: "exact" },
  { value: "regex", label: "regex" },
];

export function matchTypeLabel(value: MatchType): string {
  return MATCH_TYPES.find((m) => m.value === value)?.label ?? value;
}

export type RuleSource = "static" | "user_correction";

export interface Rule {
  id: string;
  pattern: string;
  matchType: MatchType;
  categoryId: string;
  categoryName: string | null;
  priority: number;
  active: boolean;
  note: string | null;
  confidence: number;
  source: RuleSource;
  createdAt: string;
  updatedAt: string;
  tags: string[];
}

export interface NewRule {
  pattern: string;
  matchType: MatchType;
  categoryId: string;
  priority: number;
  note: string | null;
  tags: string[];
}

export interface RuleUpdate {
  id: string;
  pattern: string;
  matchType: MatchType;
  categoryId: string;
  priority: number;
  active: boolean;
  note: string | null;
  tags: string[];
}
