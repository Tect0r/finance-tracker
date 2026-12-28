import { useEffect, useState } from "react";
import { BudgetCategoryPicker } from "../../components/BudgetCategoryPicker";
import { accountsApi, paymentsApi, planApi } from "../../services/api";
import type { Account } from "../../types/account";
import type { EnvelopeTx } from "../../types/tag";
import { currentMonth, formatAmount, formatDate } from "../../services/formatters";
import { t as tr } from "../../i18n";
import {
  FREQUENCIES,
  PAYMENT_FREQUENCIES,
  PAYMENT_TYPES,
  type Envelope,
  type FixedCommitment,
  type PlannedPayment,
  type SavingsAllocation,
} from "../../types/plan";
import type { Category } from "../../types/category";
import type { FinancialGoal } from "../../types/goal";
import { parseAmount, confirmDelete, type Run } from "./shared";

interface FixedDraft {
  name: string;
  categoryIds: string[];
  amount: string;
  dueDay: string;
  frequency: string;
  isActive: boolean;
}

function emptyFixed(): FixedDraft {
  return {
    name: "",
    categoryIds: [],
    amount: "",
    dueDay: "",
    frequency: "monthly",
    isActive: true,
  };
}

export function FixedSection({
  month,
  items,
  total,
  categories,
  run,
}: {
  month: string;
  items: FixedCommitment[];
  total: number;
  categories: Category[];
  run: Run;
}) {
  const [editing, setEditing] = useState<string | null>(null); // id or "new"
  const [draft, setDraft] = useState<FixedDraft>(emptyFixed());

  function startNew() {
    setDraft(emptyFixed());
    setEditing("new");
  }
  function startEdit(f: FixedCommitment) {
    setDraft({
      name: f.name,
      categoryIds: [...f.categoryIds],
      amount: String(f.plannedAmount),
      dueDay: f.dueDay != null ? String(f.dueDay) : "",
      frequency: f.frequency,
      isActive: f.isActive,
    });
    setEditing(f.id);
  }

  async function save() {
    const amount = parseAmount(draft.amount);
    if (!draft.name.trim() || amount === null) return;
    const dueDay = draft.dueDay.trim() === "" ? null : Number(draft.dueDay);
    const notes = null;
    if (editing === "new") {
      await run(async () => {
        const id = await planApi.createFixed(month, draft.name.trim(), draft.categoryIds[0] ?? null, amount, dueDay, draft.frequency, notes);
        await planApi.setItemCategories("fixed", id, draft.categoryIds);
      });
    } else if (editing) {
      await run(async () => {
        await planApi.updateFixed(editing, draft.name.trim(), draft.categoryIds[0] ?? null, amount, dueDay, draft.frequency, draft.isActive, notes);
        await planApi.setItemCategories("fixed", editing, draft.categoryIds);
      });
    }
    setEditing(null);
  }

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>{tr("budget.fixedCommitments")}</h2>
        <span className="muted">{tr("budget.total")} {formatAmount(total)}</span>
      </div>
      {items.length === 0 && editing !== "new" && (
        <p className="muted">{tr("budget.noFixed")}</p>
      )}
      <table className="data-table">
        <tbody>
          {items.map((f) =>
            editing === f.id ? (
              <FixedEditRow
                key={f.id}
                draft={draft}
                setDraft={setDraft}
                categories={categories}
                onSave={save}
                onCancel={() => setEditing(null)}
                editingExisting
              />
            ) : (
              <tr key={f.id} className={f.isActive ? "" : "row-inactive"}>
                <td>
                  {f.name}
                  {!f.isActive && <span className="muted">{tr("bf.inactive")}</span>}
                </td>
                <td className="muted">{f.categoryNames.length > 0 ? f.categoryNames.join(", ") : "—"}</td>
                <td className="muted">
                  {f.frequency}
                  {f.dueDay != null ? ` · day ${f.dueDay}` : ""}
                </td>
                <td className="num">{formatAmount(f.plannedAmount)}</td>
                <td className="actions-cell">
                  <button type="button" className="btn btn-sm" onClick={() => startEdit(f)}>
                    Edit
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => confirmDelete(`fixed commitment "${f.name}"`) && run(() => planApi.deleteFixed(f.id))}
                  >
                    Delete
                  </button>
                </td>
              </tr>
            ),
          )}
          {editing === "new" && (
            <FixedEditRow
              draft={draft}
              setDraft={setDraft}
              categories={categories}
              onSave={save}
              onCancel={() => setEditing(null)}
            />
          )}
        </tbody>
      </table>
      {editing == null && (
        <button type="button" className="btn btn-sm" onClick={startNew}>
          {tr("budget.addFixed")}
        </button>
      )}
    </section>
  );
}

