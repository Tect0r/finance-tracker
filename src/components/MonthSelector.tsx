import { addMonths } from "../services/formatters";

const MONTHS = [
  "January", "February", "March", "April", "May", "June",
  "July", "August", "September", "October", "November", "December",
];

interface MonthSelectorProps {
  value: string; // YYYY-MM
  onChange: (month: string) => void;
  /** Known months with data, used to populate the year dropdown. */
  months: string[];
  /** Grey out the month dropdown + prev/next arrows (e.g. the dashboard's
   * whole-year view, where only the year is selectable). */
  disableMonth?: boolean;
}

/** A year dropdown + a month dropdown (with prev/next arrows), producing a
 * `YYYY-MM` value. */
export function MonthSelector({ value, onChange, months, disableMonth = false }: MonthSelectorProps) {
  const [yStr, mStr] = value.split("-");
  const year = Number(yStr);
  const month = Number(mStr); // 1–12

  // Year options: every year present in the data, plus the current value's year
  // and one on either side, newest first.
  const years = Array.from(
    new Set([
      ...months.map((s) => s.slice(0, 4)),
      String(year - 1),
      yStr,
      String(year + 1),
    ]),
  )
    .filter((y) => /^\d{4}$/.test(y))
    .sort()
    .reverse();

  function setYM(y: number, m: number) {
    onChange(`${y}-${String(m).padStart(2, "0")}`);
  }

  return (
    <div className="month-selector">
      <button
        type="button"
        className="btn btn-sm"
        onClick={() => onChange(addMonths(value, -1))}
        aria-label="Previous month"
        disabled={disableMonth}
      >
        ‹
      </button>
      <select
        value={month}
        onChange={(e) => setYM(year, Number(e.target.value))}
        aria-label="Month"
        disabled={disableMonth}
      >
        {MONTHS.map((name, i) => (
          <option key={i} value={i + 1}>
            {name}
          </option>
        ))}
      </select>
      <select
        value={yStr}
        onChange={(e) => setYM(Number(e.target.value), month)}
        aria-label="Year"
      >
        {years.map((y) => (
          <option key={y} value={y}>
            {y}
          </option>
        ))}
      </select>
      <button
        type="button"
        className="btn btn-sm"
        onClick={() => onChange(addMonths(value, 1))}
        aria-label="Next month"
        disabled={disableMonth}
      >
        ›
      </button>
    </div>
  );
}
