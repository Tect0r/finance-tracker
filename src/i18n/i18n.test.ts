import { describe, it, expect } from "vitest";
import { t, setLanguage, getLanguage, messages } from "./index";
import { ACCOUNT_TYPES } from "../types/account";
import { GOAL_TYPES } from "../types/goal";
import { FREQUENCIES, PAYMENT_TYPES } from "../types/plan";

// Enum unions that are rendered via dynamically-built i18n keys. If the backend
// adds a value, t() would silently show the raw key — these tests catch that.
const DYNAMIC_KEYS: [string, readonly string[]][] = [
  ["enums.acct_", ACCOUNT_TYPES],
  ["goals.type_", GOAL_TYPES],
  ["enums.freq_", FREQUENCIES],
  ["enums.pt_", PAYMENT_TYPES],
  ["enums.freq_", ["weekly", "monthly", "quarterly", "yearly", "irregular"]], // RecurringFrequency
  ["enums.cat_", ["income", "expense", "internal", "review"]], // CategoryType
  ["pp.st_", ["matched", "candidate", "ambiguous", "unmatched", "ignored"]], // match statuses
  ["close.status_", ["ok", "over", "under", "not_planned", "needs_review"]], // PlanStatus
  ["txType.", ["income", "expense", "transfer", "unknown"]], // TransactionType
];

describe("t()", () => {
  it("resolves a dotted key and switches language", () => {
    setLanguage("en");
    expect(t("nav.Dashboard")).toBe("Dashboard");
    setLanguage("de");
    expect(t("nav.Dashboard")).toBe("Übersicht");
    setLanguage("en");
  });

  it("falls back to the key itself on a miss", () => {
    expect(t("nope.does.not.exist")).toBe("nope.does.not.exist");
  });

  it("getLanguage reflects the last setLanguage, normalizing unknown to en", () => {
    setLanguage("de");
    expect(getLanguage()).toBe("de");
    setLanguage("en");
    expect(getLanguage()).toBe("en");
    setLanguage("xx"); // unknown → en
    expect(getLanguage()).toBe("en");
  });
});

describe("i18n completeness for dynamic enum keys", () => {
  for (const lang of ["en", "de"] as const) {
    for (const [prefix, values] of DYNAMIC_KEYS) {
      for (const v of values) {
        it(`[${lang}] has a translation for ${prefix}${v}`, () => {
          setLanguage(lang);
          const key = `${prefix}${v}`;
          const result = t(key);
          expect(result, `missing i18n key "${key}" in ${lang}`).not.toBe(key);
          expect(result.length).toBeGreaterThan(0);
        });
      }
    }
  }
});

describe("en/de structural parity", () => {
  it("top-level groups match", () => {
    setLanguage("en");
    const en = messages();
    setLanguage("de");
    const de = messages();
    expect(Object.keys(en).sort()).toEqual(Object.keys(de).sort());
    setLanguage("en");
  });
});