function FixedEditRow({
  draft,
  setDraft,
  categories,
  onSave,
  onCancel,
  editingExisting,
}: {
  draft: FixedDraft;
  setDraft: (d: FixedDraft) => void;
  categories: Category[];
  onSave: () => void;
  onCancel: () => void;
  editingExisting?: boolean;
}) {
  return (
    <tr className="edit-row">
      <td>
        <input
          type="text"
          placeholder={tr("bf.nameRent")}
          value={draft.name}
          onChange={(e) => setDraft({ ...draft, name: e.target.value })}
        />
      </td>
      <td>
        <BudgetCategoryPicker
          categories={categories}
          value={draft.categoryIds}
          onChange={(categoryIds) => setDraft({ ...draft, categoryIds })}
        />
      </td>
      <td>
        <div className="inline-fields">
          <select
            value={draft.frequency}
            onChange={(e) => setDraft({ ...draft, frequency: e.target.value })}
          >
            {FREQUENCIES.map((f) => (
              <option key={f} value={f}>
                {tr(`enums.freq_${f}`)}
              </option>
            ))}
          </select>
          <input
            type="text"
            inputMode="numeric"
            placeholder={tr("bf.dueDay")}
            className="input-narrow"
            value={draft.dueDay}
            onChange={(e) => setDraft({ ...draft, dueDay: e.target.value })}
          />
          {editingExisting && (
            <label className="inline-check">
              <input
                type="checkbox"
                checked={draft.isActive}
                onChange={(e) => setDraft({ ...draft, isActive: e.target.checked })}
              />
              {tr("bf.active")}
            </label>
          )}
        </div>
      </td>
      <td className="num">
        <input
          type="text"
          inputMode="decimal"
          className="budget-input"
          placeholder="0"
          value={draft.amount}
          onChange={(e) => setDraft({ ...draft, amount: e.target.value })}
        />
      </td>
      <td className="actions-cell">
        <button type="button" className="btn btn-sm btn-primary" onClick={onSave}>
          {tr("common.save")}
        </button>
        <button type="button" className="btn btn-sm" onClick={onCancel}>
          {tr("common.cancel")}
        </button>
      </td>
    </tr>
  );
}

// ---------------------------------------------------------------------------
// Savings allocations
// ---------------------------------------------------------------------------

interface SavingsDraft {
  name: string;
  linkedGoalId: string | null;
  categoryIds: string[];
  amount: string;
}

function emptySavings(): SavingsDraft {
  return { name: "", linkedGoalId: null, categoryIds: [], amount: "" };
}

