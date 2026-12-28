import { useEffect, useMemo, useState } from "react";
import {
  CategoryForm,
  type CategoryFormValues,
} from "../components/CategoryForm";
import { categoriesApi } from "../services/api";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { QuickPickEditor } from "../components/QuickPickEditor";
import { PageHeader } from "../components/PageHeader";
import { t } from "../i18n";
import type { Category } from "../types/category";

interface CategoryRow {
  category: Category;
  isParent: boolean;
  isChild: boolean;
}

/** Order categories as parent groups: each top-level category followed by its
 *  (indented) subcategories, sorted by sort order then name. */
function buildHierarchy(categories: Category[]): CategoryRow[] {
  const byOrder = (a: Category, b: Category) =>
    a.sortOrder - b.sortOrder || a.name.localeCompare(b.name);
  const childrenOf = (id: string) =>
    categories.filter((c) => c.parentId === id).sort(byOrder);
  const topLevel = categories.filter((c) => c.parentId == null).sort(byOrder);

  const rows: CategoryRow[] = [];
  const emitted = new Set<string>();
  for (const parent of topLevel) {
    const kids = childrenOf(parent.id);
    rows.push({ category: parent, isParent: kids.length > 0, isChild: false });
    emitted.add(parent.id);
    for (const kid of kids) {
      rows.push({ category: kid, isParent: false, isChild: true });
      emitted.add(kid.id);
    }
  }
  // Any leftover (e.g. a subcategory whose parent is hidden) shown at the end.
  for (const c of categories) {
    if (!emitted.has(c.id)) rows.push({ category: c, isParent: false, isChild: true });
  }
  return rows;
}

type FormState =
  | { mode: "closed" }
  | { mode: "create" }
  | { mode: "edit"; category: Category };

export function CategoriesPage() {
  const tableRef = useResizableColumns("categories");
  const [categories, setCategories] = useState<Category[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [form, setForm] = useState<FormState>({ mode: "closed" });
  const [showInactive, setShowInactive] = useState(true);
  const [showQuickPicks, setShowQuickPicks] = useState(false);

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      setCategories(await categoriesApi.list());
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  const visible = showInactive
    ? categories
    : categories.filter((c) => c.active);

  const rows = useMemo(() => buildHierarchy(visible), [visible]);

  async function handleSubmit(values: CategoryFormValues) {
    // Let errors propagate to the form so they show inside the modal (the
    // page-level error banner sits behind the modal backdrop). On success we
    // close the form and refresh.
    if (form.mode === "edit") {
      await categoriesApi.update({ ...values, id: form.category.id, active: form.category.active });
    } else {
      await categoriesApi.create(values);
    }
    setForm({ mode: "closed" });
    await refresh();
  }

  async function toggleActive(category: Category) {
    try {
      await categoriesApi.setActive(category.id, !category.active);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function deleteCategory(category: Category) {
    if (
      !window.confirm(
        `${t("categories.deleteConfirmPre")} "${category.name}"?\n\n${t("categories.deleteConfirmPost")}`,
      )
    )
      return;
    setError(null);
    setNotice(null);
    try {
      await categoriesApi.delete(category.id);
      setNotice(`${t("categories.deletedNotice")} "${category.name}".`);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page">
      <PageHeader title={t("nav.Categories")}>
        <label className="checkbox-inline">
          <input
            type="checkbox"
            checked={showInactive}
            onChange={(e) => setShowInactive(e.target.checked)}
          />
          {t("categories.showArchived")}
        </label>
        <button
          type="button"
          className="btn"
          onClick={() => setShowQuickPicks(true)}
        >
          {t("categories.customizeQuickPicks")}
        </button>
        <button
          type="button"
          className="btn btn-primary"
          onClick={() => setForm({ mode: "create" })}
        >
          {t("categories.createCategory")}
        </button>
      </PageHeader>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {loading ? (
        <p className="muted">{t("common.loading")}</p>
      ) : (
        <table className="data-table" ref={tableRef}>
          <thead>
            <tr>
              <th>{t("categories.colName")}</th>
              <th>{t("categories.colType")}</th>
              <th>{t("categories.colCounts")}</th>
              <th>{t("categories.colPlanning")}</th>
              <th className="num">{t("categories.colMonthlyBudget")}</th>
              <th>{t("categories.colStatus")}</th>
              <th>{t("categories.colActions")}</th>
            </tr>
          </thead>
          <tbody>
            {rows.map(({ category: c, isParent, isChild }) => (
              <tr
                key={c.id}
                className={`${c.active ? "" : "row-inactive"} ${
                  isParent ? "cat-parent-row" : ""
                }`}
              >
                <td className={isChild ? "cat-child-name" : "cat-name"}>
                  {c.name}
                  {isParent && <span className="cat-group-tag">{t("categories.group")}</span>}
                </td>
                <td>
                  <span className={`badge badge-${c.type}`}>{t(`enums.cat_${c.type}`)}</span>
                </td>
                <td>
                  {c.countsAsExpense
                    ? t("categories.expense")
                    : c.countsAsIncome
                      ? t("categories.income")
                      : "—"}
                </td>
                <td>
                  <span className="muted">
                    {c.spendingRole} · {c.costBehavior}
                    {c.isBudgetable ? ` · ${t("categories.budgetable")}` : ""}
                  </span>
                </td>
                <td className="num">
                  {c.monthlyBudget != null ? c.monthlyBudget.toFixed(2) : "—"}
                </td>
                <td>{c.active ? t("categories.active") : t("categories.archived")}</td>
                <td className="actions-cell">
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setForm({ mode: "edit", category: c })}
                  >
                    {t("common.edit")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => toggleActive(c)}
                  >
                    {c.active ? t("categories.archive") : t("categories.restore")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => deleteCategory(c)}
                  >
                    {t("common.delete")}
                  </button>
                </td>
              </tr>
            ))}
            {rows.length === 0 && (
              <tr>
                <td colSpan={7} className="muted">
                  {t("categories.none")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      )}

      {form.mode !== "closed" && (
        <CategoryForm
          initial={form.mode === "edit" ? form.category : undefined}
          categories={categories}
          onSubmit={handleSubmit}
          onCancel={() => setForm({ mode: "closed" })}
        />
      )}


      {showQuickPicks && (
        <QuickPickEditor
          categories={categories}
          onClose={() => setShowQuickPicks(false)}
        />
      )}
    </div>
  );
}
