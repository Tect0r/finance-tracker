// Minimal frontend i18n: a flat module-level current language plus a dotted-path
// lookup `t()`. Components re-render on language change because App keeps the
// language in state and re-renders the tree. Structured content (the Help page)
// reads the full message object via `messages()`.
import { en, type Messages } from "./en";
import { de } from "./de";

export type Lang = "en" | "de";

const DICTS: Record<Lang, Messages> = { en, de };
let current: Lang = "en";

export const LANGUAGES: { value: Lang; label: string }[] = [
  { value: "en", label: "English" },
  { value: "de", label: "Deutsch" },
];

export function setLanguage(lang: string): void {
  current = lang === "de" ? "de" : "en";
}

export function getLanguage(): Lang {
  return current;
}

/** The full message object for the current language (for structured content). */
export function messages(): Messages {
  return DICTS[current];
}

/** Translate a dotted key, e.g. `t("nav.Dashboard")`. Falls back to English,
 * then to the key itself, so a missing translation never blanks the UI. */
export function t(key: string): string {
  const resolve = (dict: Messages): unknown =>
    key.split(".").reduce<unknown>((acc, part) => {
      if (acc && typeof acc === "object" && part in (acc as Record<string, unknown>)) {
        return (acc as Record<string, unknown>)[part];
      }
      return undefined;
    }, dict);
  const value = resolve(DICTS[current]) ?? resolve(DICTS.en);
  if (typeof value !== "string") {
    // A missing key (often a dynamically-built enum key) would silently render
    // as the raw dotted path; surface it loudly in dev so it gets a translation.
    if (import.meta.env?.DEV) console.warn(`[i18n] missing key: ${key}`);
    return key;
  }
  return value;
}
