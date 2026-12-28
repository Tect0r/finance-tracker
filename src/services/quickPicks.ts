/**
 * User-customizable "Quick pick" category list shown at the top of every
 * category dropdown (CategorySelect). Stored per-machine in localStorage so the
 * user can tailor which categories are one-click reachable when categorizing
 * transactions. Falls back to the spec's recommended set when unset.
 */

const STORAGE_KEY = "quickPickCategoryIds";

/** Spec-recommended defaults (stable category ids), in display order. */
export const DEFAULT_QUICK_PICK_IDS = [
  "salary",
  "rent",
  "groceries",
  "eating_out",
  "subscriptions",
  "public_transport",
  "fuel",
  "fitness",
  "shopping",
  "gaming",
  "savings",
  "investments",
  "own_account_transfer",
  "cash_withdrawal",
  "unknown",
];

/** Whether the user has saved a custom quick-pick list. */
export function hasCustomQuickPicks(): boolean {
  try {
    return localStorage.getItem(STORAGE_KEY) != null;
  } catch {
    return false;
  }
}

/** The current quick-pick ids (custom list, or the defaults). */
export function getQuickPickIds(): string[] {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (!raw) return DEFAULT_QUICK_PICK_IDS;
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr.map(String) : DEFAULT_QUICK_PICK_IDS;
  } catch {
    return DEFAULT_QUICK_PICK_IDS;
  }
}

/** Save a custom ordered quick-pick list. */
export function setQuickPickIds(ids: string[]): void {
  try {
    localStorage.setItem(STORAGE_KEY, JSON.stringify(ids));
  } catch {
    /* ignore quota / private-mode errors */
  }
}

/** Forget the custom list and revert to the defaults. */
export function resetQuickPickIds(): void {
  try {
    localStorage.removeItem(STORAGE_KEY);
  } catch {
    /* ignore */
  }
}
