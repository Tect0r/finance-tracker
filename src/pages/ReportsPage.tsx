import { useEffect, useState } from "react";
import { reportsApi, transactionsApi } from "../services/api";
import {
  currentMonth,
  formatAmount,
  formatDate,
  formatMonth,
  formatPercent,
} from "../services/formatters";
import { MonthSelector } from "../components/MonthSelector";
import { PageHeader } from "../components/PageHeader";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { t } from "../i18n";
import type {
  CategoryBreakdownRow,
  MerchantRow,
  MonthlyOverview,
  MonthNet,
  RecurringRow,
} from "../types/report";

export function ReportsPage() {
  const breakdownRef = useResizableColumns("reports-breakdown");
  const merchantsRef = useResizableColumns("reports-merchants");
  const recurringRef = useResizableColumns("reports-recurring");
  const [months, setMonths] = useState<string[]>([]);
  const [month, setMonth] = useState<string>(currentMonth());
  const [overview, setOverview] = useState<MonthlyOverview | null>(null);
  const [breakdown, setBreakdown] = useState<CategoryBreakdownRow[]>([]);
  const [merchants, setMerchants] = useState<MerchantRow[]>([]);
  const [recurring, setRecurring] = useState<RecurringRow[]>([]);
  const [netByMonth, setNetByMonth] = useState<MonthNet[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    transactionsApi
      .months()
      .then((m) => {
        setMonths(m);
        if (m.length > 0) setMonth(m[0]);
      })
      .catch((e) => setError(String(e)));
    reportsApi.recurring(10).then(setRecurring).catch(() => {});
    reportsApi.netByMonth(12).then(setNetByMonth).catch(() => {});
  }, []);

  useEffect(() => {
    Promise.all([
      reportsApi.monthlyOverview(month),
      reportsApi.categoryBreakdown(month),
      reportsApi.topDescriptions(month, 10),
    ])
      .then(([o, b, m]) => {
        setOverview(o);
        setBreakdown(b);
        setMerchants(m);
        setError(null);
      })
      .catch((e) => setError(String(e)));
  }, [month]);

  const maxSpend = Math.max(1, ...breakdown.map((r) => r.amount));

  return (
    <div className="page">
      <PageHeader title={t("nav.Reports")}>
        <MonthSelector value={month} onChange={setMonth} months={months} />
      </PageHeader>

      {error && <p className="form-error">{error}</p>}

      {overview && (
        <section className="panel">
          <h2>Monthly Summary — {formatMonth(month)}</h2>
          <div className="cards">
            <div className="card">
              <span className="card-label">{t("dash.income")}</span>
              <span className="card-value amount-pos">
                {formatAmount(overview.income)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{t("dash.expenses")}</span>
              <span className="card-value amount-neg">
                {formatAmount(-overview.expenses)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{t("reports.netBalance")}</span>
              <span
                className={`card-value ${
                  overview.net < 0 ? "amount-neg" : "amount-pos"
                }`}
              >
                {formatAmount(overview.net)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{t("dash.savingsRate")}</span>
              <span className="card-value">
                {overview.savingsRate === null
                  ? t("reports.na")
                  : formatPercent(overview.savingsRate)}
              </span>
            </div>
          </div>
        </section>
      )}

      <section className="panel">
        <h2>Spending by Category</h2>
        {breakdown.length === 0 ? (
          <p className="muted">{t("reports.noSpending")}</p>
        ) : (
          <table className="data-table" ref={breakdownRef}>
            <thead>
              <tr>
                <th>{t("reports.colCategory")}</th>
                <th>{t("reports.colSpending")}</th>
                <th className="num">{t("reports.colAmount")}</th>
                <th className="num">{t("reports.colPctExpenses")}</th>
                <th className="num">{t("reports.colVsPrev")}</th>
                <th className="num">{t("reports.colBudget")}</th>
                <th className="num">{t("reports.colRemaining")}</th>
              </tr>
            </thead>
            <tbody>
              {breakdown.map((r) => {
                const diff = r.amount - r.prevAmount;
                return (
                  <tr key={r.categoryId ?? "none"}>
                    <td>{r.categoryName}</td>
                    <td className="bar-cell">
                      <div className="bar-track">
                        <div
                          className="bar-fill"
                          style={{ width: `${(r.amount / maxSpend) * 100}%` }}
                        />
                      </div>
                    </td>
                    <td className="num">{formatAmount(r.amount)}</td>
                    <td className="num">{formatPercent(r.percentOfExpenses)}</td>
                    <td
                      className={`num ${diff > 0 ? "amount-neg" : "amount-pos"}`}
                    >
                      {diff >= 0 ? "+" : ""}
                      {formatAmount(diff)}
                    </td>
                    <td className="num">
                      {r.budget !== null ? formatAmount(r.budget) : "—"}
                    </td>
                    <td
                      className={`num ${
                        r.remaining !== null && r.remaining < 0
                          ? "amount-neg"
                          : ""
                      }`}
                    >
                      {r.remaining !== null ? formatAmount(r.remaining) : "—"}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        )}
      </section>

      <div className="dashboard-grid">
        <section className="panel">
          <h2>Top Merchants</h2>
          {merchants.length === 0 ? (
            <p className="muted">{t("reports.noSpending")}</p>
          ) : (
            <table className="data-table" ref={merchantsRef}>
              <thead>
                <tr>
                  <th>{t("reports.colDescription")}</th>
                  <th className="num">{t("reports.colTotal")}</th>
                  <th className="num">{t("reports.colCount")}</th>
                </tr>
              </thead>
              <tbody>
                {merchants.map((m) => (
                  <tr key={m.description}>
                    <td>{m.description}</td>
                    <td className="num">{formatAmount(m.total)}</td>
                    <td className="num">{m.count}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>

        <section className="panel">
          <h2>Recurring Payments</h2>
          {recurring.length === 0 ? (
            <p className="muted">{t("reports.noneDetected")}</p>
          ) : (
            <table className="data-table" ref={recurringRef}>
              <thead>
                <tr>
                  <th>{t("reports.colDescription")}</th>
                  <th className="num">{t("reports.colEstAmount")}</th>
                  <th>{t("reports.colFrequency")}</th>
                  <th className="num">{t("reports.colLastSeen")}</th>
                </tr>
              </thead>
              <tbody>
                {recurring.map((r) => (
                  <tr key={r.description}>
                    <td>{r.description}</td>
                    <td className="num">{formatAmount(r.estimatedAmount)}</td>
                    <td>
                      {t(`enums.freq_${r.frequency}`)} ({r.months} {t("reports.moShort")})
                    </td>
                    <td className="num">{formatDate(r.lastOccurrence)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </section>
      </div>

      {netByMonth.length > 1 && (
        <section className="panel">
          <h2>Balance Trend</h2>
          <NetChart data={netByMonth} />
        </section>
      )}
    </div>
  );
}

/** Minimal inline SVG line chart for net balance over months. */
function NetChart({ data }: { data: MonthNet[] }) {
  const width = 640;
  const height = 160;
  const pad = 28;
  const values = data.map((d) => d.net);
  const min = Math.min(0, ...values);
  const max = Math.max(0, ...values);
  const range = max - min || 1;
  const stepX = (width - pad * 2) / Math.max(1, data.length - 1);

  const x = (i: number) => pad + i * stepX;
  const y = (v: number) => height - pad - ((v - min) / range) * (height - pad * 2);
  const zeroY = y(0);

  const points = data.map((d, i) => `${x(i)},${y(d.net)}`).join(" ");

  return (
    <svg className="net-chart" viewBox={`0 0 ${width} ${height}`} role="img">
      <line x1={pad} y1={zeroY} x2={width - pad} y2={zeroY} className="axis" />
      <polyline points={points} className="net-line" fill="none" />
      {data.map((d, i) => (
        <g key={d.month}>
          <circle cx={x(i)} cy={y(d.net)} r={3} className="net-dot" />
          <text x={x(i)} y={height - 8} textAnchor="middle" className="axis-label">
            {d.month.slice(2)}
          </text>
        </g>
      ))}
    </svg>
  );
}
