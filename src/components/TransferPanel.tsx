import { useEffect, useState } from "react";
import { transfersApi } from "../services/api";
import { formatAmount, formatDate } from "../services/formatters";
import type { TransferLink, TransferSide, TransferSuggestion } from "../types/transfer";
import { t as tr } from "../i18n";

function Side({ label, s }: { label: string; s: TransferSide }) {
  return (
    <div className="transfer-side">
      <span className="muted">{label}: </span>
      <strong>{s.accountName}</strong> · {formatDate(s.date)} · {formatAmount(s.amount)}
      <div className="tx-secondary">{s.description}</div>
    </div>
  );
}

/** Linked transfers + suggested pairs. Suggestions are only proposals: each one
 * needs an explicit click, nothing is ever linked automatically. */
export function TransferPanel({ onChanged }: { onChanged: () => void }) {
  const [links, setLinks] = useState<TransferLink[]>([]);
  const [suggestions, setSuggestions] = useState<TransferSuggestion[]>([]);
  const [error, setError] = useState<string | null>(null);

  async function load() {
    try {
      const [l, s] = await Promise.all([transfersApi.list(), transfersApi.suggestions()]);
      setLinks(l);
      setSuggestions(s);
      setError(null);
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    load();
  }, []);

  async function confirm(s: TransferSuggestion) {
    try {
      await transfersApi.link(s.out.transactionId, s.into.transactionId);
      await load();
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  }

  async function unlink(l: TransferLink) {
    try {
      await transfersApi.unlink(l.id);
      await load();
      onChanged();
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <section className="transfer-panel" aria-label={tr("tx.transfersTitle")}>
      <strong>{tr("tx.transfersTitle")}</strong>
      <p className="muted">{tr("tx.transfersIntro")}</p>
      {error && <p className="form-error">{error}</p>}

      <h3>{tr("tx.transfersLinked")}</h3>
      {links.length === 0 && <p className="muted">{tr("tx.transfersNone")}</p>}
      {links.map((l) => (
        <div className="transfer-row" key={l.id}>
          <Side label={tr("tx.transferFrom")} s={l.out} />
          <span aria-hidden="true">→</span>
          <Side label={tr("tx.transferTo")} s={l.into} />
          <button type="button" className="btn btn-sm" onClick={() => unlink(l)}>
            {tr("tx.unlinkTransfer")}
          </button>
        </div>
      ))}

      <h3>{tr("tx.transfersSuggested")}</h3>
      {suggestions.length === 0 && <p className="muted">{tr("tx.transfersNoSuggestions")}</p>}
      {suggestions.map((s) => (
        <div className="transfer-row" key={`${s.out.transactionId}:${s.into.transactionId}`}>
          <Side label={tr("tx.transferFrom")} s={s.out} />
          <span aria-hidden="true">→</span>
          <Side label={tr("tx.transferTo")} s={s.into} />
          <span className="muted">
            {s.dayDistance} {tr("tx.transferDaysApart")}
          </span>
          <button type="button" className="btn btn-sm" onClick={() => confirm(s)}>
            {tr("tx.transferConfirm")}
          </button>
        </div>
      ))}
    </section>
  );
}
