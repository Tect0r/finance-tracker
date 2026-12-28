import type { MonthIncomeExpense } from "../types/report";
import { formatAmount } from "../services/formatters";

interface Props {
  data: MonthIncomeExpense[];
}

/**
 * Grouped bar chart of income vs. expenses over the last few months
 * (spec §35.4). Hand-rolled SVG — no chart library — to stay light and local.
 * Income and expenses use the semantic palette colours from spec §36.4.
 */
export function IncomeExpenseChart({ data }: Props) {
  if (data.length === 0) {
    return <p className="muted">No data yet.</p>;
  }

  const groupW = 84;
  const barW = 30;
  const gap = 6;
  const chartH = 150;
  const labelH = 22;
  const padTop = 8;
  const width = data.length * groupW;
  const height = chartH + labelH;
  const max = Math.max(
    1,
    ...data.flatMap((d) => [d.income, d.expenses]),
  );
  const scale = (v: number) => (v / max) * (chartH - padTop);

  return (
    <svg
      className="ie-chart"
      viewBox={`0 0 ${width} ${height}`}
      preserveAspectRatio="xMidYMid meet"
      role="img"
      aria-label="Income versus expenses by month"
    >
      {/* baseline */}
      <line x1={0} y1={chartH} x2={width} y2={chartH} className="axis" />
      {data.map((d, i) => {
        const gx = i * groupW;
        const incH = scale(d.income);
        const expH = scale(d.expenses);
        const cx = gx + (groupW - (barW * 2 + gap)) / 2;
        return (
          <g key={d.month}>
            <rect
              x={cx}
              y={chartH - incH}
              width={barW}
              height={incH}
              fill="#8fd6a4"
              rx={3}
            >
              <title>{`${d.month} income: ${formatAmount(d.income)}`}</title>
            </rect>
            <rect
              x={cx + barW + gap}
              y={chartH - expH}
              width={barW}
              height={expH}
              fill="#ef8f8f"
              rx={3}
            >
              <title>{`${d.month} expenses: ${formatAmount(d.expenses)}`}</title>
            </rect>
            <text
              x={gx + groupW / 2}
              y={chartH + 15}
              textAnchor="middle"
              className="axis-label"
            >
              {d.month.slice(5)}
            </text>
          </g>
        );
      })}
    </svg>
  );
}