export function SavingsSection({
  month,
  items,
  total,
  categories,
  goals,
  run,
}: {
  month: string;
  items: SavingsAllocation[];
  total: number;
  categories: Category[];
  goals: FinancialGoal[];
  run: Run;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState<SavingsDraft>(emptySavings());

  function startNew() {
    setDraft(emptySavings());
    setEditing("new");
  }
  function startEdit(s: SavingsAllocation) {
    setDraft({
      name: s.name,
      linkedGoalId: s.linkedGoalId,
      categoryIds: [...s.categoryIds],
      amount: String(s.plannedAmount),
    });
    setEditing(s.id);
  }

  async function save() {
    const amount = parseAmount(draft.amount);
    if (!draft.name.trim() || amount === null) return;
    if (editing === "new") {
      await run(async () => {
        const id = await planApi.createSavings(month, draft.name.trim(), draft.linkedGoalId, draft.categoryIds[0] ?? null, amount);
        await planApi.setItemCategories("savings", id, draft.categoryIds);
      });
    } else if (editing) {
      await run(async () => {
        await planApi.updateSavings(editing, draft.name.trim(), draft.linkedGoalId, draft.categoryIds[0] ?? null, amount);
        await planApi.setItemCategories("savings", editing, draft.categoryIds);
      });
    }
    setEditing(null);
  }

  const editRow = (
    <tr className="edit-row">
      <td>
        <input
          type="text"
          placeholder={tr("bf.nameEmergency")}
          value={draft.name}
          onChange={(e) => setDraft({ ...draft, name: e.target.value })}
        />
      </td>
      <td>
        <select
          value={draft.linkedGoalId ?? ""}
          onChange={(e) => setDraft({ ...draft, linkedGoalId: e.target.value || null })}
        >
          <option value="">{tr("bf.noGoal")}</option>
          {goals.map((g) => (
            <option key={g.id} value={g.id}>
              {g.name}
            </option>
          ))}
        </select>
      </td>
      <td>
        <BudgetCategoryPicker
          categories={categories}
          types={["internal", "expense", "income"]}
          value={draft.categoryIds}
          onChange={(categoryIds) => setDraft({ ...draft, categoryIds })}
        />
      </td>
      <td className="num">
        <input
          type="text"
          inputMode="decimal"
          className="budget-input"
          placeholder="0"
          value={draft.amount}
          onChange={(e) => setDraft({ ...draft, amount: e.target.value })}
        />
      </td>
      <td className="actions-cell">
        <button type="button" className="btn btn-sm btn-primary" onClick={save}>
          {tr("common.save")}
        </button>
        <button type="button" className="btn btn-sm" onClick={() => setEditing(null)}>
          {tr("common.cancel")}
        </button>
      </td>
    </tr>
  );

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>{tr("budget.plannedSavings")}</h2>
        <span className="muted">{tr("budget.total")} {formatAmount(total)}</span>
      </div>
      {items.length === 0 && editing !== "new" && (
        <p className="muted">{tr("budget.noSavings")}</p>
      )}
      <table className="data-table">
        <tbody>
          {items.map((s) =>
            editing === s.id ? (
              <tr key={s.id} className="edit-row">
                {editRow.props.children}
              </tr>
            ) : (
              <tr key={s.id}>
                <td>{s.name}</td>
                <td className="muted">{s.linkedGoalName ?? "—"}</td>
                <td className="muted">{s.categoryNames.length > 0 ? s.categoryNames.join(", ") : "—"}</td>
                <td className="num">{formatAmount(s.plannedAmount)}</td>
                <td className="actions-cell">
                  <button type="button" className="btn btn-sm" onClick={() => startEdit(s)}>
                    Edit
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => confirmDelete(`savings allocation "${s.name}"`) && run(() => planApi.deleteSavings(s.id))}
                  >
                    Delete
                  </button>
                </td>
              </tr>
            ),
          )}
          {editing === "new" && editRow}
        </tbody>
      </table>
      {editing == null && (
        <button type="button" className="btn btn-sm" onClick={startNew}>
          {tr("budget.addSavings")}
        </button>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Flexible envelopes
// ---------------------------------------------------------------------------

interface EnvelopeDraft {
  name: string;
  amount: string;
  isBuffer: boolean;
  categoryIds: string[];
  tags: string[];
  accountIds: string[];
}

function emptyEnvelope(): EnvelopeDraft {
  return { name: "", amount: "", isBuffer: false, categoryIds: [], tags: [], accountIds: [] };
}

/** Text + symbol progress indicator (color is decoration only). */
function Progress({ spent, planned }: { spent: number; planned: number }) {
  const ratio = planned > 0 ? spent / planned : spent > 0 ? Infinity : 0;
  const pct = Number.isFinite(ratio) ? Math.round(ratio * 100) : 100;
  const state = ratio > 1 ? "over" : ratio >= 0.9 ? "near" : "ok";
  const symbol = state === "over" ? "✕" : state === "near" ? "!" : "✓";
  const max = Math.max(planned, 0.01);
  return (
    <span className={`progress-wrap progress-${state}`}>
      <progress max={max} value={Math.min(spent, max)} aria-label={tr("tags.progress")} />
      <span className="progress-text">
        {symbol} {formatAmount(spent)} / {formatAmount(planned)} ({pct}%) — {tr(`tags.progress_${state}`)}
      </span>
    </span>
  );
}

function EnvelopeDrill({ month, envelopeId, planned }: { month: string; envelopeId: string; planned: number }) {
  const [rows, setRows] = useState<EnvelopeTx[] | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    planApi.envelopeTransactions(month, envelopeId).then(setRows).catch((e) => setErr(String(e)));
  }, [month, envelopeId]);
  if (err) return <p className="form-error">{err}</p>;
  if (!rows) return null;
  const total = rows.filter((r) => r.direction === "expense").reduce((s, r) => s + Math.abs(r.amount), 0);
  const received = rows.filter((r) => r.direction === "income").reduce((s, r) => s + r.amount, 0);
  const incomeOnly = rows.length > 0 && rows.every((r) => r.direction === "income");
  return (
    <div className="envelope-drill">
      {!incomeOnly && <Progress spent={total} planned={planned} />}
      {received > 0 && (
        <p>
          {tr("budget.received")}: <strong>{formatAmount(received)}</strong>
        </p>
      )}
      {rows.length === 0 && <p className="muted">{tr("tags.drillEmpty")}</p>}
      {rows.length > 0 && (
        <table className="data-table">
          <tbody>
            {rows.map((r) => (
              <tr key={r.id}>
                <td>{formatDate(r.date)}</td>
                <td>{r.description}</td>
                <td>{r.accountName ?? ""}</td>
                <td>{tr(`tags.matched_${r.matchedBy}`)}</td>
                <td className="num">{formatAmount(r.amount)}</td>
              </tr>
            ))}
            {total > 0 && (
              <tr>
                <td colSpan={4}>
                  <strong>{tr("budget.total")}</strong>
                </td>
                <td className="num">
                  <strong>{formatAmount(-total)}</strong>
                </td>
              </tr>
            )}
            {received > 0 && (
              <tr>
                <td colSpan={4}>
                  <strong>{tr("budget.received")}</strong>
                </td>
                <td className="num">
                  <strong>{formatAmount(received)}</strong>
                </td>
              </tr>
            )}
          </tbody>
        </table>
      )}
    </div>
  );
}


export function EnvelopeSection({
  month,
  items,
  total,
  categories,
  run,
}: {
  month: string;
  items: Envelope[];
  total: number;
  categories: Category[];
  run: Run;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState<EnvelopeDraft>(emptyEnvelope());
  const [drill, setDrill] = useState<string | null>(null);
  const [accounts, setAccounts] = useState<Account[]>([]);
  useEffect(() => {
    accountsApi.list().then(setAccounts).catch(() => setAccounts([]));
  }, []);

  // Overlap hint: a transaction can count in several sections when they share a
  // category or tag. Information only; nothing is changed automatically.
  const overlapIds = new Set<string>();
  {
    const seen = new Map<string, string>();
    for (const e of items) {
      const keys = [...e.categoryIds.map((c) => `c:${c}`), ...e.tagNames.map((n) => `t:${n.toLowerCase()}`)];
      for (const key of keys) {
        const other = seen.get(key);
        if (other && other !== e.id) {
          overlapIds.add(other);
          overlapIds.add(e.id);
        } else seen.set(key, e.id);
      }
    }
  }

  function startNew() {
    setDraft(emptyEnvelope());
    setEditing("new");
  }
  function startEdit(e: Envelope) {
    setDraft({
      name: e.name,
      amount: String(e.plannedAmount),
      isBuffer: e.isBuffer,
      categoryIds: [...e.categoryIds],
      tags: [...e.tagNames],
      accountIds: [...e.accountIds],
    });
    setEditing(e.id);
  }

  async function save() {
    const amount = parseAmount(draft.amount);
    if (!draft.name.trim() || amount === null) return;
    if (editing === "new") {
      await run(async () => {
        const id = await planApi.createEnvelope(month, draft.name.trim(), amount, draft.isBuffer, null, draft.categoryIds);
        await planApi.setEnvelopeScope(id, draft.tags, draft.accountIds);
      });
    } else if (editing) {
      await run(async () => {
        await planApi.updateEnvelope(editing, draft.name.trim(), amount, draft.isBuffer, null, draft.categoryIds);
        await planApi.setEnvelopeScope(editing, draft.tags, draft.accountIds);
      });
    }
    setEditing(null);
  }

  const editor = (
    <div className="envelope-editor">
      <div className="form-row">
        <label>
          Name
          <input
            type="text"
            placeholder={tr("bf.nameGroceries")}
            value={draft.name}
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
          />
        </label>
        <label>
          Planned amount
          <input
            type="text"
            inputMode="decimal"
            value={draft.amount}
            onChange={(e) => setDraft({ ...draft, amount: e.target.value })}
          />
        </label>
        <label className="inline-check">
          <input
            type="checkbox"
            checked={draft.isBuffer}
            onChange={(e) => setDraft({ ...draft, isBuffer: e.target.checked })}
          />
          Buffer envelope
        </label>
      </div>
      <div className="envelope-cats">
        <span className="muted">{tr("budget.linkedAreas")}</span>
        <BudgetCategoryPicker
          categories={categories}
          value={draft.categoryIds}
          onChange={(categoryIds) => setDraft({ ...draft, categoryIds })}
        />
      </div>
      <fieldset className="envelope-accounts">
        <legend className="muted">{tr("tags.accountsScope")}</legend>
        {accounts.map((a) => (
          <label key={a.id} className="inline-check">
            <input
              type="checkbox"
              checked={draft.accountIds.includes(a.id)}
              onChange={(e) =>
                setDraft({
                  ...draft,
                  accountIds: e.target.checked
                    ? [...draft.accountIds, a.id]
                    : draft.accountIds.filter((x) => x !== a.id),
                })
              }
            />
            {a.name}
          </label>
        ))}
        {draft.accountIds.length === 0 && <span className="muted">{tr("tags.allAccounts")}</span>}
      </fieldset>
      <div className="actions-cell">
        <button type="button" className="btn btn-sm btn-primary" onClick={save}>
          {tr("common.save")}
        </button>
        <button type="button" className="btn btn-sm" onClick={() => setEditing(null)}>
          {tr("common.cancel")}
        </button>
      </div>
    </div>
  );

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>{tr("budget.flexibleEnvelopes")}</h2>
        <span className="muted">{tr("budget.total")} {formatAmount(total)}</span>
      </div>
      <p className="muted">
        Spending targets within your flexible money. Each envelope links one or
        more areas — a whole <strong>parent category</strong> (counts all its
        subcategories) or a specific <strong>subcategory</strong> like
        Subscriptions. Add a Buffer to absorb small overruns.
      </p>
      {items.length === 0 && editing !== "new" && (
        <p className="muted">{tr("budget.noEnvelopes")}</p>
      )}
      <ul className="envelope-list">
        {items.map((e) =>
          editing === e.id ? (
            <li key={e.id}>{editor}</li>
          ) : (
            <li key={e.id} className="envelope-row">
              <div className="envelope-main">
                <span>
                  <strong>{e.name}</strong>
                  {e.isBuffer && <span className="badge badge-income"> buffer</span>}
                  {e.isIncome && <span className="badge badge-income"> {tr("budget.incomeGroup")}</span>}
                </span>
                <span className="num">{formatAmount(e.plannedAmount)}</span>
              </div>
              <div className="envelope-sub">
                <span className="muted">
                  {[...e.categoryNames, ...e.tagNames.map((n) => `#${n}`)].join(", ") || "no categories linked"}
                  {e.accountNames.length > 0 && ` · ${e.accountNames.join(", ")}`}
                  {overlapIds.has(e.id) && ` · ⚠ ${tr("tags.overlap")}`}
                </span>
                <span className="actions-cell">
                  <button type="button" className="btn btn-sm" onClick={() => setDrill(drill === e.id ? null : e.id)}>
                    {drill === e.id ? tr("tags.hideDrill") : tr("tags.showDrill")}
                  </button>
                  <button type="button" className="btn btn-sm" onClick={() => startEdit(e)}>
                    Edit
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => confirmDelete(`envelope "${e.name}"`) && run(() => planApi.deleteEnvelope(e.id))}
                  >
                    Delete
                  </button>
                </span>
              </div>
              {drill === e.id && <EnvelopeDrill month={month} envelopeId={e.id} planned={e.plannedAmount} />}
            </li>
          ),
        )}
        {editing === "new" && <li>{editor}</li>}
      </ul>
      {editing == null && (
        <button type="button" className="btn btn-sm" onClick={startNew}>
          {tr("budget.addEnvelope")}
        </button>
      )}
    </section>
  );
}

