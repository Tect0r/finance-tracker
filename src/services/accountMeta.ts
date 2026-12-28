import type { Account } from "../types/account";

/** Icons offered for accounts (decorative — the name is always shown too). */
export const ACCOUNT_ICONS = ["🏦", "💳", "🅿️", "💶", "🐖", "📈", "🏠", "👛"] as const;

/** Colour-blind-safe accent palette (Okabe–Ito). Colour is only ever an extra
 * accent next to the account name, never the sole identifier. */
export const ACCOUNT_COLORS: { token: string; hex: string }[] = [
  { token: "blue", hex: "#56B4E9" },
  { token: "orange", hex: "#E69F00" },
  { token: "purple", hex: "#CC79A7" },
  { token: "yellow", hex: "#F0E442" },
  { token: "teal", hex: "#009E73" },
  { token: "gray", hex: "#999999" },
];

export function colorHex(token: string | null | undefined): string | null {
  return ACCOUNT_COLORS.find((c) => c.token === token)?.hex ?? null;
}

/** "🏦 Girokonto" / "Girokonto" — plain text, safe inside <option>. */
export function accountLabel(a: Pick<Account, "name" | "icon">): string {
  return a.icon ? `${a.icon} ${a.name}` : a.name;
}
