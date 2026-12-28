import { useState } from "react";
import type { Category } from "../types/category";
import type { NewTransaction } from "../types/transaction";
import { CategorySelect } from "./CategorySelect";
import { t } from "../i18n";

interface Props {
  categories: Category[];
  onSubmit: (values: NewTransaction) => void;
  onCancel: () => void;
}

function today(): string {
  return new Date().toISOString().slice(0, 10);
}

/** Manually add a transaction (Transactions page). */
export function NewTransactionDialog({ categories, onSubmit, onCancel }: Props) {
  const [date, setDate] = useState(today());
  const [description, setDescription] = useState("");
  const [amount, setAmount] = useState("");
  const [categoryId, setCategoryId] = useState<string | null>(null);
  const [account, setAccount] = useState("");
  const [note, setNote] = useState("");
  const [error, setError] = useState<string | null>(null);

  function handleSubmit(e: React.FormEvent) {
    e.preventDefault();
    if (!/^\d{4}-\d{2}-\d{2}$/.test(date)) {
      setError("Pick a valid date.");
      return;
    }
    if (description.trim() === "") {
      setError("Description is required.");
      return;
    }
    const parsed = Number(amount.replace(",", "."));
    if (amount.trim() === "" || Number.isNaN(parsed)) {
      setError("Amount must be a number (negative for an expense).");
      return;
    }
    onSubmit({
      date,
      description: description.trim(),
      amount: parsed,
      categoryId,
      accountName: account.trim() === "" ? null : account.trim(),
      note: note.trim() === "" ? null : note.trim(),
    });
  }

  return (
    <div className="modal-backdrop">
      <div className="modal">
        <h2>Add transaction</h2>
        <form onSubmit={handleSubmit}>
          <label>
            Date
            <input type="date" value={date} onChange={(e) => setDate(e.target.value)} />
          </label>
          <label>
            Description
            <input
              type="text"
              value={description}
              autoFocus
              onChange={(e) => setDescription(e.target.value)}
            />
          </label>
          <label>
            Amount
            <input
              type="text"
              inputMode="decimal"
              placeholder="negative for an expense, e.g. -12.50"
              value={amount}
              onChange={(e) => setAmount(e.target.value)}
            />
          </label>
          <label>
            Category (optional)
            <CategorySelect
              categories={categories}
              value={categoryId}
              onChange={setCategoryId}
              placeholder={t("common.uncategorizedDash")}
            />
          </label>
          <label>
            Account (optional)
            <input type="text" value={account} onChange={(e) => setAccount(e.target.value)} />
          </label>
          <label>
            Note (optional)
            <textarea value={note} rows={2} onChange={(e) => setNote(e.target.value)} />
          </label>

          {error && <p className="form-error">{error}</p>}

          <div className="modal-actions">
            <button type="button" className="btn" onClick={onCancel}>
              Cancel
            </button>
            <button type="submit" className="btn btn-primary">
              Add transaction
            </button>
          </div>
        </form>
      </div>
    </div>
  );
}
