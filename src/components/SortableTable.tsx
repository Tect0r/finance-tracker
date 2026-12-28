import { useMemo, useRef, useState } from "react";

export type SortDir = "asc" | "desc";
export interface SortState {
  key: string | null;
  dir: SortDir;
}

type SortValue = string | number | boolean | null | undefined;
type Accessors<T> = Record<string, (item: T) => SortValue>;

/** Compare two sort values; empty/null always sort last. */
function compare(a: SortValue, b: SortValue): number {
  const aEmpty = a == null || a === "";
  const bEmpty = b == null || b === "";
  if (aEmpty && bEmpty) return 0;
  if (aEmpty) return 1;
  if (bEmpty) return -1;
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "boolean" && typeof b === "boolean") {
    return (a ? 1 : 0) - (b ? 1 : 0);
  }
  return String(a).localeCompare(String(b), undefined, { numeric: true });
}

/**
 * Sort a list by clickable column keys. `accessors` maps a column key to the
 * value to sort by. Returns the sorted list, current sort state, and a
 * `requestSort` toggler (same key flips direction).
 */
export function useSortable<T>(
  items: T[],
  accessors: Accessors<T>,
  initial: SortState = { key: null, dir: "asc" },
) {
  const [sort, setSort] = useState<SortState>(initial);
  // Keep accessors out of memo deps (a fresh object each render) via a ref.
  const accessorsRef = useRef(accessors);
  accessorsRef.current = accessors;

  const sorted = useMemo(() => {
    if (!sort.key) return items;
    const acc = accessorsRef.current[sort.key];
    if (!acc) return items;
    const factor = sort.dir === "asc" ? 1 : -1;
    return [...items].sort((a, b) => factor * compare(acc(a), acc(b)));
  }, [items, sort]);

  function requestSort(key: string) {
    setSort((s) =>
      s.key === key
        ? { key, dir: s.dir === "asc" ? "desc" : "asc" }
        : { key, dir: "asc" },
    );
  }

  return { sorted, sort, requestSort };
}

interface SortHeaderProps {
  label: string;
  sortKey: string;
  sort: SortState;
  onSort: (key: string) => void;
  className?: string;
}

/** A `<th>` whose label is a button that sorts by `sortKey`. */
export function SortHeader({
  label,
  sortKey,
  sort,
  onSort,
  className,
}: SortHeaderProps) {
  const active = sort.key === sortKey;
  const arrow = active ? (sort.dir === "asc" ? " ▲" : " ▼") : "";
  return (
    <th className={className} aria-sort={active ? (sort.dir === "asc" ? "ascending" : "descending") : "none"}>
      <button type="button" className="th-sort" onClick={() => onSort(sortKey)}>
        {label}
        <span className="th-sort-arrow">{arrow}</span>
      </button>
    </th>
  );
}