// ---------------------------------------------------------------------------
// Planned irregular payments
// ---------------------------------------------------------------------------

interface PaymentDraft {
  name: string;
  categoryIds: string[];
  amount: string;
  dueDate: string;
  frequency: string;
  paymentType: string;
  includeInPlanning: boolean;
  status: string;
  notes: string;
}

function emptyPayment(): PaymentDraft {
  return {
    name: "",
    categoryIds: [],
    amount: "",
    dueDate: currentMonth() + "-15",
    frequency: "yearly",
    paymentType: "irregular",
    includeInPlanning: true,
    status: "planned",
    notes: "",
  };
}

const STATUS_BADGE: Record<string, string> = {
  planned: "badge-review",
  paid: "badge-income",
  skipped: "badge-source-unknown",
  cancelled: "badge-source-unknown",
};

export function PlannedPaymentsSection({
  month,
  payments,
  dueThisMonthTotal,
  categories,
  run,
}: {
  month: string;
  payments: PlannedPayment[];
  dueThisMonthTotal: number;
  categories: Category[];
  run: Run;
}) {
  const [editing, setEditing] = useState<string | null>(null);
  const [draft, setDraft] = useState<PaymentDraft>(emptyPayment());

  // A payment is "due this month" if it has an occurrence in the selected
  // month (mirrors the backend month-level recurrence check).
  function dueThisMonth(p: PlannedPayment): boolean {
    const [y, m] = month.split("-").map(Number);
    const [dy, dm] = p.dueDate.split("-").map(Number);
    if (!dy || !dm) return false;
    const diff = (y - dy) * 12 + (m - dm);
    if (p.frequency === "once" || p.frequency === "custom") return diff === 0;
    const period = p.frequency === "quarterly" ? 3 : p.frequency === "yearly" ? 12 : 1;
    return diff >= 0 && diff % period === 0;
  }

  function startNew() {
    setDraft(emptyPayment());
    setEditing("new");
  }
  function startEdit(p: PlannedPayment) {
    setDraft({
      name: p.name,
      categoryIds: [...p.categoryIds],
      amount: String(p.plannedAmount),
      dueDate: p.dueDate,
      frequency: p.frequency,
      paymentType: p.paymentType,
      includeInPlanning: p.includeInPlanning,
      status: p.status,
      notes: p.notes ?? "",
    });
    setEditing(p.id);
  }

  async function save() {
    const amount = parseAmount(draft.amount);
    if (!draft.name.trim() || amount === null || !/^\d{4}-\d{2}-\d{2}$/.test(draft.dueDate)) return;
    const notes = draft.notes.trim() === "" ? null : draft.notes.trim();
    if (editing === "new") {
      await run(async () => {
        const id = await paymentsApi.create(
          draft.name.trim(),
          draft.categoryIds[0] ?? null,
          amount,
          draft.dueDate,
          draft.frequency,
          draft.paymentType,
          draft.includeInPlanning,
          notes,
        );
        await planApi.setItemCategories("payment", id, draft.categoryIds);
      });
    } else if (editing) {
      await run(async () => {
        await paymentsApi.update(
          editing,
          draft.name.trim(),
          draft.categoryIds[0] ?? null,
          amount,
          draft.dueDate,
          draft.frequency,
          draft.paymentType,
          draft.includeInPlanning,
          draft.status,
          notes,
        );
        await planApi.setItemCategories("payment", editing, draft.categoryIds);
      });
    }
    setEditing(null);
  }

  const editor = (
    <div className="envelope-editor">
      <div className="form-row">
        <label>
          Name
          <input
            type="text"
            placeholder={tr("bf.nameCarInsurance")}
            value={draft.name}
            onChange={(e) => setDraft({ ...draft, name: e.target.value })}
          />
        </label>
        <label>
          Amount
          <input
            type="text"
            inputMode="decimal"
            value={draft.amount}
            onChange={(e) => setDraft({ ...draft, amount: e.target.value })}
          />
        </label>
        <label>
          Due date
          <input
            type="date"
            value={draft.dueDate}
            onChange={(e) => setDraft({ ...draft, dueDate: e.target.value })}
          />
        </label>
      </div>
      <div className="form-row">
        <label>
          {tr("bf.frequency")}
          <select
            value={draft.frequency}
            onChange={(e) => setDraft({ ...draft, frequency: e.target.value })}
          >
            {PAYMENT_FREQUENCIES.map((f) => (
              <option key={f} value={f}>
                {tr(`enums.freq_${f}`)}
              </option>
            ))}
          </select>
        </label>
        <label>
          {tr("categories.colType")}
          <select
            value={draft.paymentType}
            onChange={(e) => setDraft({ ...draft, paymentType: e.target.value })}
          >
            {PAYMENT_TYPES.map((pt) => (
              <option key={pt} value={pt}>
                {tr(`enums.pt_${pt}`)}
              </option>
            ))}
          </select>
        </label>
        <label>
          Category
          <BudgetCategoryPicker
            categories={categories}
            value={draft.categoryIds}
            onChange={(categoryIds) => setDraft({ ...draft, categoryIds })}
          />
        </label>
        <label className="inline-check">
          <input
            type="checkbox"
            checked={draft.includeInPlanning}
            onChange={(e) => setDraft({ ...draft, includeInPlanning: e.target.checked })}
          />
          Include in planning
        </label>
      </div>
      <div className="actions-cell">
        <button type="button" className="btn btn-sm btn-primary" onClick={save}>
          {tr("common.save")}
        </button>
        <button type="button" className="btn btn-sm" onClick={() => setEditing(null)}>
          {tr("common.cancel")}
        </button>
      </div>
    </div>
  );

  return (
    <section className="panel">
      <div className="panel-header">
        <h2>{tr("budget.plannedIrregular")}</h2>
        <span className="muted">{tr("budget.dueThisMonth")} {formatAmount(dueThisMonthTotal)}</span>
      </div>
      <p className="muted">
        Known future expenses that aren&apos;t normal monthly costs (yearly
        insurance, car tax, annual licenses…). Payments due in the selected month
        reduce flexible money. Use Fixed Commitments for normal monthly bills.
      </p>
      {editing === "new" && editor}
      {payments.length === 0 && editing !== "new" && (
        <p className="muted">{tr("budget.noPlanned")}</p>
      )}
      <ul className="envelope-list">
        {payments.map((p) =>
          editing === p.id ? (
            <li key={p.id}>{editor}</li>
          ) : (
            <li key={p.id} className="envelope-row">
              <div className="envelope-main">
                <span>
                  <strong>{p.name}</strong>
                  <span className={`badge ${STATUS_BADGE[p.status] ?? "badge-review"}`}> {p.status}</span>
                  {dueThisMonth(p) && <span className="badge badge-source-rule"> due this month</span>}
                </span>
                <span className="num">{formatAmount(p.plannedAmount)}</span>
              </div>
              <div className="envelope-sub">
                <span className="muted">
                  due {formatDate(p.dueDate)} · {p.frequency} · {p.paymentType}
                  {p.categoryNames.length > 0 ? ` · ${p.categoryNames.join(", ")}` : ""}
                  {p.includeInPlanning ? "" : " · not in planning"}
                </span>
                <span className="actions-cell">
                  <button type="button" className="btn btn-sm" onClick={() => startEdit(p)}>
                    Edit
                  </button>
                  {p.status !== "paid" && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => run(() => paymentsApi.setStatus(p.id, "paid"))}
                    >
                      Mark paid
                    </button>
                  )}
                  {p.status === "planned" && (
                    <button
                      type="button"
                      className="btn btn-sm"
                      onClick={() => run(() => paymentsApi.setStatus(p.id, "skipped"))}
                    >
                      Skip
                    </button>
                  )}
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => confirmDelete(`planned payment "${p.name}"`) && run(() => paymentsApi.delete(p.id))}
                  >
                    Delete
                  </button>
                </span>
              </div>
            </li>
          ),
        )}
      </ul>
      {editing == null && (
        <button type="button" className="btn btn-sm" onClick={startNew}>
          {tr("budget.addPlanned")}
        </button>
      )}
    </section>
  );
}
