import { useEffect, useState } from "react";
import { goalsApi } from "../services/api";
import { formatAmount, formatDate } from "../services/formatters";
import { PageHeader } from "../components/PageHeader";
import { EmptyState } from "../components/EmptyState";
import { t } from "../i18n";
import {
  GOAL_TYPES,
  type FinancialGoal,
  type GoalType,
} from "../types/goal";

type FormState =
  | { mode: "closed" }
  | { mode: "create" }
  | { mode: "edit"; goal: FinancialGoal };

export function GoalsPage() {
  const [goals, setGoals] = useState<FinancialGoal[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [form, setForm] = useState<FormState>({ mode: "closed" });

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      setGoals(await goalsApi.list());
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function deleteGoal(g: FinancialGoal) {
    if (!window.confirm(`${t("common.deletePrefix")} "${g.name}"?\n\n${t("common.cannotUndo")}`)) return;
    try {
      await goalsApi.delete(g.id);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page">
      <PageHeader title={t("nav.Goals")}>
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => setForm({ mode: "create" })}
        >
          {t("goals.newGoal2")}
        </button>
      </PageHeader>

      {error && <p className="form-error">{error}</p>}

      {loading ? (
        <p className="muted">{t("common.loading")}</p>
      ) : goals.length === 0 ? (
        <EmptyState
          title={t("goals.emptyTitle")}
          message={t("goals.emptyMessage")}
        >
          <button type="button" className="btn btn-primary" onClick={() => setForm({ mode: "create" })}>
            {t("goals.newGoal2")}
          </button>
        </EmptyState>
      ) : (
        <div className="goal-grid">
          {goals.map((g) => (
            <section
              key={g.id}
              className={`panel goal-card ${g.isActive ? "" : "row-inactive"}`}
            >
              <div className="panel-header">
                <h2>{g.name}</h2>
                <span className="muted">{t(`goals.type_${g.goalType}`)}</span>
              </div>
              <p className="goal-amounts">
                <strong>{formatAmount(g.currentAmount)}</strong>
                <span className="muted"> {t("goals.of")} {formatAmount(g.targetAmount)}</span>
              </p>
              <div className="budget-bar-track">
                <div
                  className="budget-bar-fill budget-ok"
                  style={{ width: `${g.progressPercent}%` }}
                />
              </div>
              <p className="goal-meta">
                <span>{Math.round(g.progressPercent)}% {t("goals.funded")}</span>
                {g.remainingAmount > 0 && (
                  <span>{formatAmount(g.remainingAmount)} {t("goals.toGo")}</span>
                )}
              </p>
              <p className="goal-meta muted">
                {g.monthlyContribution > 0 && (
                  <span>{formatAmount(g.monthlyContribution)}{t("goals.perMo")}</span>
                )}
                {g.monthsRemaining != null ? (
                  g.monthsRemaining === 0 ? (
                    <span>{t("goals.goalReached")}</span>
                  ) : (
                    <span>
                      ~{g.monthsRemaining} {t("goals.monthsLeft")}
                      {g.projectedCompletionDate &&
                        ` (${formatDate(g.projectedCompletionDate)})`}
                    </span>
                  )
                ) : (
                  <span>{t("goals.setContribution")}</span>
                )}
              </p>
              <div className="actions-cell">
                <button
                  type="button"
                  className="btn btn-sm"
                  onClick={() => setForm({ mode: "edit", goal: g })}
                >
                  {t("common.edit")}
                </button>
                <button
                  type="button"
                  className="btn btn-sm btn-danger"
                  onClick={() => deleteGoal(g)}
                >
                  {t("common.delete")}
                </button>
              </div>
            </section>
          ))}
        </div>
      )}

      {form.mode !== "closed" && (
        <GoalForm
          initial={form.mode === "edit" ? form.goal : undefined}
          onClose={() => setForm({ mode: "closed" })}
          onSaved={() => {
            setForm({ mode: "closed" });
            refresh();
          }}
        />
      )}
    </div>
  );
}

const EMERGENCY_MONTH_OPTIONS = [1, 2, 3, 6];

interface GoalFormProps {
  initial?: FinancialGoal;
  onClose: () => void;
  onSaved: () => void;
}

function GoalForm({ initial, onClose, onSaved }: GoalFormProps) {
  const [name, setName] = useState(initial?.name ?? "");
  const [goalType, setGoalType] = useState<GoalType>(
    initial?.goalType ?? "emergency_fund",
  );
  const [targetAmount, setTargetAmount] = useState(
    initial ? String(initial.targetAmount) : "",
  );
  const [currentAmount, setCurrentAmount] = useState(
    initial ? String(initial.currentAmount) : "",
  );
  const [contribution, setContribution] = useState(
    initial ? String(initial.monthlyContribution) : "",
  );
  const [targetDate, setTargetDate] = useState(initial?.targetDate ?? "");
  // Emergency-fund helper inputs.
  const [monthlyIncome, setMonthlyIncome] = useState(
    initial?.goalType === "emergency_fund" ? String(initial.targetAmount / 3) : "",
  );
  const [targetMonths, setTargetMonths] = useState(3);
  const [error, setError] = useState<string | null>(null);

  const isEmergency = goalType === "emergency_fund";
  const num = (s: string) => Number(s.replace(",", "."));
  const computedTarget = isEmergency
    ? num(monthlyIncome) * targetMonths
    : num(targetAmount);

  async function submit(e: React.FormEvent) {
    e.preventDefault();
    if (name.trim() === "") {
      setError(t("goals.nameRequired"));
      return;
    }
    if (Number.isNaN(computedTarget) || computedTarget <= 0) {
      setError(t("goals.targetPositive"));
      return;
    }
    const payload = {
      name: name.trim(),
      goalType,
      targetAmount: computedTarget,
      currentAmount: currentAmount.trim() === "" ? 0 : num(currentAmount),
      monthlyContribution: contribution.trim() === "" ? 0 : num(contribution),
      linkedCategoryId: null,
      targetDate: targetDate === "" ? null : targetDate,
    };
    try {
      if (initial) {
        await goalsApi.update({ ...payload, id: initial.id, isActive: initial.isActive });
      } else {
        await goalsApi.create(payload);
      }
      onSaved();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h2>{initial ? t("goals.editGoal") : t("goals.newGoal")}</h2>
        <form onSubmit={submit}>
          <label>
            {t("goals.name")}
            <input
              type="text"
              value={name}
              autoFocus
              onChange={(e) => setName(e.target.value)}
            />
          </label>

          <label>
            {t("goals.type")}
            <select
              value={goalType}
              onChange={(e) => setGoalType(e.target.value as GoalType)}
            >
              {GOAL_TYPES.map((gt) => (
                <option key={gt} value={gt}>
                  {t(`goals.type_${gt}`)}
                </option>
              ))}
            </select>
          </label>

          {isEmergency ? (
            <div className="form-row">
              <label>
                {t("goals.monthlyIncome")}
                <input
                  type="text"
                  inputMode="decimal"
                  value={monthlyIncome}
                  onChange={(e) => setMonthlyIncome(e.target.value)}
                />
              </label>
              <label>
                {t("goals.targetMonths")}
                <select
                  value={targetMonths}
                  onChange={(e) => setTargetMonths(Number(e.target.value))}
                >
                  {EMERGENCY_MONTH_OPTIONS.map((m) => (
                    <option key={m} value={m}>
                      {m} {m === 1 ? t("goals.monthWord") : t("goals.monthsWord")}
                    </option>
                  ))}
                </select>
              </label>
              <span className="muted">
                {t("goals.targetLabel")} {formatAmount(computedTarget || 0)}
              </span>
            </div>
          ) : (
            <label>
              {t("goals.targetAmount")}
              <input
                type="text"
                inputMode="decimal"
                value={targetAmount}
                onChange={(e) => setTargetAmount(e.target.value)}
              />
            </label>
          )}

          <label>
            {t("goals.currentAmount")}
            <input
              type="text"
              inputMode="decimal"
              value={currentAmount}
              onChange={(e) => setCurrentAmount(e.target.value)}
            />
          </label>

          <label>
            {t("goals.monthlyContribution")}
            <input
              type="text"
              inputMode="decimal"
              value={contribution}
              onChange={(e) => setContribution(e.target.value)}
            />
          </label>

          <label>
            {t("goals.targetDate")}
            <input
              type="date"
              value={targetDate}
              onChange={(e) => setTargetDate(e.target.value)}
            />
          </label>

          {error && <p className="form-error">{error}</p>}

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onClose}>
              {t("common.cancel")}
            </button>
            <button type="submit" className="btn btn-primary">
              {initial ? t("goals.saveChanges") : t("goals.create")}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
