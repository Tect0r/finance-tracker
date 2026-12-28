import { useState } from "react";
import {
  CATEGORY_TYPES,
  COST_BEHAVIORS,
  SPENDING_ROLES,
  type Category,
  type CategoryType,
  type CostBehavior,
  type SpendingRole,
} from "../types/category";

export interface CategoryFormValues {
  name: string;
  type: CategoryType;
  parentId: string | null;
  monthlyBudget: number | null;
  description: string | null;
  countsAsExpense: boolean;
  countsAsIncome: boolean;
  sortOrder: number;
  costBehavior: CostBehavior;
  spendingRole: SpendingRole;
  isBudgetable: boolean;
}

interface CategoryFormProps {
  /** When editing, the category being edited; undefined when creating. */
  initial?: Category;
  /** Other categories, used to populate the optional parent selector. */
  categories: Category[];
  onSubmit: (values: CategoryFormValues) => void | Promise<void>;
  onCancel: () => void;
}

/** Default accounting flags for a category type (matches the backend). */
function defaultFlags(type: CategoryType): {
  countsAsExpense: boolean;
  countsAsIncome: boolean;
} {
  if (type === "income") return { countsAsExpense: false, countsAsIncome: true };
  if (type === "expense") return { countsAsExpense: true, countsAsIncome: false };
  // internal / review count as neither.
  return { countsAsExpense: false, countsAsIncome: false };
}

/** Default planning metadata for a category type (matches the backend). */
function defaultPlanning(type: CategoryType): {
  costBehavior: CostBehavior;
  spendingRole: SpendingRole;
  isBudgetable: boolean;
} {
  if (type === "income")
    return { costBehavior: "income", spendingRole: "income", isBudgetable: false };
  if (type === "internal")
    return { costBehavior: "internal", spendingRole: "internal", isBudgetable: false };
  if (type === "review")
    return { costBehavior: "review", spendingRole: "review", isBudgetable: false };
  return { costBehavior: "variable", spendingRole: "want", isBudgetable: true };
}

