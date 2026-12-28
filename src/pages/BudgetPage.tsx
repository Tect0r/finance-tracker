import { useEffect, useState } from "react";
import { MonthSelector } from "../components/MonthSelector";
import { PieChart, type PieSlice } from "../components/PieChart";
import { PageHeader } from "../components/PageHeader";
import { categoriesApi, goalsApi, paymentsApi, planApi, transactionsApi } from "../services/api";
import { currentMonth, formatAmount } from "../services/formatters";
import { t as tr } from "../i18n";
import type { MonthPlan, PlannedPayment } from "../types/plan";
import type { Category } from "../types/category";
import type { FinancialGoal } from "../types/goal";
import { parseAmount } from "./budget/shared";
import {
  FixedSection,
  SavingsSection,
  EnvelopeSection,
  PlannedPaymentsSection,
} from "./budget/sections";

export function BudgetPage() {
  const [month, setMonth] = useState<string>(currentMonth());
  const [months, setMonths] = useState<string[]>([]);
  const [plan, setPlan] = useState<MonthPlan | null>(null);
  const [payments, setPayments] = useState<PlannedPayment[]>([]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [goals, setGoals] = useState<FinancialGoal[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const [income, setIncome] = useState("");

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      const [p, pays] = await Promise.all([
        planApi.getPlan(month),
        paymentsApi.list(),
      ]);
      setPlan(p);
      setPayments(pays);
      setIncome(p.period.expectedIncome ? String(p.period.expectedIncome) : "");
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    transactionsApi.months().then(setMonths).catch(() => {});
    categoriesApi.list().then(setCategories).catch(() => {});
    goalsApi.list().then(setGoals).catch(() => {});
  }, []);

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [month]);

  async function run(fn: () => Promise<unknown>, message?: string) {
    setError(null);
    setNotice(null);
    try {
      await fn();
      if (message) setNotice(message);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function saveIncome() {
    const amount = parseAmount(income);
    if (amount === null) {
      setError("Expected income must be a non-negative number.");
      return;
    }
    await run(
      () => planApi.saveExpectedIncome(month, amount, plan?.period.notes ?? null),
      "Expected income saved.",
    );
  }

  async function copyLastMonth() {
    await run(async () => {
      const f = await planApi.copyFixedFromPrevious(month);
      const e = await planApi.copyEnvelopesFromPrevious(month);
      setNotice(`Copied ${f} fixed commitment(s) and ${e} envelope(s) from last month.`);
    });
  }

  return (
    <div className="page">
      <PageHeader title={tr("nav.Budget")}>
        <MonthSelector value={month} onChange={setMonth} months={months} />
        <button type="button" className="btn btn-sm" onClick={copyLastMonth}>
          {tr("budget.copyLastMonth")}
        </button>
      </PageHeader>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {loading || !plan ? (
        <p className="muted">{tr("common.loading")}</p>
      ) : (
        <>
          <section className="panel">
            <h2>{plan.period.name}</h2>
            <p className="muted">{tr("budget.planIntro")}</p>
            <div className="form-row">
              <label>
                {tr("budget.expectedIncome")}
                <input
                  type="text"
                  inputMode="decimal"
                  value={income}
                  onChange={(e) => setIncome(e.target.value)}
                />
              </label>
              <button type="button" className="btn btn-primary" onClick={saveIncome}>
                {tr("common.save")}
              </button>
            </div>

            <div className="plan-summary-row">
              <div className="plan-calc">
                <CalcLine label={tr("budget.expectedIncome")} value={plan.period.expectedIncome} />
                <CalcLine label={tr("budget.fixedCommitments")} value={-plan.fixedTotal} muted />
                <CalcLine label={tr("budget.plannedSavings")} value={-plan.savingsTotal} muted />
                <CalcLine
                  label={tr("budget.plannedIrregular")}
                  value={-plan.plannedIrregularTotal}
                  muted
                />
                <CalcLine
                  label={tr("budget.flexibleMoney")}
                  value={plan.flexibleMoney}
                  strong
                  negativeClass
                />
                <CalcLine label={tr("budget.flexibleEnvelopes")} value={-plan.envelopeTotal} muted />
                <CalcLine
                  label={tr("budget.unassignedFlexible")}
                  value={plan.unassignedFlexible}
                  strong
                  negativeClass
                />
              </div>

              <BudgetAllocationChart plan={plan} />
            </div>

            {plan.warnings.map((w, i) => (
              <p key={i} className="banner-warn">
                {w}
              </p>
            ))}
          </section>

          <FixedSection
            month={month}
            items={plan.fixedCommitments}
            total={plan.fixedTotal}
            categories={categories}
            run={run}
          />

          <SavingsSection
            month={month}
            items={plan.savings}
            total={plan.savingsTotal}
            categories={categories}
            goals={goals}
            run={run}
          />

          <PlannedPaymentsSection
            month={month}
            payments={payments}
            dueThisMonthTotal={plan.plannedIrregularTotal}
            categories={categories}
            run={run}
          />

          <EnvelopeSection
            month={month}
            items={plan.envelopes}
            total={plan.envelopeTotal}
            categories={categories}
            run={run}
          />
        </>
      )}
    </div>
  );
}

function CalcLine({
  label,
  value,
  muted,
  strong,
  negativeClass,
}: {
  label: string;
  value: number;
  muted?: boolean;
  strong?: boolean;
  negativeClass?: boolean;
}) {
  return (
    <div className={`plan-calc-line${strong ? " plan-calc-strong" : ""}`}>
      <span className={muted ? "muted" : ""}>{label}</span>
      <span className={negativeClass && value < 0 ? "budget-over" : ""}>
        {formatAmount(value)}
      </span>
    </div>
  );
}

/** Planned-allocation pie of the month: how expected income is divided across
 * fixed commitments, savings, irregular payments, flexible envelopes and buffer.
 * Planned input only — not actual spending. */
function BudgetAllocationChart({ plan }: { plan: MonthPlan }) {
  const bufferTotal = plan.envelopes
    .filter((e) => e.isBuffer)
    .reduce((a, e) => a + e.plannedAmount, 0);
  const flexibleEnvelopes = plan.envelopeTotal - bufferTotal;
  const allocated =
    plan.fixedTotal + plan.savingsTotal + plan.plannedIrregularTotal + plan.envelopeTotal;
  const income = plan.period.expectedIncome;
  const unallocated = Math.max(0, income - allocated);
  const total = Math.max(income, allocated);

  const slices: PieSlice[] = [
    { label: "Fixed commitments", value: plan.fixedTotal, color: "#76a5af" },
    { label: "Planned savings", value: plan.savingsTotal, color: "#8fd6a4" },
    { label: "Planned irregular payments", value: plan.plannedIrregularTotal, color: "#f2c879" },
    { label: "Flexible envelopes", value: flexibleEnvelopes, color: "#9fc5e8" },
    { label: "Buffer", value: bufferTotal, color: "#b8a4d4" },
    { label: "Unallocated", value: unallocated, color: "#5a6b73" },
  ];

  if (total <= 0) return null;

  return (
    <div className="budget-alloc">
      <h3 className="rank-title">{tr("budget.pieTitle")}</h3>
      <PieChart slices={slices} total={total} />
    </div>
  );
}

