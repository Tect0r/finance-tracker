// Global account view (sidebar selector). `null` = Gesamtübersicht (all accounts).
// Kept module-level so every API wrapper can attach the current scope without
// each page threading it through; App remounts the page area when it changes.

const STORAGE_KEY = "financeTracker.accountScope";

function read(): string | null {
  try {
    const v = localStorage.getItem(STORAGE_KEY);
    return v && v.length > 0 ? v : null;
  } catch {
    return null;
  }
}

let current: string | null = read();

export function getScopeAccountId(): string | null {
  return current;
}

export function setScopeAccountId(id: string | null): void {
  current = id;
  try {
    if (id) localStorage.setItem(STORAGE_KEY, id);
    else localStorage.removeItem(STORAGE_KEY);
  } catch {
    // storage unavailable — the scope just won't survive a restart
  }
}
