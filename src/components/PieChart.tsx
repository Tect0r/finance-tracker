import { formatAmount } from "../services/formatters";

export interface PieSlice {
  label: string;
  value: number;
  color: string;
}

interface PieChartProps {
  slices: PieSlice[];
  /** Denominator for percentages; defaults to the sum of slice values. */
  total?: number;
  size?: number;
}

/** Polar → cartesian on a circle of radius `r` centred at (cx, cy). Angles in
 * degrees, 0° at 12 o'clock, growing clockwise. */
function point(cx: number, cy: number, r: number, deg: number): [number, number] {
  const rad = ((deg - 90) * Math.PI) / 180;
  return [cx + r * Math.cos(rad), cy + r * Math.sin(rad)];
}

/** A lightweight SVG pie chart with an amount/percentage legend. Hand-rolled to
 * avoid a chart dependency, matching the other charts in the app. */
export function PieChart({ slices, total, size = 180 }: PieChartProps) {
  const shown = slices.filter((s) => s.value > 0);
  const denom = total ?? shown.reduce((a, s) => a + s.value, 0);
  if (denom <= 0 || shown.length === 0) {
    return <p className="muted">Nothing to allocate yet.</p>;
  }

  const cx = size / 2;
  const cy = size / 2;
  const r = size / 2 - 2;

  let angle = 0;
  const wedges = shown.map((s) => {
    const sweep = (s.value / denom) * 360;
    const start = angle;
    const end = angle + sweep;
    angle = end;
    const [x1, y1] = point(cx, cy, r, start);
    const [x2, y2] = point(cx, cy, r, end);
    const largeArc = sweep > 180 ? 1 : 0;
    // A full single slice (≈360°) needs a circle, not a degenerate arc.
    const d =
      sweep >= 359.999
        ? `M ${cx} ${cy - r} A ${r} ${r} 0 1 1 ${cx - 0.01} ${cy - r} Z`
        : `M ${cx} ${cy} L ${x1} ${y1} A ${r} ${r} 0 ${largeArc} 1 ${x2} ${y2} Z`;
    const pct = (s.value / denom) * 100;
    // Label at the slice centroid (skip slices too thin to fit text).
    const [lx, ly] = point(cx, cy, r * 0.62, (start + end) / 2);
    return { d, color: s.color, label: s.label, pct, value: s.value, lx, ly };
  });

  return (
    <div className="pie-chart">
      <svg viewBox={`0 0 ${size} ${size}`} width={size} height={size} role="img">
        {wedges.map((s, i) => (
          <path key={i} d={s.d} fill={s.color} stroke="var(--color-panel)" strokeWidth="1" />
        ))}
        {wedges.map((s, i) =>
          s.pct >= 5 ? (
            <text
              key={`l${i}`}
              x={s.lx}
              y={s.ly}
              className="pie-slice-label"
              textAnchor="middle"
              dominantBaseline="central"
            >
              <tspan x={s.lx} dy={s.pct >= 12 ? "-0.4em" : "0"}>
                {Math.round(s.pct)}%
              </tspan>
              {s.pct >= 12 && (
                <tspan x={s.lx} dy="1.1em" className="pie-slice-amount">
                  {formatAmount(s.value)}
                </tspan>
              )}
            </text>
          ) : null,
        )}
      </svg>
      <ul className="pie-legend">
        {shown.map((s) => (
          <li key={s.label}>
            <span className="legend-swatch" style={{ background: s.color }} />
            <span className="pie-legend-label">{s.label}</span>
            <span className="pie-legend-value">
              {formatAmount(s.value)}{" "}
              <span className="muted">({Math.round((s.value / denom) * 100)}%)</span>
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}
