import { useEffect, useState } from "react";
import type { Category } from "../types/category";
import type { Transaction } from "../types/transaction";
import { CategorySelect } from "./CategorySelect";
import { transactionsApi } from "../services/api";
import { formatAmount, formatDate } from "../services/formatters";
import { t } from "../i18n";

export interface TransactionEditValues {
  categoryId: string | null;
  note: string | null;
  ignored: boolean;
  createLearnedRule: boolean;
  tags: string[];
}

interface Props {
  transaction: Transaction;
  categories: Category[];
  onSubmit: (values: TransactionEditValues) => void;
  onCancel: () => void;
  /** Open the "create rule from this transaction" flow. */
  onCreateRule: (transaction: Transaction) => void;
}

export function TransactionEditDialog({
  transaction,
  categories,
  onSubmit,
  onCancel,
  onCreateRule,
}: Props) {
  const [categoryId, setCategoryId] = useState<string | null>(
    transaction.categoryId,
  );
  const [note, setNote] = useState(transaction.notes ?? "");
  const [ignored, setIgnored] = useState(transaction.ignored);
  const [learn, setLearn] = useState(false);
  const tags = transaction.tags ?? [];

  // Only meaningful when the category actually changes to a real category.
  const categoryChanged =
    categoryId !== null && categoryId !== transaction.categoryId;

  // Is this merchant already covered by an existing rule for the chosen
  // category? If so, learning again is redundant — tell the user and disable it.
  const [alreadyLearned, setAlreadyLearned] = useState(false);
  useEffect(() => {
    if (!categoryChanged || categoryId === null) {
      setAlreadyLearned(false);
      return;
    }
    let cancelled = false;
    transactionsApi
      .checkAlreadyLearned(transaction.description, categoryId)
      .then((covered) => {
        if (!cancelled) setAlreadyLearned(covered);
      })
      .catch(() => {
        if (!cancelled) setAlreadyLearned(false);
      });
    return () => {
      cancelled = true;
    };
  }, [categoryId, categoryChanged, transaction.description]);

  const canLearn = categoryChanged && !alreadyLearned;

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    onSubmit({
      categoryId,
      note: note.trim() === "" ? null : note.trim(),
      ignored,
      createLearnedRule: learn && canLearn,
      tags,
    });
  }

  return (
    <div className="modal-backdrop" onClick={onCancel}>
      <div className="modal" onClick={(e) => e.stopPropagation()}>
        <h2>Edit transaction</h2>
        <div className="tx-edit-summary">
          <span className="muted">{formatDate(transaction.date)}</span>
          <span>{transaction.description}</span>
          <strong>{formatAmount(transaction.amount)}</strong>
        </div>

        {transaction.externalSource === "paypal_csv" && (
          <div className="enrichment-box">
            <div className="enrichment-row">
              <span className="muted">Original bank description</span>
              <span>{transaction.originalDescription ?? transaction.description}</span>
            </div>
            {transaction.enrichedDescription && (
              <div className="enrichment-row">
                <span className="muted">Enriched (PayPal)</span>
                <span>{transaction.enrichedDescription}</span>
              </div>
            )}
            {transaction.merchantName && (
              <div className="enrichment-row">
                <span className="muted">Merchant</span>
                <span>{transaction.merchantName}</span>
              </div>
            )}
            {transaction.paypalArticleName && (
              <div className="enrichment-row">
                <span className="muted">Article</span>
                <span>{transaction.paypalArticleName}</span>
              </div>
            )}
            {transaction.extractedBankMerchant && (
              <div className="enrichment-row">
                <span className="muted">Bank merchant</span>
                <span>{transaction.extractedBankMerchant}</span>
              </div>
            )}
            {transaction.enrichmentReason && (
              <div className="enrichment-row">
                <span className="muted">Match reason</span>
                <span>{transaction.enrichmentReason}</span>
              </div>
            )}
            <div className="enrichment-row">
              <span className="muted">Source</span>
              <span>
                PayPal CSV · {Math.round(transaction.enrichmentConfidence * 100)}% confidence
              </span>
            </div>
          </div>
        )}
        <form onSubmit={handleSubmit}>
          <label>
            Category
            <CategorySelect
              categories={categories}
              value={categoryId}
              onChange={setCategoryId}
              placeholder={t("common.uncategorizedDash")}
            />
          </label>

          <label>
            Note
            <textarea
              value={note}
              rows={2}
              onChange={(e) => setNote(e.target.value)}
            />
          </label>

          <label className="checkbox-inline" style={{ color: "var(--text)" }}>
            <input
              type="checkbox"
              checked={ignored}
              onChange={(e) => setIgnored(e.target.checked)}
            />
            Ignore this transaction (exclude from reports)
          </label>

          <label
            className="checkbox-inline"
            style={{ color: canLearn ? "var(--text)" : "var(--muted)" }}
          >
            <input
              type="checkbox"
              checked={learn && canLearn}
              disabled={!canLearn}
              onChange={(e) => setLearn(e.target.checked)}
            />
            Apply this category to similar future transactions
          </label>
          {alreadyLearned && categoryChanged && (
            <p className="muted" style={{ margin: "0 0 0.5rem" }}>
              ✓ A rule already categorizes this merchant here — nothing new to learn.
            </p>
          )}

          <div className="modal-actions">
            <button
              type="button"
              className="btn"
              onClick={() => onCreateRule(transaction)}
            >
              Create rule from this…
            </button>
            <span style={{ flex: 1 }} />
            <button type="button" className="btn" onClick={onCancel}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary">
              Save
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
