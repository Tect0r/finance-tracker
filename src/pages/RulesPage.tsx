import { useEffect, useMemo, useState } from "react";
import { RuleForm, type RuleFormValues } from "../components/RuleForm";
import { categoriesApi, rulesApi } from "../services/api";
import { SortHeader, useSortable } from "../components/SortableTable";
import { PageHeader } from "../components/PageHeader";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { rulesAppliedMsg, rulesRecategorizedMsg } from "../services/messages";
import { t } from "../i18n";
import type { Category } from "../types/category";
import { matchTypeLabel, type Rule } from "../types/rule";

type FormState =
  | { mode: "closed" }
  | { mode: "create" }
  | { mode: "edit"; rule: Rule };

export function RulesPage() {
  const tableRef = useResizableColumns("rules");
  const [rules, setRules] = useState<Rule[]>([]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [form, setForm] = useState<FormState>({ mode: "closed" });
  const [applyMsg, setApplyMsg] = useState<string | null>(null);
  const [applying, setApplying] = useState(false);
  const [fSource, setFSource] = useState<"all" | "static" | "user_correction">("all");
  const [fStatus, setFStatus] = useState<"all" | "active" | "disabled">("all");
  const [fCategory, setFCategory] = useState<string>("all");
  const [fSearch, setFSearch] = useState("");

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      const [r, c] = await Promise.all([rulesApi.list(), categoriesApi.list()]);
      setRules(r);
      setCategories(c);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh();
  }, []);

  async function handleSubmit(values: RuleFormValues) {
    try {
      if (form.mode === "edit") {
        await rulesApi.update({
          ...values,
          id: form.rule.id,
          active: form.rule.active,
        });
      } else {
        await rulesApi.create(values);
      }
      setForm({ mode: "closed" });
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function toggleActive(rule: Rule) {
    try {
      await rulesApi.setActive(rule.id, !rule.active);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function deleteRule(rule: Rule) {
    if (
      !window.confirm(
        `${t("rules.deleteConfirmPre")} "${rule.pattern}"?\n\n${t("rules.deleteConfirmPost")}`,
      )
    )
      return;
    try {
      await rulesApi.delete(rule.id);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function applyToUncategorized() {
    setError(null);
    setApplyMsg(null);
    setApplying(true);
    try {
      const n = await rulesApi.applyToUncategorized();
      setApplyMsg(rulesAppliedMsg(n));
    } catch (e) {
      setError(String(e));
    } finally {
      setApplying(false);
    }
  }

  async function applyToAll() {
    const ok = window.confirm(t("rules.confirmApplyAll"));
    if (!ok) return;
    setError(null);
    setApplyMsg(null);
    setApplying(true);
    try {
      const n = await rulesApi.applyToAll();
      setApplyMsg(rulesRecategorizedMsg(n));
    } catch (e) {
      setError(String(e));
    } finally {
      setApplying(false);
    }
  }

  const hasCategories = categories.some((c) => c.active);
  const hasActiveRules = rules.some((r) => r.active);

  // Summary across all rules (redesign §10).
  const summary = useMemo(() => {
    let active = 0;
    let learned = 0;
    let staticN = 0;
    let disabled = 0;
    for (const r of rules) {
      if (r.active) active++;
      else disabled++;
      if (r.source === "user_correction") learned++;
      else staticN++;
    }
    return { active, learned, staticN, disabled };
  }, [rules]);

  // Filter + default newest-first (created_at desc) so new rules appear on top.
  const filtered = useMemo(() => {
    const q = fSearch.trim().toLowerCase();
    return rules
      .filter((r) => fSource === "all" || r.source === fSource)
      .filter((r) => fStatus === "all" || (fStatus === "active") === r.active)
      .filter((r) => fCategory === "all" || r.categoryId === fCategory)
      .filter(
        (r) =>
          !q ||
          r.pattern.toLowerCase().includes(q) ||
          (r.note ?? "").toLowerCase().includes(q),
      )
      .slice()
      .sort((a, b) => b.createdAt.localeCompare(a.createdAt));
  }, [rules, fSource, fStatus, fCategory, fSearch]);

  const { sorted, sort, requestSort } = useSortable(filtered, {
    matchType: (r) => matchTypeLabel(r.matchType),
    pattern: (r) => r.pattern,
    category: (r) => r.categoryName,
    source: (r) => r.source,
    priority: (r) => r.priority,
    status: (r) => (r.active ? 1 : 0),
    note: (r) => r.note,
  });

  return (
    <div className="page">
      <PageHeader title={t("nav.Rules")}>
        <button
          type="button"
          className="btn"
          disabled={!hasActiveRules || applying}
          onClick={applyToUncategorized}
        >
          {t("rules.applyToUncategorized")}
        </button>
        <button
          type="button"
          className="btn"
          disabled={!hasActiveRules || applying}
          onClick={applyToAll}
        >
          {t("rules.applyToAll")}
        </button>
        <button
          type="button"
          className="btn btn-primary"
          disabled={!hasCategories}
          onClick={() => setForm({ mode: "create" })}
        >
          {t("rules.createRule")}
        </button>
      </PageHeader>

      {applyMsg && <p className="notice-ok">{applyMsg}</p>}

      <p className="muted" style={{ marginTop: "-8px" }}>{t("rules.intro")}</p>

      {error && <p className="form-error">{error}</p>}

      <ul className="summary-stats kpi-row">
        <li className="stat-good"><span className="stat-num">{summary.active}</span>{t("rules.active")}</li>
        <li><span className="stat-num">{summary.learned}</span>{t("rules.learned")}</li>
        <li><span className="stat-num">{summary.staticN}</span>{t("rules.staticC")}</li>
        <li className="muted"><span className="stat-num">{summary.disabled}</span>{t("rules.disabled")}</li>
      </ul>

      <div className="filter-bar">
        <input
          type="search"
          placeholder={t("rules.searchPlaceholder")}
          value={fSearch}
          onChange={(e) => setFSearch(e.target.value)}
          aria-label="Search rules"
        />
        <select value={fSource} onChange={(e) => setFSource(e.target.value as typeof fSource)} aria-label="Source">
          <option value="all">{t("rules.allSources")}</option>
          <option value="static">{t("rules.staticC")}</option>
          <option value="user_correction">{t("rules.learned")}</option>
        </select>
        <select value={fStatus} onChange={(e) => setFStatus(e.target.value as typeof fStatus)} aria-label="Status">
          <option value="all">{t("rules.allStatuses")}</option>
          <option value="active">{t("rules.active")}</option>
          <option value="disabled">{t("rules.disabled")}</option>
        </select>
        <select value={fCategory} onChange={(e) => setFCategory(e.target.value)} aria-label="Category">
          <option value="all">{t("rules.allCategories")}</option>
          {categories
            .filter((c) => c.active)
            .map((c) => (
              <option key={c.id} value={c.id}>
                {c.name}
              </option>
            ))}
        </select>
        <span className="muted">{filtered.length} {t("rules.shown")}</span>
      </div>

      {loading ? (
        <p className="muted">Loading…</p>
      ) : (
        <table className="data-table" ref={tableRef}>
          <thead>
            <tr>
              <SortHeader label={t("rules.colMatchType")} sortKey="matchType" sort={sort} onSort={requestSort} />
              <SortHeader label={t("rules.colPattern")} sortKey="pattern" sort={sort} onSort={requestSort} />
              <SortHeader label={t("rules.colTargetCategory")} sortKey="category" sort={sort} onSort={requestSort} />
              <SortHeader label={t("rules.colSource")} sortKey="source" sort={sort} onSort={requestSort} />
              <SortHeader label={t("rules.colPriority")} sortKey="priority" sort={sort} onSort={requestSort} className="num" />
              <SortHeader label={t("rules.colStatus")} sortKey="status" sort={sort} onSort={requestSort} />
              <SortHeader label={t("rules.colNote")} sortKey="note" sort={sort} onSort={requestSort} />
              <th>{t("rules.colActions")}</th>
            </tr>
          </thead>
          <tbody>
            {sorted.map((r) => (
              <tr key={r.id} className={r.active ? "" : "row-inactive"}>
                <td>{matchTypeLabel(r.matchType)}</td>
                <td>
                  <code>{r.pattern}</code>
                </td>
                <td>{r.categoryName ?? "—"}</td>
                <td>
                  <span
                    className={
                      r.source === "user_correction"
                        ? "badge badge-source-learned_rule"
                        : "badge badge-source-rule"
                    }
                  >
                    {r.source === "user_correction" ? t("rules.learned") : t("rules.staticC")}
                  </span>{" "}
                  <span className="muted">{Math.round(r.confidence * 100)}%</span>
                </td>
                <td className="num">{r.priority}</td>
                <td>{r.active ? t("rules.active") : t("rules.disabled")}</td>
                <td className="muted">{r.note ?? ""}</td>
                <td className="actions-cell">
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => setForm({ mode: "edit", rule: r })}
                  >
                    {t("common.edit")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm"
                    onClick={() => toggleActive(r)}
                  >
                    {r.active ? t("rules.disable") : t("rules.enable")}
                  </button>
                  <button
                    type="button"
                    className="btn btn-sm btn-danger"
                    onClick={() => deleteRule(r)}
                  >
                    {t("common.delete")}
                  </button>
                </td>
              </tr>
            ))}
            {sorted.length === 0 && (
              <tr>
                <td colSpan={8} className="muted">
                  {rules.length === 0
                    ? t("rules.noRulesYet")
                    : t("rules.noRulesMatch")}
                </td>
              </tr>
            )}
          </tbody>
        </table>
      )}

      {form.mode !== "closed" && (
        <RuleForm
          initial={form.mode === "edit" ? form.rule : undefined}
          categories={categories}
          onSubmit={handleSubmit}
          onCancel={() => setForm({ mode: "closed" })}
        />
      )}
    </div>
  );
}
