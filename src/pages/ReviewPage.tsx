import { useEffect, useState } from "react";
import type { Section } from "../components/Navigation";
import { CategorySelect } from "../components/CategorySelect";
import { SortHeader, useSortable } from "../components/SortableTable";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { categoriesApi, rulesApi, transactionsApi } from "../services/api";
import type { Category } from "../types/category";
import type { Transaction } from "../types/transaction";
import { displayDescription, formatAmount, formatDate, formatPercent } from "../services/formatters";
import { EmptyState } from "../components/EmptyState";
import { PageHeader } from "../components/PageHeader";
import { reapplyMsg } from "../services/messages";
import { t } from "../i18n";

interface ReviewPageProps {
  onNavigate?: (section: Section) => void;
}

/** Human-readable "why is this here?" explanation (spec §39.3 explainability). */
function explain(tx: Transaction): string {
  if (tx.categoryId === "credit_card_payment") {
    return "Credit-card settlement — flagged so card spending isn't hidden. Confirm only if you've imported the card's own transactions.";
  }
  switch (tx.predictionSource) {
    case "unknown":
      return "No rule matched — pick a category to confirm.";
    case "rule":
      return `Rule prediction${tx.categoryName ? ` → ${tx.categoryName}` : ""} at ${formatPercent(
        tx.predictionConfidence * 100,
      )} confidence (below the auto-assign threshold).`;
    case "learned_rule":
      return "Learned from a previous correction — confirm or change.";
    case "ml_model":
      return `Suggested by the local classifier at ${formatPercent(
        tx.predictionConfidence * 100,
      )} confidence.`;
    default:
      return "Needs review.";
  }
}

/**
 * Review queue (Phase 11): every transaction the rule engine was unsure about —
 * unknown descriptions and low-confidence matches — with an explanation and a
 * one-step way to confirm or correct the category. Confirming marks the
 * transaction as user-confirmed so rules never overwrite it again.
 */
export function ReviewPage({ onNavigate }: ReviewPageProps) {
  const tableRef = useResizableColumns("review");
  const [categories, setCategories] = useState<Category[]>([]);
  const [rows, setRows] = useState<Transaction[]>([]);
  const [picks, setPicks] = useState<Record<string, string | null>>({});
  const [learn, setLearn] = useState<Record<string, boolean>>({});
  const [loading, setLoading] = useState(true);
  const [busyId, setBusyId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [reapplying, setReapplying] = useState(false);
  const [notice, setNotice] = useState<string | null>(null);

  async function load() {
    setLoading(true);
    setError(null);
    try {
      const [cats, txs] = await Promise.all([
        categoriesApi.list(),
        transactionsApi.list({
          month: null,
          year: null,
          categoryId: null,
          txType: null,
          search: null,
          onlyUncategorized: false,
          onlyNeedsReview: true,
          includeIgnored: false,
        }),
      ]);
      setCategories(cats);
      setRows(txs);
      setPicks(
        Object.fromEntries(txs.map((t) => [t.id, t.predictedCategoryId])),
      );
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    void load();
  }, []);

  async function reapplyRules() {
    setReapplying(true);
    setError(null);
    setNotice(null);
    try {
      const s = await rulesApi.reapplyToReview();
      setNotice(reapplyMsg(s.reapplied, s.categorized, s.stillNeedReview));
      await load();
    } catch (e) {
      setError(String(e));
    } finally {
      setReapplying(false);
    }
  }

  const { sorted, sort, requestSort } = useSortable(rows, {
    date: (t) => t.date,
    description: (t) => displayDescription(t),
    amount: (t) => t.amount,
    why: (t) => t.predictionSource,
  });

  async function confirm(tx: Transaction, categoryId: string | null) {
    if (!categoryId) {
      setError("Choose a category before confirming.");
      return;
    }
    setBusyId(tx.id);
    setError(null);
    try {
      await transactionsApi.update({
        id: tx.id,
        categoryId,
        note: tx.notes,
        ignored: tx.ignored,
        createLearnedRule: learn[tx.id] === true,
      });
      // Confirmed rows leave the queue.
      setRows((prev) => prev.filter((r) => r.id !== tx.id));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusyId(null);
    }
  }

  return (
    <div className="page">
      <PageHeader title={t("nav.Review")}>
        <span className="muted">
          {loading ? t("common.loading") : `${rows.length} ${t("review.toReview")}`}
        </span>
        <button
          type="button"
          className="btn btn-sm"
          disabled={reapplying || loading}
          onClick={reapplyRules}
          title={t("review.reapplyHint")}
        >
          {reapplying ? t("review.reapplying") : t("review.reapply")}
        </button>
      </PageHeader>

      {error && <div className="form-error">{error}</div>}
      {notice && <p className="notice-ok">{notice}</p>}

      <p className="banner-info">{t("review.bannerInfo")}</p>

      {!loading && rows.length === 0 && (
        <EmptyState
          title={t("review.nothingTitle")}
          message={t("review.nothingMessage")}
        >
          <button type="button" className="btn btn-primary" onClick={() => onNavigate?.("Import")}>
            {t("common.import")}
          </button>
          <button type="button" className="btn" onClick={() => onNavigate?.("Transactions")}>
            {t("common.viewTransactions")}
          </button>
          <button type="button" className="btn" onClick={reapplyRules} disabled={reapplying}>
            {t("common.reapplyRules")}
          </button>
        </EmptyState>
      )}

      {rows.length > 0 && (
        <div className="table-scroll">
          <table className="data-table" ref={tableRef}>
            <thead>
              <tr>
                <SortHeader label={t("review.colDate")} sortKey="date" sort={sort} onSort={requestSort} />
                <SortHeader label={t("review.colDescription")} sortKey="description" sort={sort} onSort={requestSort} />
                <SortHeader label={t("review.colAmount")} sortKey="amount" sort={sort} onSort={requestSort} className="num" />
                <SortHeader label={t("review.colWhy")} sortKey="why" sort={sort} onSort={requestSort} />
                <th>{t("review.colCategory")}</th>
                <th>{t("review.colLearn")}</th>
                <th></th>
              </tr>
            </thead>
            <tbody>
              {sorted.map((tx) => {
                const pick = picks[tx.id] ?? null;
                return (
                  <tr key={tx.id}>
                    <td>{formatDate(tx.date)}</td>
                    <td>
                      {displayDescription(tx)}
                      {tx.externalSource === "paypal_csv" && (
                        <span className="badge badge-income paypal-badge" title={t("review.paypalEnrichedTitle")}>
                          {" "}
                          PayPal
                        </span>
                      )}
                    </td>
                    <td className={tx.amount < 0 ? "amount-neg num" : "amount-pos num"}>
                      {formatAmount(tx.amount)}
                    </td>
                    <td className="muted">{explain(tx)}</td>
                    <td>
                      <CategorySelect
                        categories={categories}
                        value={pick}
                        onChange={(id) =>
                          setPicks((p) => ({ ...p, [tx.id]: id }))
                        }
                        placeholder={t("review.choose")}
                      />
                    </td>
                    <td className="check-col">
                      <input
                        type="checkbox"
                        title={t("review.learnHint")}
                        checked={learn[tx.id] === true}
                        onChange={(e) =>
                          setLearn((l) => ({ ...l, [tx.id]: e.target.checked }))
                        }
                      />
                    </td>
                    <td>
                      <button
                        type="button"
                        className="btn btn-primary btn-sm"
                        disabled={busyId === tx.id || !pick}
                        onClick={() => confirm(tx, pick)}
                      >
                        {busyId === tx.id ? t("review.saving") : t("review.confirm")}
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      )}
    </div>
  );
}
