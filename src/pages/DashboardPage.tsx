import { useEffect, useState } from "react";
import {
  accountsApi,
  categoriesApi,
  closeApi,
  goalsApi,
  paymentsApi,
  reportsApi,
  transactionsApi,
} from "../services/api";
import { formatAmount, formatDate, formatPercent } from "../services/formatters";
import { MonthSelector } from "../components/MonthSelector";
import { PageHeader } from "../components/PageHeader";
import { IncomeExpenseChart } from "../components/IncomeExpenseChart";
import { LineChart, type LineSeries } from "../components/LineChart";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { t as tr } from "../i18n";
import type {
  CategoryTrend,
  Dashboard,
  ExpenseGroupRow,
  LargestTx,
  MonthSavings,
  ReviewSummary,
  UnusualRow,
  YearDashboard,
} from "../types/report";
import type { Category } from "../types/category";
import type { SafeToSpend } from "../types/account";
import type { FinancialGoal } from "../types/goal";
import type { UpcomingSummary } from "../types/plan";
import type { PlanningAction } from "../types/close";
import type { Section } from "../components/Navigation";

const TREND_COLORS = ["#9fc5e8", "#76a5af", "#f2c879", "#8fd6a4", "#ef8f8f", "#45818e"];
const DEFAULT_TREND = ["groceries", "eating out", "subscriptions", "shopping"];

interface DashboardPageProps {
  onNavigate?: (section: Section) => void;
}

/** Short label for a prediction source, shown on the largest-expenses table. */
function sourceLabel(source: string): string {
  switch (source) {
    case "manual":
      return "manual";
    case "rule":
      return "rule";
    case "learned_rule":
      return "learned";
    case "ml_model":
      return "ML";
    default:
      return "unknown";
  }
}

