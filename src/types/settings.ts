export interface AppSettings {
  currency: string;
  dateFormat: string;
  /** "enriched" (PayPal merchant/article) or "original" (bank Verwendungszweck). */
  descriptionSource: string;
  /** UI language: "en" or "de". */
  language: string;
  /** PayPal fuzzy-matching: max € difference still considered a candidate. */
  fuzzyAmountTolerance: number;
}

export type DescriptionSource = "enriched" | "original";

export const DESCRIPTION_SOURCES: { value: DescriptionSource; label: string }[] = [
  { value: "enriched", label: "PayPal enriched (merchant / article)" },
  { value: "original", label: "Original bank description" },
];

export interface ImportJsonSummary {
  imported: number;
  skipped: number;
}

export const CURRENCIES = ["EUR", "USD", "GBP", "CHF"];
export const DATE_FORMATS = ["DD.MM.YYYY", "YYYY-MM-DD"];
