import { useCallback } from "react";
import { computeFitWidths, setupStickyScrollbar } from "./tableLayout";

/**
 * Make a `<table>`'s columns resizable by dragging the right edge of each
 * header cell. Returns a `ref` callback to put on the `<table>`.
 *
 * Design notes:
 * - The table keeps its normal auto layout (so it looks unchanged) until the
 *   user actually drags; the first drag "freezes" the current column widths
 *   into a fixed layout, then adjusts the dragged column.
 * - Widths are remembered per `storageKey` in localStorage and re-applied on
 *   mount, so they survive re-renders and app restarts.
 * - The ref callback re-runs whenever the table element mounts; handle creation
 *   is idempotent (guarded by a data flag), so it's safe across re-renders.
 */
export function useResizableColumns(storageKey: string) {
  return useCallback(
    (table: HTMLTableElement | null) => {
      if (!table) return;
      attach(table, storageKey);
      // Add a synced horizontal scrollbar that stays pinned to the bottom of the
      // viewport, so wide tables can be scrolled side-to-side without first
      // scrolling to the (often off-screen) bottom of the table. React 19 calls
      // the returned function to clean up when the table unmounts.
      return setupStickyScrollbar(table);
    },
    [storageKey],
  );
}

const KEY_PREFIX = "colw:";
/** Smallest a column may be dragged, so it never collapses to an unusable sliver. */
const MIN_COL = 56;

function headerCells(table: HTMLTableElement): HTMLTableCellElement[] {
  const row = table.tHead?.rows[0];
  return row ? Array.from(row.cells) : [];
}

/** Sum of the current header-cell widths. */
function totalWidth(cells: HTMLTableCellElement[]): number {
  return cells.reduce((sum, th) => sum + th.getBoundingClientRect().width, 0);
}

/** Pin the table to an exact pixel width so column sizes are honored literally.
 * Without this the table's `min-width: 100%` (needed before freezing) fights a
 * fixed layout: it stretches the table to the container and redistributes width
 * proportionally, so shrinking one column just feeds the others and columns can
 * collapse to a sliver. Pinning the width lets the table scroll horizontally
 * instead. */
function pinTableWidth(table: HTMLTableElement, px: number) {
  table.style.width = `${Math.round(px)}px`;
  table.style.minWidth = "0";
}

function loadWidths(storageKey: string): number[] | null {
  try {
    const raw = localStorage.getItem(KEY_PREFIX + storageKey);
    if (!raw) return null;
    const arr = JSON.parse(raw);
    return Array.isArray(arr) ? arr.map(Number) : null;
  } catch {
    return null;
  }
}

function saveWidths(table: HTMLTableElement, storageKey: string) {
  const widths = headerCells(table).map((th) => Math.round(th.getBoundingClientRect().width));
  try {
    localStorage.setItem(KEY_PREFIX + storageKey, JSON.stringify(widths));
  } catch {
    /* ignore quota / private-mode errors */
  }
}

/** Snapshot the current rendered widths and switch to fixed layout so each
 * column can be sized independently. */
function freeze(table: HTMLTableElement) {
  if (table.dataset.colFrozen === "1") return;
  const cells = headerCells(table);
  const widths = cells.map((th) => th.getBoundingClientRect().width);
  cells.forEach((th, i) => {
    th.style.width = `${Math.round(widths[i])}px`;
  });
  table.style.tableLayout = "fixed";
  pinTableWidth(table, widths.reduce((a, b) => a + b, 0));
  table.classList.add("cols-frozen");
  table.dataset.colFrozen = "1";
}

function attach(table: HTMLTableElement, storageKey: string) {
  const cells = headerCells(table);
  if (cells.length === 0) return;

  // Re-apply saved widths (also marks the table frozen so layout is stable).
  const saved = loadWidths(storageKey);
  if (saved && table.dataset.colRestored !== "1") {
    table.style.tableLayout = "fixed";
    let sum = 0;
    cells.forEach((th, i) => {
      const w = saved[i] != null && saved[i] > 0 ? Math.max(MIN_COL, saved[i]) : null;
      if (w != null) th.style.width = `${w}px`;
      sum += w ?? th.getBoundingClientRect().width;
    });
    pinTableWidth(table, sum);
    table.classList.add("cols-frozen");
    table.dataset.colFrozen = "1";
    table.dataset.colRestored = "1";
  } else if (!saved && table.dataset.colFitted !== "1") {
    // No saved widths yet: size the columns to span exactly the available width
    // so the table fits the screen on first render (no initial horizontal scroll).
    table.dataset.colFitted = "1";
    fitToContainer(table);
  }

  if (table.dataset.colResizable === "1") return; // handles already added
  table.dataset.colResizable = "1";

  cells.forEach((th, index) => {
    // The last column has no right-edge handle (nothing to its right).
    if (index === cells.length - 1) return;
    if (th.querySelector(".col-resizer")) return;
    const handle = document.createElement("div");
    handle.className = "col-resizer";
    handle.addEventListener("pointerdown", (e) => startDrag(e, table, th, storageKey));
    th.appendChild(handle);
  });
}

/** Scale the columns' natural widths so they sum to the container's width,
 * giving content-proportional columns that fill the screen without overflowing.
 * Only shrinks an over-wide table; a table that already fits keeps `width: 100%`
 * (auto layout) so its columns simply stretch to fill. */
function fitToContainer(table: HTMLTableElement) {
  const container = table.closest<HTMLElement>(".table-scroll");
  if (!container) return;
  const cells = headerCells(table);
  if (cells.length === 0) return;
  const avail = container.clientWidth;
  if (avail <= 0) {
    // Not laid out yet — retry after layout.
    requestAnimationFrame(() => fitToContainer(table));
    return;
  }
  const widths = cells.map((th) => th.getBoundingClientRect().width);
  const fitted = computeFitWidths(widths, avail);
  if (!fitted) return; // already fits; let CSS width:100% stretch it

  cells.forEach((th, i) => {
    th.style.width = `${fitted[i]}px`;
  });
  table.style.tableLayout = "fixed";
  pinTableWidth(table, avail);
  table.classList.add("cols-frozen");
  table.dataset.colFrozen = "1";
}

function startDrag(
  e: PointerEvent,
  table: HTMLTableElement,
  th: HTMLTableCellElement,
  storageKey: string,
) {
  e.preventDefault();
  e.stopPropagation();
  freeze(table);
  const startX = e.clientX;
  const startWidth = th.getBoundingClientRect().width;
  const startTableWidth = totalWidth(headerCells(table));
  const prevSelect = document.body.style.userSelect;
  document.body.style.userSelect = "none";
  document.body.style.cursor = "col-resize";

  function onMove(ev: PointerEvent) {
    const next = Math.max(MIN_COL, startWidth + (ev.clientX - startX));
    th.style.width = `${Math.round(next)}px`;
    // Grow/shrink the table by the same delta so this column actually changes
    // size (and the table scrolls) instead of the width being redistributed.
    pinTableWidth(table, startTableWidth + (next - startWidth));
  }
  function onUp() {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    document.body.style.userSelect = prevSelect;
    document.body.style.cursor = "";
    saveWidths(table, storageKey);
  }
  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
}