export function DashboardPage({ onNavigate }: DashboardPageProps) {
  const drillTxRef = useResizableColumns("dashboard-drill-tx");
  const drillGroupRef = useResizableColumns("dashboard-drill-group");
  const [months, setMonths] = useState<string[]>([]);
  const [month, setMonth] = useState<string>("");
  // Month vs. whole-year view.
  const [view, setView] = useState<"month" | "year">("month");
  const [year, setYear] = useState<string>("");
  const [yearData, setYearData] = useState<YearDashboard | null>(null);
  const [data, setData] = useState<Dashboard | null>(null);
  const [savings, setSavings] = useState<MonthSavings[]>([]);
  const [unusual, setUnusual] = useState<UnusualRow[]>([]);
  const [safe, setSafe] = useState<SafeToSpend | null>(null);
  const [emergencyFund, setEmergencyFund] = useState<FinancialGoal | null>(null);
  const [openActions, setOpenActions] = useState<PlanningAction[]>([]);
  const [upcoming, setUpcoming] = useState<UpcomingSummary | null>(null);
  // Largest-expenses drill-down: All categories → parent group → category → txns.
  const [expenseGroups, setExpenseGroups] = useState<ExpenseGroupRow[]>([]);
  const [drillTx, setDrillTx] = useState<LargestTx[]>([]);
  const [drillParentId, setDrillParentId] = useState<string | null>(null);
  const [drillParentName, setDrillParentName] = useState<string>("");
  const [drillCatId, setDrillCatId] = useState<string | null>(null);
  const [drillCatName, setDrillCatName] = useState<string>("");
  const [includeInternal, setIncludeInternal] = useState(false);
  const [categories, setCategories] = useState<Category[]>([]);
  const [selectedCats, setSelectedCats] = useState<string[]>([]);
  const [trend, setTrend] = useState<CategoryTrend | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [loading, setLoading] = useState(true);

  useEffect(() => {
    transactionsApi
      .months()
      .then((m) => {
        setMonths(m);
        setMonth(m.length > 0 ? m[0] : ""); // most recent month with data
        setYear(m.length > 0 ? m[0].slice(0, 4) : ""); // most recent year with data
      })
      .catch((e) => setError(String(e)));

    categoriesApi
      .list()
      .then((cats) => {
        setCategories(cats);
        // Default trend selection: the spec's suggested categories, if present.
        const defaults = cats
          .filter((c) => DEFAULT_TREND.includes(c.name.toLowerCase()))
          .map((c) => c.id);
        setSelectedCats(defaults);
      })
      .catch(() => {});

    goalsApi
      .list()
      .then((gs) => {
        const ef = gs.find((g) => g.goalType === "emergency_fund" && g.isActive);
        setEmergencyFund(ef ?? null);
      })
      .catch(() => {});

    closeApi.listOpenActions().then(setOpenActions).catch(() => {});

    paymentsApi.upcoming(3).then(setUpcoming).catch(() => {});
  }, []);

  async function completeAction(id: string) {
    try {
      await closeApi.setActionStatus(id, "done");
      setOpenActions((prev) => prev.filter((a) => a.id !== id));
    } catch {
      // ignore; will refresh on next load
    }
  }

  // The active reporting period: a month ("YYYY-MM") or a year ("YYYY").
  const period = view === "year" ? year : month;

  useEffect(() => {
    if (view === "year") {
      if (!year) {
        setLoading(false);
        return;
      }
      setLoading(true);
      Promise.all([reportsApi.dashboardYear(year), reportsApi.savingsTrend(12)])
        .then(([yd, s]) => {
          setYearData(yd);
          setSavings(s);
          setError(null);
        })
        .catch((e) => setError(String(e)))
        .finally(() => setLoading(false));
      return;
    }
    if (!month) {
      setLoading(false);
      return;
    }
    setLoading(true);
    Promise.all([
      reportsApi.dashboard(month),
      reportsApi.savingsTrend(6),
      reportsApi.unusualSpending(month),
      accountsApi.safeToSpend(month),
    ])
      .then(([d, s, u, st]) => {
        setData(d);
        setSavings(s);
        setUnusual(u);
        setSafe(st);
        setError(null);
      })
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  }, [view, month, year]);

  // Reset the largest-expenses drill-down when the period changes.
  useEffect(() => {
    setDrillParentId(null);
    setDrillParentName("");
    setDrillCatId(null);
    setDrillCatName("");
  }, [period]);

  // Largest-expenses drill-down: group overview / child categories / txns.
  useEffect(() => {
    if (!period) {
      setExpenseGroups([]);
      setDrillTx([]);
      return;
    }
    if (drillCatId) {
      reportsApi
        .largestExpenses(period, null, drillCatId, includeInternal, 50)
        .then(setDrillTx)
        .catch(() => setDrillTx([]));
    } else {
      reportsApi
        .expenseGroups(period, drillParentId, includeInternal)
        .then(setExpenseGroups)
        .catch(() => setExpenseGroups([]));
    }
  }, [period, drillParentId, drillCatId, includeInternal]);

  function drillInto(row: ExpenseGroupRow) {
    if (row.hasChildren) {
      setDrillParentId(row.categoryId);
      setDrillParentName(row.categoryName);
      setDrillCatId(null);
      setDrillCatName("");
    } else {
      setDrillCatId(row.categoryId);
      setDrillCatName(row.categoryName);
    }
  }
  function drillToTop() {
    setDrillParentId(null);
    setDrillParentName("");
    setDrillCatId(null);
    setDrillCatName("");
  }
  function drillToParent() {
    setDrillCatId(null);
    setDrillCatName("");
  }

  useEffect(() => {
    if (selectedCats.length === 0) {
      setTrend(null);
      return;
    }
    reportsApi
      .categoryTrend(selectedCats, view === "year" ? 12 : 6)
      .then(setTrend)
      .catch(() => setTrend(null));
  }, [selectedCats, view]);

  function toggleCat(id: string) {
    setSelectedCats((prev) =>
      prev.includes(id) ? prev.filter((c) => c !== id) : [...prev, id],
    );
  }

  // View-aware data: month dashboard or whole-year dashboard.
  const isYear = view === "year";
  const ready = isYear ? !!yearData : !!data;
  const hasPeriod = isYear ? !!year : !!month;
  const o = isYear ? yearData?.overview : data?.overview;
  const review: ReviewSummary = (isYear ? yearData?.review : data?.review) ?? {
    total: 0,
    unknown: 0,
    uncategorized: 0,
    correctionNeeded: 0,
    uncertainAmount: 0,
  };
  const incomeExpense = (isYear ? yearData?.incomeExpense : data?.incomeExpense) ?? [];
  const expenseBreakdown =
    (isYear ? yearData?.expenseBreakdown : data?.expenseBreakdown) ?? [];
  const breakdownMax = Math.max(1, ...expenseBreakdown.map((c) => c.amount));

  return (
    <div className="page">
      <PageHeader title={tr("nav.Dashboard")}>
        <div className="view-toggle" role="group" aria-label="Dashboard period">
          <button
            type="button"
            className={`btn btn-sm${isYear ? "" : " btn-primary"}`}
            onClick={() => setView("month")}
          >
            {tr("dash.month")}
          </button>
          <button
            type="button"
            className={`btn btn-sm${isYear ? " btn-primary" : ""}`}
            onClick={() => setView("year")}
          >
            {tr("dash.year")}
          </button>
        </div>
        {isYear ? (
          <MonthSelector
            value={`${year}-01`}
            onChange={(m) => setYear(m.slice(0, 4))}
            months={months}
            disableMonth
          />
        ) : (
          <MonthSelector value={month} onChange={setMonth} months={months} />
        )}
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => onNavigate?.("Import")}
        >
          {tr("dash.importStatement")}
        </button>
      </PageHeader>

      {error && <p className="form-error">{error}</p>}

      {!hasPeriod && !loading ? (
        <div className="placeholder-note">
          <p>{tr("dash.noTransactions")}</p>
          <p className="muted">{tr("dash.noTransactionsHint")}</p>
        </div>
      ) : loading && !ready ? (
        <p className="muted">Loading…</p>
      ) : o && ready ? (
        <>
          <div className="cards">
            <div className="card">
              <span className="card-label">{tr("dash.income")}</span>
              <span className="card-value amount-pos">
                {formatAmount(o.income)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{tr("dash.expenses")}</span>
              <span className="card-value amount-neg">
                {formatAmount(-o.expenses)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{tr("dash.balance")}</span>
              <span
                className={`card-value ${o.net < 0 ? "amount-neg" : "amount-pos"}`}
              >
                {formatAmount(o.net)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{tr("dash.savingsRate")}</span>
              <span className="card-value">
                {o.savingsRate === null
                  ? tr("dash.noIncomeData")
                  : formatPercent(o.savingsRate)}
              </span>
            </div>
            <button
              type="button"
              className="card card-action"
              onClick={() => onNavigate?.("Review")}
              title="Open the review queue"
            >
              <span className="card-label">{tr("dash.needsReview")}</span>
              <span className="card-value">
                {review.total}
                <span className="card-unit">
                  {" "}
                  transaction{review.total === 1 ? "" : "s"}
                </span>
              </span>
              {review.total > 0 && (
                <span className="card-subtext">
                  {review.unknown} {tr("dash.reviewUnknown")} · {review.uncategorized}{" "}
                  {tr("dash.reviewUncategorized")} · {review.correctionNeeded}{" "}
                  {tr("dash.reviewCorrectionNeeded")}
                </span>
              )}
              {review.uncertainAmount > 0 && (
                <span className="card-subtext">
                  {formatAmount(review.uncertainAmount)} {tr("dash.notConfidentlyCategorized")}
                </span>
              )}
            </button>
          </div>

          {!isYear && data && data.planning.incomeIncomplete && (
            <p className="banner-warn">
              Income data incomplete. Planning numbers may be inaccurate.
            </p>
          )}
          {!isYear && data && (
          <h2 className="dash-section">{tr("dash.planning")}</h2>
          )}
          {!isYear && data && (
          <div className="cards">
            {safe?.hasAccounts && (
              <button
                type="button"
                className="card card-action"
                onClick={() => onNavigate?.("Accounts")}
                title="See the safe-to-spend breakdown"
              >
                <span className="card-label">{tr("dash.safeToSpend")}</span>
                <span
                  className={`card-value ${
                    safe.status === "negative"
                      ? "amount-neg"
                      : safe.status === "low"
                        ? "budget-warning"
                        : "amount-pos"
                  }`}
                >
                  {formatAmount(safe.safeToSpend)}
                </span>
                <span className="card-subtext">
                  until {formatDate(safe.horizonDate)} · after{" "}
                  {formatAmount(safe.upcomingTotal)} upcoming
                </span>
              </button>
            )}
            <div className="card">
              <span className="card-label">{tr("dash.fixedCosts")}</span>
              <span className="card-value amount-neg">
                {formatAmount(data.planning.fixedCostTotal)}
              </span>
              {data.planning.fixedCostRatio != null && (
                <span className="card-subtext">
                  {Math.round(data.planning.fixedCostRatio)}% of income
                </span>
              )}
            </div>
            <div className="card">
              <span className="card-label">{tr("dash.variableSpending")}</span>
              <span className="card-value amount-neg">
                {formatAmount(data.planning.variableSpendingTotal)}
              </span>
            </div>
            <div className="card">
              <span className="card-label">{tr("dash.moneyToLiveOn")}</span>
              <span
                className={`card-value ${data.planning.moneyToLiveOn < 0 ? "amount-neg" : "amount-pos"}`}
              >
                {formatAmount(data.planning.moneyToLiveOn)}
              </span>
              <span className="card-subtext">
                {formatAmount(data.planning.weeklyAvailable)}/week
                {data.planning.dailyAvailable != null &&
                  ` · ${formatAmount(data.planning.dailyAvailable)}/day left`}
              </span>
              {data.planning.incomeIsEstimated && (
                <span className="card-subtext">{tr("dash.basedOnExpectedIncome")}</span>
              )}
            </div>
            {emergencyFund && (
              <button
                type="button"
                className="card card-action"
                onClick={() => onNavigate?.("Goals")}
                title="View financial goals"
              >
                <span className="card-label">{tr("dash.emergencyFund")}</span>
                <span className="card-value">
                  {Math.round(emergencyFund.progressPercent)}%
                </span>
                <span className="card-subtext">
                  {formatAmount(emergencyFund.currentAmount)} of{" "}
                  {formatAmount(emergencyFund.targetAmount)}
                  {emergencyFund.remainingAmount > 0 &&
                    ` · ${formatAmount(emergencyFund.remainingAmount)} to go`}
                </span>
                {emergencyFund.monthsRemaining != null &&
                  emergencyFund.monthsRemaining > 0 && (
                    <span className="card-subtext">
                      ~{emergencyFund.monthsRemaining} months left
                    </span>
                  )}
              </button>
            )}
          </div>
          )}

          {openActions.length > 0 && (
            <section className="panel">
              <h2>{tr("dash.planningActions")}</h2>
              <ul className="action-list">
                {openActions.map((a) => (
                  <li key={a.id}>
                    <span>
                      {a.title} <span className="muted">({a.month})</span>
                    </span>
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => completeAction(a.id)}
                    >
                      Done
                    </button>
                  </li>
                ))}
              </ul>
            </section>
          )}

          <h2 className="dash-section">{tr("dash.chartsAnalysis")}</h2>
          <div className="dashboard-grid">
            <section className="panel">
              <h2>{tr("dash.incomeVsExpenses")}</h2>
              <IncomeExpenseChart data={incomeExpense} />
            </section>

            <section className="panel">
              <h2>{tr("dash.expenseBreakdown")} {isYear ? tr("dash.yearSuffix") : ""}</h2>
              {expenseBreakdown.length === 0 ? (
                <p className="muted">
                  {isYear ? tr("dash.noSpendingYear") : tr("dash.noSpendingMonth")}
                </p>
              ) : (
                <ul className="bar-list">
                  {expenseBreakdown.map((c) => (
                    <li key={c.categoryId ?? c.categoryName}>
                      <div className="bar-row">
                        <span>{c.categoryName}</span>
                        <span>
                          {formatAmount(c.amount)}{" "}
                          <span className="muted">
                            ({Math.round(c.percent)}%)
                          </span>
                        </span>
                      </div>
                      <div className="bar-track">
                        <div
                          className="bar-fill"
                          style={{ width: `${(c.amount / breakdownMax) * 100}%` }}
                        />
                      </div>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </div>

          {upcoming && upcoming.items.length > 0 && (
            <section className="panel upcoming-card">
              <div className="panel-header">
                <h2>{tr("dash.upcomingIrregular")}</h2>
                {onNavigate && (
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => onNavigate("Budget")}
                  >
                    Manage
                  </button>
                )}
              </div>
              <div className="upcoming-totals">
                <span>
                  {tr("dash.nextMonth")}{" "}
                  <strong>{formatAmount(upcoming.nextMonthTotal)}</strong>
                </span>
                <span>
                  {tr("dash.next3Months")}{" "}
                  <strong>{formatAmount(upcoming.next3MonthsTotal)}</strong>
                </span>
              </div>
              {upcoming.nextMonthTotal > 0 && (
                <p className="budget-warning upcoming-warn">
                  Next month includes {formatAmount(upcoming.nextMonthTotal)} in
                  planned irregular payments
                  {upcoming.nextMonthCount > 1
                    ? ` across ${upcoming.nextMonthCount} items`
                    : ""}
                  . Flexible money may be lower than usual.
                </p>
              )}
              <ul className="upcoming-list">
                {upcoming.items.slice(0, 6).map((it, i) => (
                  <li key={`${it.id}-${it.occurrenceDate}-${i}`}>
                    <span className="upcoming-name">
                      <span className={`sev-dot sev-${it.severity}`} />
                      {it.name}
                    </span>
                    <span className="upcoming-meta">
                      {formatAmount(it.plannedAmount)} ·{" "}
                      <span className={`sev-text sev-${it.severity}`}>
                        {it.daysUntil < 0
                          ? "overdue"
                          : `due in ${it.daysUntil} day${it.daysUntil === 1 ? "" : "s"}`}
                      </span>
                    </span>
                  </li>
                ))}
              </ul>
            </section>
          )}

          <section className="panel">
            <div className="panel-header">
              <h2>{tr("dash.largestExpenses")}</h2>
              <label className="inline-check">
                <input
                  type="checkbox"
                  checked={includeInternal}
                  onChange={(e) => setIncludeInternal(e.target.checked)}
                />
                {tr("dash.includeInternal")}
              </label>
            </div>

            {/* Breadcrumb */}
            <div className="drill-crumbs">
              <button type="button" className="crumb" onClick={drillToTop}>
                {tr("dash.allCategories")}
              </button>
              {drillParentName && (
                <>
                  <span className="crumb-sep">›</span>
                  <button
                    type="button"
                    className="crumb"
                    onClick={drillToParent}
                    disabled={!drillCatId}
                  >
                    {drillParentName}
                  </button>
                </>
              )}
              {drillCatName && (
                <>
                  <span className="crumb-sep">›</span>
                  <span className="crumb crumb-current">{drillCatName}</span>
                </>
              )}
            </div>

            {drillCatId ? (
              // Level 3: transactions for the chosen category.
              drillTx.length === 0 ? (
                <p className="muted">
                  {isYear ? tr("dash.noTxInCategoryYear") : tr("dash.noTxInCategoryMonth")}
                </p>
              ) : (
                <table className="data-table" ref={drillTxRef}>
                  <thead>
                    <tr>
                      <th>{tr("dash.colDate")}</th>
                      <th>{tr("dash.colDescription")}</th>
                      <th className="num">{tr("dash.colAmount")}</th>
                      <th>{tr("dash.colCategory")}</th>
                      <th>{tr("dash.colSource")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {drillTx.map((t) => (
                      <tr key={t.id}>
                        <td>{formatDate(t.date)}</td>
                        <td>{t.description}</td>
                        <td className="amount-neg num">{formatAmount(t.amount)}</td>
                        <td>
                          {t.categoryName ?? "—"}
                          {t.isUserConfirmed && (
                            <span className="confirmed-tick" title="You confirmed this category">
                              {" "}
                              ✓
                            </span>
                          )}
                        </td>
                        <td>
                          <span className={`badge badge-source-${t.predictionSource}`}>
                            {sourceLabel(t.predictionSource)}
                          </span>
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              )
            ) : expenseGroups.length === 0 ? (
              <p className="muted">{isYear ? tr("dash.noExpensesYear") : tr("dash.noExpensesMonth")}</p>
            ) : (
              // Level 1 (parent groups) or Level 2 (child categories).
              <table className="data-table drill-table" ref={drillGroupRef}>
                <thead>
                  <tr>
                    <th>{drillParentId ? tr("dash.colSubcategory") : tr("dash.colCategory")}</th>
                    <th className="num">{tr("dash.colAmount")}</th>
                    <th className="num">{tr("dash.colTransactions")}</th>
                    <th></th>
                  </tr>
                </thead>
                <tbody>
                  {expenseGroups.map((g) => (
                    <tr
                      key={g.categoryId}
                      className={`drill-row${g.hasChildren ? " drill-parent-row" : ""}`}
                      onClick={() => drillInto(g)}
                      title={g.hasChildren ? "Open subcategories" : "Show transactions"}
                    >
                      <td>{g.categoryName}</td>
                      <td className="amount-neg num">{formatAmount(g.amount)}</td>
                      <td className="num">{g.count}</td>
                      <td className="drill-arrow">›</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>

          <div className="dashboard-grid">
            <section className="panel">
              <h2>{tr("dash.savingsRateTrend")}</h2>
              <LineChart
                labels={savings.map((s) => s.month)}
                series={[
                  {
                    name: "Savings rate",
                    color: "#9fc5e8",
                    values: savings.map((s) => s.savingsRate),
                  },
                ]}
                format={(v) => formatPercent(v)}
              />
            </section>

            <section className="panel">
              <h2>{tr("dash.categorySpendingTrend")}</h2>
              <div className="trend-toggles">
                {categories
                  .filter((c) => c.type === "expense" && c.active)
                  .map((c) => (
                    <label key={c.id} className="checkbox-inline">
                      <input
                        type="checkbox"
                        checked={selectedCats.includes(c.id)}
                        onChange={() => toggleCat(c.id)}
                      />
                      {c.name}
                    </label>
                  ))}
              </div>
              {selectedCats.length === 0 ? (
                <p className="muted">Select categories to compare.</p>
              ) : (
                <LineChart
                  labels={trend?.months ?? []}
                  series={(trend?.series ?? []).map(
                    (s, i): LineSeries => ({
                      name: s.categoryName,
                      color: TREND_COLORS[i % TREND_COLORS.length],
                      values: s.values,
                    }),
                  )}
                  format={(v) => formatAmount(v)}
                />
              )}
            </section>
          </div>

          {!isYear && data && (
          <div className="dashboard-grid">
            <section className="panel">
              <h2>{tr("dash.recurringPayments")}</h2>
              {data.recurring.length === 0 ? (
                <p className="muted">None detected yet.</p>
              ) : (
                <ul className="recurring-list">
                  {data.recurring.map((r) => (
                    <li key={r.description}>
                      <span>{r.description}</span>
                      <span className="muted">
                        ~{formatAmount(r.estimatedAmount)} · {r.frequency} · last{" "}
                        {formatDate(r.lastOccurrence)}
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </section>

            <section className="panel">
              <h2>{tr("dash.unusualSpending")}</h2>
              {unusual.length === 0 ? (
                <p className="muted">
                  Nothing unusual this month.
                </p>
              ) : (
                <ul className="recurring-list">
                  {unusual.map((u) => (
                    <li key={u.id}>
                      <span>
                        {u.description}{" "}
                        <span className="muted">
                          ({u.categoryName ?? "—"})
                        </span>
                      </span>
                      <span className="amount-neg">
                        {formatAmount(u.amount)}{" "}
                        <span className="muted">
                          vs ~{formatAmount(-u.typicalAmount)} usual
                        </span>
                      </span>
                    </li>
                  ))}
                </ul>
              )}
            </section>
          </div>
          )}
        </>
      ) : null}
    </div>
  );
}
