/**
 * Display formatters. Currency and date format are configurable from Settings;
 * call `setFormatterConfig` once settings are loaded (and on change).
 */

interface FormatterConfig {
  currency: string; // ISO code, e.g. EUR
  locale: string; // for Intl number formatting
  dateFormat: string; // "DD.MM.YYYY" | "YYYY-MM-DD"
  descriptionSource: string; // "enriched" | "original"
}

const config: FormatterConfig = {
  currency: "EUR",
  locale: "de-DE",
  dateFormat: "DD.MM.YYYY",
  descriptionSource: "enriched",
};

// Currency code -> a sensible formatting locale.
const CURRENCY_LOCALE: Record<string, string> = {
  EUR: "de-DE",
  USD: "en-US",
  GBP: "en-GB",
  CHF: "de-CH",
};

export function setFormatterConfig(
  currency: string,
  dateFormat: string,
  descriptionSource = "enriched",
): void {
  config.currency = currency;
  config.dateFormat = dateFormat;
  config.descriptionSource = descriptionSource;
  config.locale = CURRENCY_LOCALE[currency] ?? "en-US";
}

/** Fields of a transaction needed to derive its displayed description. */
interface DescribableTx {
  description: string;
  originalDescription?: string | null;
  enrichedDescription?: string | null;
  merchantName?: string | null;
  paypalArticleName?: string | null;
  extractedBankMerchant?: string | null;
  externalSource?: string | null;
}

/**
 * The description to show for a transaction, honoring the Settings → Description
 * source choice. For PayPal-enriched rows in "enriched" mode this is the readable
 * PayPal merchant/article; otherwise it's the original bank description.
 */
export function displayDescription(t: DescribableTx): string {
  const original = t.originalDescription || t.description;
  if (config.descriptionSource === "original") return original;
  if (t.externalSource !== "paypal_csv") return original;
  // enrichedDescription is the merchant + Betreff/Hinweis/article combination
  // built at import time; prefer it, then fall back to the individual fields.
  return (
    t.enrichedDescription ||
    t.merchantName ||
    t.paypalArticleName ||
    t.extractedBankMerchant ||
    original
  );
}

export function formatAmount(amount: number): string {
  return new Intl.NumberFormat(config.locale, {
    style: "currency",
    currency: config.currency,
  }).format(amount);
}

/** Format an ISO date (YYYY-MM-DD) per the configured date format. */
export function formatDate(iso: string): string {
  const parts = iso.split("-");
  if (parts.length !== 3) return iso;
  const [y, m, d] = parts;
  return config.dateFormat === "YYYY-MM-DD"
    ? `${y}-${m}-${d}`
    : `${d}.${m}.${y}`;
}

/** Human-readable month label, e.g. "2026-06" -> "June 2026". */
export function formatMonth(yyyymm: string): string {
  const [y, m] = yyyymm.split("-").map(Number);
  if (!y || !m) return yyyymm;
  const date = new Date(y, m - 1, 1);
  return date.toLocaleDateString("en-US", { month: "long", year: "numeric" });
}

/** Current month as "YYYY-MM". */
export function currentMonth(): string {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}

/** Add `delta` calendar months to a "YYYY-MM" string. */
export function addMonths(yyyymm: string, delta: number): string {
  const [y, m] = yyyymm.split("-").map(Number);
  const d = new Date(y, m - 1 + delta, 1);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}`;
}

/** Percent value formatted with no decimals, e.g. 88%. */
export function formatPercent(value: number): string {
  return `${Math.round(value)}%`;
}