export function CategoryForm({
  initial,
  categories,
  onSubmit,
  onCancel,
}: CategoryFormProps) {
  const [name, setName] = useState(initial?.name ?? "");
  const [type, setType] = useState<CategoryType>(initial?.type ?? "expense");
  const [parentId, setParentId] = useState<string>(initial?.parentId ?? "");
  const [budget, setBudget] = useState<string>(
    initial?.monthlyBudget != null ? String(initial.monthlyBudget) : "",
  );
  const [description, setDescription] = useState<string>(
    initial?.description ?? "",
  );
  const [countsAsExpense, setCountsAsExpense] = useState<boolean>(
    initial ? initial.countsAsExpense : defaultFlags("expense").countsAsExpense,
  );
  const [countsAsIncome, setCountsAsIncome] = useState<boolean>(
    initial ? initial.countsAsIncome : defaultFlags("expense").countsAsIncome,
  );
  const [sortOrder, setSortOrder] = useState<string>(
    initial != null ? String(initial.sortOrder) : "1000",
  );
  const [costBehavior, setCostBehavior] = useState<CostBehavior>(
    initial?.costBehavior ?? defaultPlanning("expense").costBehavior,
  );
  const [spendingRole, setSpendingRole] = useState<SpendingRole>(
    initial?.spendingRole ?? defaultPlanning("expense").spendingRole,
  );
  const [isBudgetable, setIsBudgetable] = useState<boolean>(
    initial ? initial.isBudgetable : defaultPlanning("expense").isBudgetable,
  );
  const [error, setError] = useState<string | null>(null);

  // Only top-level categories may be parents (the system allows two levels).
  const isParent = initial
    ? categories.some((c) => c.parentId === initial.id)
    : false;
  const parentOptions = categories.filter(
    (c) => c.id !== initial?.id && c.parentId == null,
  );

  function changeType(next: CategoryType) {
    setType(next);
    // Reset the accounting flags + planning metadata to the new type's
    // defaults; the user can still override them below.
    const flags = defaultFlags(next);
    setCountsAsExpense(flags.countsAsExpense);
    setCountsAsIncome(flags.countsAsIncome);
    const planning = defaultPlanning(next);
    setCostBehavior(planning.costBehavior);
    setSpendingRole(planning.spendingRole);
    setIsBudgetable(planning.isBudgetable);
  }

  const [submitting, setSubmitting] = useState(false);

  async function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (name.trim().length === 0) {
      setError("Name is required.");
      return;
    }
    if (countsAsExpense && countsAsIncome) {
      setError("A category cannot count as both income and expense.");
      return;
    }
    let monthlyBudget: number | null = null;
    if (budget.trim() !== "") {
      const parsed = Number(budget.replace(",", "."));
      if (Number.isNaN(parsed) || parsed < 0) {
        setError("Monthly budget must be a non-negative number.");
        return;
      }
      monthlyBudget = parsed;
    }
    const order = Number(sortOrder);
    if (sortOrder.trim() === "" || Number.isNaN(order)) {
      setError("Sort order must be a number.");
      return;
    }
    setError(null);
    setSubmitting(true);
    try {
      await onSubmit({
        name: name.trim(),
        type,
        parentId: parentId === "" ? null : parentId,
        monthlyBudget,
        description: description.trim() === "" ? null : description.trim(),
        countsAsExpense,
        countsAsIncome,
        sortOrder: order,
        costBehavior,
        spendingRole,
        isBudgetable,
      });
    } catch (err) {
      setError(String(err));
    } finally {
      setSubmitting(false);
    }
  }

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h2>{initial ? "Edit category" : "Create category"}</h2>
        <form onSubmit={handleSubmit}>
          <label>
            Name
            <input
              type="text"
              value={name}
              autoFocus
              onChange={(e) => setName(e.target.value)}
            />
          </label>

          <label>
            Type
            <select
              value={type}
              onChange={(e) => changeType(e.target.value as CategoryType)}
            >
              {CATEGORY_TYPES.map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </label>

          <label>
            Parent category (optional)
            <select
              value={parentId}
              disabled={isParent}
              onChange={(e) => setParentId(e.target.value)}
            >
              <option value="">— none (top-level) —</option>
              {parentOptions.map((c) => (
                <option key={c.id} value={c.id}>
                  {c.name}
                </option>
              ))}
            </select>
          </label>
          {isParent && (
            <p className="muted">
              This category has subcategories, so it must stay top-level (only
              two levels are allowed).
            </p>
          )}

          <fieldset className="form-flags">
            <legend>Counts toward</legend>
            <label className="checkbox-inline">
              <input
                type="checkbox"
                checked={countsAsExpense}
                onChange={(e) => {
                  setCountsAsExpense(e.target.checked);
                  if (e.target.checked) setCountsAsIncome(false);
                }}
              />
              Expense totals
            </label>
            <label className="checkbox-inline">
              <input
                type="checkbox"
                checked={countsAsIncome}
                onChange={(e) => {
                  setCountsAsIncome(e.target.checked);
                  if (e.target.checked) setCountsAsExpense(false);
                }}
              />
              Income totals
            </label>
          </fieldset>

          <label>
            Cost behavior
            <select
              value={costBehavior}
              onChange={(e) => setCostBehavior(e.target.value as CostBehavior)}
            >
              {COST_BEHAVIORS.map((b) => (
                <option key={b} value={b}>
                  {b}
                </option>
              ))}
            </select>
          </label>

          <label>
            Spending role
            <select
              value={spendingRole}
              onChange={(e) => setSpendingRole(e.target.value as SpendingRole)}
            >
              {SPENDING_ROLES.map((r) => (
                <option key={r} value={r}>
                  {r}
                </option>
              ))}
            </select>
          </label>

          <label className="checkbox-inline">
            <input
              type="checkbox"
              checked={isBudgetable}
              onChange={(e) => setIsBudgetable(e.target.checked)}
            />
            Can receive a monthly budget
          </label>

          <label>
            Monthly budget (optional)
            <input
              type="text"
              inputMode="decimal"
              placeholder="e.g. 300"
              value={budget}
              onChange={(e) => setBudget(e.target.value)}
            />
          </label>

          <label>
            Sort order
            <input
              type="number"
              value={sortOrder}
              onChange={(e) => setSortOrder(e.target.value)}
            />
          </label>

          <label>
            Description (optional)
            <textarea
              value={description}
              rows={2}
              onChange={(e) => setDescription(e.target.value)}
            />
          </label>

          {error && <p className="form-error">{error}</p>}

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onCancel} disabled={submitting}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary" disabled={submitting}>
              {submitting ? "Saving…" : initial ? "Save changes" : "Create"}
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
