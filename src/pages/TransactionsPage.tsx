import { Fragment, useEffect, useMemo, useState } from "react";
import { categoriesApi, rulesApi, transactionsApi, transfersApi } from "../services/api";
import { TransferPanel } from "../components/TransferPanel";
import { displayDescription, formatAmount, formatDate } from "../services/formatters";
import type { Category } from "../types/category";
import type {
  Transaction,
  TransactionFilter,
  TransactionType,
} from "../types/transaction";
import { CategorySelect } from "../components/CategorySelect";
import {
  TransactionEditDialog,
  type TransactionEditValues,
} from "../components/TransactionEditDialog";
import { NewTransactionDialog } from "../components/NewTransactionDialog";
import { RuleForm, type RuleFormValues } from "../components/RuleForm";
import { SortHeader, useSortable } from "../components/SortableTable";
import { PageHeader } from "../components/PageHeader";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { t as tr, messages } from "../i18n";
import type { NewTransaction } from "../types/transaction";

const TYPES: TransactionType[] = ["income", "expense", "transfer", "unknown"];

/** The original bank description, shown as a secondary line only when it differs
 * from the displayed (possibly enriched) description (redesign §8). */
function originalIfDifferent(t: Transaction): string | null {
  const original = t.originalDescription ?? t.description;
  return original && original !== displayDescription(t) ? original : null;
}

/** Provenance badges for a transaction's description cell (redesign §8). */
function TxBadges({ t }: { t: Transaction }) {
  const badges: { label: string; cls: string }[] = [];
  if (t.externalSource === "paypal_csv") badges.push({ label: "PayPal", cls: "badge-paypal" });
  if (t.isUserConfirmed || t.predictionSource === "manual")
    badges.push({ label: "Manual", cls: "badge-manual" });
  else if (t.predictionSource === "rule") badges.push({ label: "Rule", cls: "badge-rule" });
  else if (t.predictionSource === "learned_rule") badges.push({ label: "Learned", cls: "badge-rule" });
  else if (t.predictionSource === "ml_model") badges.push({ label: "ML", cls: "badge-ml" });
  if (t.needsReview) badges.push({ label: "Review", cls: "badge-review" });
  if (t.transferLinkId)
    badges.unshift({ label: `⇄ ${tr("tx.transferBadge")}`, cls: "badge-transfer" });
  if (badges.length === 0) return null;
  return (
    <span className="tx-badges">
      {badges.map((b) => (
        <span key={b.label} className={`badge ${b.cls}`}>
          {b.label}
        </span>
      ))}
    </span>
  );
}

const EMPTY_FILTER: TransactionFilter = {
  month: null,
  year: null,
  categoryId: null,
  txType: null,
  search: null,
  onlyUncategorized: false,
  onlyNeedsReview: false,
  includeIgnored: false,
};

