import { describe, it, expect, beforeEach } from "vitest";
import {
  setFormatterConfig,
  displayDescription,
  formatDate,
  formatAmount,
  formatMonth,
  formatPercent,
  addMonths,
  currentMonth,
} from "./formatters";

const paypalRow = {
  description: "1049/PP.3573.PP/. , Ihr Einkauf bei",
  originalDescription: "1049/PP.3573.PP/. , Ihr Einkauf bei",
  enrichedDescription: "Steam Games · Game credit",
  merchantName: "Steam Games",
  paypalArticleName: "Game credit",
  extractedBankMerchant: null,
  externalSource: "paypal_csv",
};

describe("displayDescription", () => {
  beforeEach(() => setFormatterConfig("EUR", "DD.MM.YYYY", "enriched"));

  it("non-PayPal rows always show the original/bank description", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    const t = { description: "REWE SAGT DANKE", originalDescription: "REWE SAGT DANKE", externalSource: null };
    expect(displayDescription(t)).toBe("REWE SAGT DANKE");
  });

  it("PayPal rows in enriched mode prefer the enriched description", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    expect(displayDescription(paypalRow)).toBe("Steam Games · Game credit");
  });

  it("PayPal rows in original mode show the bank description", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "original");
    expect(displayDescription(paypalRow)).toBe("1049/PP.3573.PP/. , Ihr Einkauf bei");
  });

  it("enriched mode falls back through merchant/article/extracted when no enriched text", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    expect(
      displayDescription({
        description: "raw",
        originalDescription: "raw",
        enrichedDescription: null,
        merchantName: "Carla Grewe",
        externalSource: "paypal_csv",
      }),
    ).toBe("Carla Grewe");
  });
});

describe("formatDate", () => {
  it("honors the configured date format", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    expect(formatDate("2026-06-11")).toBe("11.06.2026");
    setFormatterConfig("USD", "YYYY-MM-DD", "enriched");
    expect(formatDate("2026-06-11")).toBe("2026-06-11");
  });
});

describe("formatAmount", () => {
  // Intl output varies by ICU version (grouping/space glyphs), so assert on the
  // currency symbol, sign and digits rather than an exact string.
  it("uses the currency's locale and symbol", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    const eur = formatAmount(1234.5);
    expect(eur).toContain("€");
    expect(eur).toMatch(/1.?234/); // grouped thousands

    setFormatterConfig("USD", "YYYY-MM-DD", "enriched");
    const usd = formatAmount(1234.5);
    expect(usd).toContain("$");
    expect(usd).toContain("1,234.50");
  });

  it("renders negatives with a minus sign", () => {
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
    expect(formatAmount(-5)).toMatch(/-/);
  });

  it("falls back to en-US for an unmapped currency", () => {
    setFormatterConfig("JPY", "YYYY-MM-DD", "enriched");
    // en-US grouping (comma) is the tell that the fallback locale was used.
    expect(formatAmount(1234)).toContain("1,234");
    setFormatterConfig("EUR", "DD.MM.YYYY", "enriched");
  });
});

describe("formatMonth", () => {
  it("renders a human-readable label", () => {
    expect(formatMonth("2026-06")).toBe("June 2026");
    expect(formatMonth("2025-12")).toBe("December 2025");
  });
  it("returns the input unchanged when it isn't YYYY-MM", () => {
    expect(formatMonth("not-a-month")).toBe("not-a-month");
    expect(formatMonth("")).toBe("");
  });
});

describe("formatPercent", () => {
  it("rounds to a whole-number percent", () => {
    expect(formatPercent(88)).toBe("88%");
    expect(formatPercent(87.6)).toBe("88%");
    expect(formatPercent(0)).toBe("0%");
  });
});

describe("addMonths / currentMonth", () => {
  it("rolls over year boundaries", () => {
    expect(addMonths("2026-01", 1)).toBe("2026-02");
    expect(addMonths("2026-12", 1)).toBe("2027-01");
    expect(addMonths("2026-03", -4)).toBe("2025-11");
  });
  it("currentMonth is YYYY-MM", () => {
    expect(currentMonth()).toMatch(/^\d{4}-\d{2}$/);
  });
});
