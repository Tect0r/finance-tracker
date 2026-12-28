// Layout helpers for data tables, split out of useResizableColumns for clarity
// and unit-testing. `computeFitWidths` is pure; the rest touch the DOM.

/**
 * Scale natural column widths so they sum to `avail` (content-proportional fit).
 * The last column absorbs rounding so the total is exact; every column keeps a
 * 1px floor. Returns `null` when the columns already fit (sum ≤ avail) — the
 * caller should then leave the table at its CSS `width:100%` and not freeze it.
 */
export function computeFitWidths(natural: number[], avail: number): number[] | null {
  if (natural.length === 0 || avail <= 0) return null;
  const total = natural.reduce((a, b) => a + b, 0);
  if (total <= avail + 1) return null; // already fits

  const scale = avail / total;
  const out: number[] = [];
  let acc = 0;
  for (let i = 0; i < natural.length; i++) {
    const w =
      i === natural.length - 1
        ? Math.max(1, avail - acc) // last column absorbs rounding → exact sum
        : Math.max(1, Math.round(natural[i] * scale));
    acc += w;
    out.push(w);
  }
  return out;
}

/** Give every body cell whose text is clipped (ellipsis) a `title` tooltip, so
 * truncated content is still readable on hover. Cells that fit lose their title. */
function addTruncationTitles(table: HTMLTableElement) {
  const cells = table.querySelectorAll<HTMLTableCellElement>("tbody td");
  cells.forEach((td) => {
    if (td.scrollWidth - td.clientWidth > 1) {
      const text = td.textContent ?? "";
      if (text && td.getAttribute("title") !== text) td.setAttribute("title", text);
    } else if (td.hasAttribute("title")) {
      td.removeAttribute("title");
    }
  });
}

/**
 * Create a thin horizontal scrollbar pinned `position: sticky` to the bottom of
 * the scrolling page area that mirrors the `.table-scroll` container's horizontal
 * scroll (so wide tables are scrollable without reaching the off-screen bottom).
 * Also keeps truncation tooltips fresh. Returns a cleanup function.
 */
export function setupStickyScrollbar(table: HTMLTableElement): () => void {
  const container = table.closest<HTMLElement>(".table-scroll");
  if (!container) return () => {};

  // Hide the container's own (often off-screen) horizontal scrollbar so the only
  // bottom scrollbar is the sticky proxy below. Vertical scrolling is untouched;
  // the proxy drives horizontal scroll programmatically via scrollLeft.
  const prevOverflowX = container.style.overflowX;
  container.style.overflowX = "hidden";

  const bar = document.createElement("div");
  bar.className = "h-scrollbar";
  const inner = document.createElement("div");
  inner.className = "h-scrollbar-inner";
  bar.appendChild(inner);
  container.insertAdjacentElement("afterend", bar);

  let syncing = false;
  const onBarScroll = () => {
    if (syncing) return;
    syncing = true;
    container.scrollLeft = bar.scrollLeft;
    syncing = false;
  };
  const onContainerScroll = () => {
    if (syncing) return;
    syncing = true;
    bar.scrollLeft = container.scrollLeft;
    syncing = false;
  };
  bar.addEventListener("scroll", onBarScroll);
  container.addEventListener("scroll", onContainerScroll);

  const update = () => {
    const width = table.scrollWidth;
    inner.style.width = `${width}px`;
    const overflowing = width - container.clientWidth > 1;
    bar.style.display = overflowing ? "block" : "none";
    if (overflowing) bar.scrollLeft = container.scrollLeft;
    addTruncationTitles(table);
  };

  const ro = new ResizeObserver(update);
  ro.observe(container);
  ro.observe(table);
  const mo = new MutationObserver(update);
  mo.observe(table, { childList: true, subtree: true, attributes: true, attributeFilter: ["style"] });
  window.addEventListener("resize", update);
  update();
  const raf = requestAnimationFrame(update);

  return () => {
    cancelAnimationFrame(raf);
    bar.removeEventListener("scroll", onBarScroll);
    container.removeEventListener("scroll", onContainerScroll);
    ro.disconnect();
    mo.disconnect();
    window.removeEventListener("resize", update);
    container.style.overflowX = prevOverflowX;
    bar.remove();
  };
}