export function TransactionsPage() {
  const tableRef = useResizableColumns("transactions");
  const [transactions, setTransactions] = useState<Transaction[]>([]);
  const [categories, setCategories] = useState<Category[]>([]);
  const [months, setMonths] = useState<string[]>([]);
  const [filter, setFilter] = useState<TransactionFilter>(EMPTY_FILTER);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  const [selected, setSelected] = useState<Set<string>>(new Set());
  // PayPal-enriched rows the user has expanded to inspect the PayPal details.
  const [expanded, setExpanded] = useState<Set<string>>(new Set());
  const [bulkCategory, setBulkCategory] = useState<string | null>(null);
  const [editing, setEditing] = useState<Transaction | null>(null);
  const [ruleFrom, setRuleFrom] = useState<Transaction | null>(null);
  const [adding, setAdding] = useState(false);
  const [showTransfers, setShowTransfers] = useState(false);

  async function loadMeta() {
    try {
      const [c, m] = await Promise.all([
        categoriesApi.list(),
        transactionsApi.months(),
      ]);
      setCategories(c);
      setMonths(m);
    } catch (e) {
      setError(String(e));
    }
  }

  async function loadTransactions() {
    setLoading(true);
    setError(null);
    try {
      setTransactions(await transactionsApi.list(filter));
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    loadMeta();
  }, []);

  useEffect(() => {
    loadTransactions();
    setSelected(new Set());
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [filter]);

  async function refresh() {
    await Promise.all([loadTransactions(), loadMeta()]);
  }

  async function linkSelectedAsTransfer() {
    const [a, b] = [...selected];
    try {
      await transfersApi.link(a, b);
      setSelected(new Set());
      await loadTransactions();
    } catch (e) {
      setError(String(e));
    }
  }

  async function unlinkTransfer(t: Transaction) {
    try {
      await transfersApi.unlink(t.id);
      await loadTransactions();
    } catch (e) {
      setError(String(e));
    }
  }

  function patch(p: Partial<TransactionFilter>) {
    setFilter((f) => ({ ...f, ...p }));
  }

  const allSelected =
    transactions.length > 0 && selected.size === transactions.length;

  function toggleAll() {
    setSelected(
      allSelected ? new Set() : new Set(transactions.map((t) => t.id)),
    );
  }

  function toggleOne(id: string) {
    setSelected((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  function toggleExpanded(id: string) {
    setExpanded((s) => {
      const next = new Set(s);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  }

  async function saveEdit(values: TransactionEditValues) {
    if (!editing) return;
    try {
      const { tags: _tags, ...rest } = values;
      await transactionsApi.update({ id: editing.id, ...rest });
      setEditing(null);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function applyBulkCategory() {
    if (!bulkCategory || selected.size === 0) return;
    try {
      await transactionsApi.bulkSetCategory([...selected], bulkCategory);
      setSelected(new Set());
      setBulkCategory(null);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function deleteSelected() {
    if (selected.size === 0) return;
    const ok = window.confirm(
      `${tr("common.deletePrefix")} ${selected.size} ${tr("tx.selectedTransactions")}?\n\n${tr("common.cannotUndo")}`,
    );
    if (!ok) return;
    try {
      await transactionsApi.delete([...selected]);
      setSelected(new Set());
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function deleteOne(t: Transaction) {
    if (!window.confirm(`${tr("common.deletePrefix")} "${t.description}"?\n\n${tr("common.cannotUndo")}`)) return;
    try {
      await transactionsApi.delete([t.id]);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function createTransaction(values: NewTransaction) {
    try {
      await transactionsApi.create(values);
      setAdding(false);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  // Year/month filter dropdowns derived from filter.month / filter.year.
  const years = Array.from(new Set(months.map((m) => m.slice(0, 4)))).sort().reverse();
  const yearSel = filter.month ? filter.month.slice(0, 4) : filter.year ?? "";
  const monthSel = filter.month ? filter.month.slice(5, 7) : "";

  function changeYear(y: string) {
    if (y === "") {
      patch({ year: null, month: null });
    } else if (monthSel) {
      patch({ month: `${y}-${monthSel}`, year: null });
    } else {
      patch({ year: y, month: null });
    }
  }
  function changeMonth(mm: string) {
    if (mm === "") {
      patch({ month: null, year: yearSel || null });
      return;
    }
    const y = yearSel || years[0] || String(new Date().getFullYear());
    patch({ month: `${y}-${mm}`, year: null });
  }

  async function createRule(values: RuleFormValues) {
    try {
      await rulesApi.create(values);
      setRuleFrom(null);
    } catch (e) {
      setError(String(e));
    }
  }

  const { sorted, sort, requestSort } = useSortable(transactions, {
    date: (t) => t.date,
    description: (t) => displayDescription(t),
    amount: (t) => t.amount,
    type: (t) => t.type,
    category: (t) => t.categoryName,
    account: (t) => t.accountName,
    notes: (t) => t.notes,
  });

  const selectedTransaction = useMemo(() => {
    if (selected.size !== 1) return null;
    const id = [...selected][0];
    return transactions.find((t) => t.id === id) ?? null;
  }, [selected, transactions]);

  return (
    <div className="page">
      <PageHeader title={tr("nav.Transactions")}>
        <span className="muted">
          {transactions.length} {tr("tx.shown")}
        </span>
        <button
          type="button"
          className="btn btn-primary btn-sm"
          onClick={() => setAdding(true)}
        >
          {tr("tx.addTransaction")}
        </button>
      </PageHeader>

      <div className="filter-bar">
        <input
          type="search"
          placeholder={tr("tx.searchPlaceholder")}
          value={filter.search ?? ""}
          onChange={(e) => patch({ search: e.target.value || null })}
        />
        <select value={yearSel} onChange={(e) => changeYear(e.target.value)} aria-label="Year">
          <option value="">{tr("tx.allYears")}</option>
          {years.map((y) => (
            <option key={y} value={y}>
              {y}
            </option>
          ))}
        </select>
        <select value={monthSel} onChange={(e) => changeMonth(e.target.value)} aria-label="Month">
          <option value="">{tr("tx.allMonths")}</option>
          {messages().months.map((name, i) => (
            <option key={i} value={String(i + 1).padStart(2, "0")}>
              {name}
            </option>
          ))}
        </select>
        <CategorySelect
          categories={categories}
          value={filter.categoryId}
          onChange={(id) => patch({ categoryId: id })}
          placeholder={tr("tx.allCategories")}
          includeInactive
        />
        <select
          value={filter.txType ?? ""}
          onChange={(e) =>
            patch({ txType: (e.target.value || null) as TransactionType | null })
          }
        >
          <option value="">{tr("tx.allTypes")}</option>
          {TYPES.map((ty) => (
            <option key={ty} value={ty}>
              {tr(`txType.${ty}`)}
            </option>
          ))}
        </select>
        <label className="checkbox-inline">
          <input
            type="checkbox"
            checked={filter.onlyUncategorized}
            onChange={(e) => patch({ onlyUncategorized: e.target.checked })}
          />
          {tr("tx.onlyUncategorized")}
        </label>
        <label className="checkbox-inline">
          <input
            type="checkbox"
            checked={filter.onlyNeedsReview}
            onChange={(e) => patch({ onlyNeedsReview: e.target.checked })}
          />
          {tr("tx.needsReview")}
        </label>
        <label className="checkbox-inline">
          <input
            type="checkbox"
            checked={filter.includeIgnored}
            onChange={(e) => patch({ includeIgnored: e.target.checked })}
          />
          {tr("tx.showIgnored")}
        </label>
        <button
          type="button"
          className="btn btn-sm"
          onClick={() => setFilter(EMPTY_FILTER)}
        >
          {tr("common.reset")}
        </button>
      </div>

      {selected.size > 0 && (
        <div className="bulk-bar">
          <strong>
            {selected.size} {tr("tx.selected")}
          </strong>
          <CategorySelect
            categories={categories}
            value={bulkCategory}
            onChange={setBulkCategory}
            placeholder={tr("tx.chooseCategory")}
          />
          <button
            type="button"
            className="btn btn-sm"
            disabled={!bulkCategory}
            onClick={applyBulkCategory}
          >
            {tr("tx.bulkCategorize")}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={!selectedTransaction}
            title={selectedTransaction ? tr("tx.createRuleHint") : tr("tx.selectOneHint")}
            onClick={() =>
              selectedTransaction && setRuleFrom(selectedTransaction)
            }
          >
            {tr("tx.createRuleFromSelected")}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            disabled={selected.size !== 2}
            title={tr("tx.linkTransferHint")}
            onClick={linkSelectedAsTransfer}
          >
            {tr("tx.linkTransfer")}
          </button>
          <button type="button" className="btn btn-sm" onClick={deleteSelected}>
            {tr("tx.deleteSelected")}
          </button>
          <button
            type="button"
            className="btn btn-sm"
            onClick={() => setSelected(new Set())}
          >
            {tr("common.clear")}
          </button>
        </div>
      )}

      {error && <p className="form-error">{error}</p>}

      <p>
        <button
          type="button"
          className="btn btn-sm"
          aria-expanded={showTransfers}
          onClick={() => setShowTransfers((v) => !v)}
        >
          ⇄ {showTransfers ? tr("tx.transferHide") : tr("tx.transferShow")}
        </button>
      </p>
      {showTransfers && <TransferPanel onChanged={loadTransactions} />}

      {loading ? (
        <p className="muted">{tr("common.loading")}</p>
      ) : (
        <div className="table-scroll">
          <table className="data-table" ref={tableRef}>
            <thead>
              <tr>
                <th className="check-col">
                  <input
                    type="checkbox"
                    checked={allSelected}
                    onChange={toggleAll}
                  />
                </th>
                <SortHeader label={tr("tx.colDate")} sortKey="date" sort={sort} onSort={requestSort} />
                <SortHeader label={tr("tx.colDescription")} sortKey="description" sort={sort} onSort={requestSort} />
                <SortHeader label={tr("tx.colAmount")} sortKey="amount" sort={sort} onSort={requestSort} className="num" />
                <SortHeader label={tr("tx.colType")} sortKey="type" sort={sort} onSort={requestSort} />
                <SortHeader label={tr("tx.colCategory")} sortKey="category" sort={sort} onSort={requestSort} />
                <SortHeader label={tr("tx.colAccount")} sortKey="account" sort={sort} onSort={requestSort} />
                <SortHeader label={tr("tx.colNotes")} sortKey="notes" sort={sort} onSort={requestSort} />
                <th></th>
              </tr>
            </thead>
            <tbody>
              {sorted.map((t) => {
                const isPaypal = t.externalSource === "paypal_csv";
                const isOpen = expanded.has(t.id);
                return (
                  <Fragment key={t.id}>
                    <tr className={t.ignored ? "row-inactive" : ""}>
                      <td className="check-col">
                        <input
                          type="checkbox"
                          checked={selected.has(t.id)}
                          onChange={() => toggleOne(t.id)}
                        />
                      </td>
                      <td>{formatDate(t.date)}</td>
                      <td>
                        {isPaypal ? (
                          <button
                            type="button"
                            className="pp-disclosure"
                            onClick={() => toggleExpanded(t.id)}
                            title={tr("tx.showPaypalDetails")}
                          >
                            <span className="pp-caret">{isOpen ? "▾" : "▸"}</span>
                            {displayDescription(t)}
                          </button>
                        ) : (
                          displayDescription(t)
                        )}
                        <TxBadges t={t} />
                        {t.ignored && <span className="col-tag">ignored</span>}
                        {originalIfDifferent(t) && (
                          <div className="tx-secondary" title={originalIfDifferent(t) ?? undefined}>
                            {originalIfDifferent(t)}
                          </div>
                        )}
                      </td>
                      <td
                        className={
                          t.amount < 0 ? "num amount-neg" : "num amount-pos"
                        }
                      >
                        {formatAmount(t.amount)}
                      </td>
                      <td>{tr(`txType.${t.type}`)}</td>
                      <td>
                        {t.categoryName ?? <span className="muted">—</span>}
                      </td>
                      <td className="muted">{t.accountName ?? ""}</td>
                      <td className="muted">{t.notes ?? ""}</td>
                      <td className="actions-cell">
                        {t.transferLinkId && (
                          <button
                            type="button"
                            className="btn btn-sm"
                            title={tr("tx.transferTitle")}
                            onClick={() => unlinkTransfer(t)}
                          >
                            {tr("tx.unlinkTransfer")}
                          </button>
                        )}
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() => setEditing(t)}
                        >
                          {tr("common.edit")}
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm btn-danger"
                          onClick={() => deleteOne(t)}
                        >
                          {tr("common.delete")}
                        </button>
                      </td>
                    </tr>
                    {isPaypal && isOpen && (
                      <tr className="pp-detail-row">
                        <td></td>
                        <td colSpan={8}>
                          <div className="pp-detail">
                            <div>
                              <span className="muted">{tr("tx.originalBankDescription")}</span>
                              <span>{t.originalDescription ?? t.description}</span>
                            </div>
                            {t.enrichedDescription && (
                              <div>
                                <span className="muted">{tr("tx.paypalDescription")}</span>
                                <span>{t.enrichedDescription}</span>
                              </div>
                            )}
                            {t.merchantName && (
                              <div>
                                <span className="muted">{tr("tx.paypalMerchant")}</span>
                                <span>{t.merchantName}</span>
                              </div>
                            )}
                            {t.paypalArticleName && (
                              <div>
                                <span className="muted">{tr("tx.paypalArticle")}</span>
                                <span>{t.paypalArticleName}</span>
                              </div>
                            )}
                            {t.extractedBankMerchant && (
                              <div>
                                <span className="muted">{tr("tx.bankMerchant")}</span>
                                <span>{t.extractedBankMerchant}</span>
                              </div>
                            )}
                            {t.enrichmentReason && (
                              <div>
                                <span className="muted">{tr("tx.matchReason")}</span>
                                <span>{t.enrichmentReason}</span>
                              </div>
                            )}
                            <div>
                              <span className="muted">{tr("tx.confidence")}</span>
                              <span>{Math.round(t.enrichmentConfidence * 100)}%</span>
                            </div>
                          </div>
                        </td>
                      </tr>
                    )}
                  </Fragment>
                );
              })}
              {transactions.length === 0 && (
                <tr>
                  <td colSpan={9} className="muted">
                    No transactions match the current filters. Import a CSV from
                    the Import screen to get started.
                  </td>
                </tr>
              )}
            </tbody>
          </table>
        </div>
      )}

      {editing && (
        <TransactionEditDialog
          transaction={editing}
          categories={categories}
          onSubmit={saveEdit}
          onCancel={() => setEditing(null)}
          onCreateRule={(t) => {
            setEditing(null);
            setRuleFrom(t);
          }}
        />
      )}

      {ruleFrom && (
        <RuleForm
          categories={categories}
          presetPattern={ruleFrom.description}
          presetCategoryId={ruleFrom.categoryId ?? undefined}
          onSubmit={createRule}
          onCancel={() => setRuleFrom(null)}
        />
      )}

      {adding && (
        <NewTransactionDialog
          categories={categories}
          onSubmit={createTransaction}
          onCancel={() => setAdding(false)}
        />
      )}
    </div>
  );
}
