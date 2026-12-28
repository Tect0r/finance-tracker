import { t } from "../../i18n";

/** Parse a decimal text field (accepts comma) into a non-negative number. */
export function parseAmount(raw: string): number | null {
  const n = raw.trim() === "" ? 0 : Number(raw.replace(",", "."));
  return Number.isNaN(n) || n < 0 ? null : n;
}

/** Confirm a destructive delete; returns true to proceed. */
export function confirmDelete(label: string): boolean {
  return window.confirm(`${t("common.deletePrefix")} ${label}?\n\n${t("common.cannotUndo")}`);
}

/** Runs an async action then refreshes; passed from BudgetPage to each section. */
export type Run = (fn: () => Promise<unknown>, message?: string) => Promise<void>;
