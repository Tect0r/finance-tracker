export interface LineSeries {
  name: string;
  color: string;
  /** One value per label; null = no data (the line breaks there). */
  values: (number | null)[];
}

interface Props {
  labels: string[];
  series: LineSeries[];
  /** Format a y value for the tooltip. */
  format?: (v: number) => string;
}

/**
 * Minimal multi-series line chart (hand-rolled SVG, no chart library). Used for
 * the savings-rate trend and the category-spending trend. Null values create a
 * gap rather than dropping to zero.
 */
export function LineChart({ labels, series, format = (v) => v.toFixed(0) }: Props) {
  if (labels.length === 0 || series.length === 0) {
    return <p className="muted">Not enough data yet.</p>;
  }

  const width = Math.max(240, labels.length * 70);
  const chartH = 150;
  const labelH = 22;
  const pad = 10;
  const height = chartH + labelH;

  const all = series.flatMap((s) => s.values.filter((v): v is number => v !== null));
  const rawMax = all.length ? Math.max(...all) : 1;
  const rawMin = all.length ? Math.min(...all, 0) : 0;
  const max = rawMax === rawMin ? rawMax + 1 : rawMax;
  const span = max - rawMin || 1;

  const x = (i: number) =>
    labels.length === 1
      ? width / 2
      : pad + (i * (width - 2 * pad)) / (labels.length - 1);
  const y = (v: number) => chartH - pad - ((v - rawMin) / span) * (chartH - 2 * pad);

  return (
    <div>
      <svg
        className="line-chart"
        viewBox={`0 0 ${width} ${height}`}
        preserveAspectRatio="xMidYMid meet"
        role="img"
        aria-label="Trend chart"
      >
        {rawMin < 0 && (
          <line x1={0} y1={y(0)} x2={width} y2={y(0)} className="axis" />
        )}
        <line x1={0} y1={chartH} x2={width} y2={chartH} className="axis" />

        {series.map((s) => {
          // Split into continuous segments around nulls.
          const segments: { i: number; v: number }[][] = [];
          let current: { i: number; v: number }[] = [];
          s.values.forEach((v, i) => {
            if (v === null) {
              if (current.length) segments.push(current);
              current = [];
            } else {
              current.push({ i, v });
            }
          });
          if (current.length) segments.push(current);

          return (
            <g key={s.name}>
              {segments.map((seg, si) => (
                <polyline
                  key={si}
                  fill="none"
                  stroke={s.color}
                  strokeWidth={2}
                  points={seg.map((p) => `${x(p.i)},${y(p.v)}`).join(" ")}
                />
              ))}
              {s.values.map((v, i) =>
                v === null ? null : (
                  <circle key={i} cx={x(i)} cy={y(v)} r={3} fill={s.color}>
                    <title>{`${labels[i]} · ${s.name}: ${format(v)}`}</title>
                  </circle>
                ),
              )}
            </g>
          );
        })}

        {labels.map((m, i) => (
          <text
            key={m}
            x={x(i)}
            y={chartH + 15}
            textAnchor="middle"
            className="axis-label"
          >
            {m.slice(5)}
          </text>
        ))}
      </svg>

      {series.length > 1 && (
        <ul className="chart-legend">
          {series.map((s) => (
            <li key={s.name}>
              <span className="legend-swatch" style={{ background: s.color }} />
              {s.name}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
