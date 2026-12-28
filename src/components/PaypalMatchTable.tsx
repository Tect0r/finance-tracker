import { Fragment, useState } from "react";
import type { Dispatch, SetStateAction } from "react";
import { paypalApi } from "../services/api";
import { formatAmount, formatDate } from "../services/formatters";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { t } from "../i18n";
import type { BankRef, PaypalMatchRow } from "../types/paypal";

const STATUS_BADGE: Record<string, string> = {
  matched: "badge-income",
  candidate: "badge-review",
  ambiguous: "badge-review",
  unmatched: "badge-source-unknown",
  ignored: "badge-source-unknown",
};

/** Shared PayPal match-results table used by both the Import panel and the PayPal
 * Matching page. Owns the per-row confirm/ignore/manual-link actions and the
 * manual-candidate expander; the parent owns the `rows` list. */
export function PaypalMatchTable({
  rows,
  setRows,
  storageKey,
  onError,
}: {
  rows: PaypalMatchRow[];
  setRows: Dispatch<SetStateAction<PaypalMatchRow[]>>;
  storageKey: string;
  onError?: (message: string) => void;
}) {
  const tableRef = useResizableColumns(storageKey);
  const [manualFor, setManualFor] = useState<string | null>(null);
  const [manualCands, setManualCands] = useState<BankRef[]>([]);
  const fail = (e: unknown) => onError?.(String(e));

  function updateRow(id: string, status: PaypalMatchRow["matchStatus"]) {
    setRows((prev) => prev.map((r) => (r.id === id ? { ...r, matchStatus: status } : r)));
  }

  async function confirm(row: PaypalMatchRow) {
    try {
      await paypalApi.confirm(row.id);
      updateRow(row.id, "matched");
    } catch (e) {
      fail(e);
    }
  }
  async function ignore(row: PaypalMatchRow) {
    try {
      await paypalApi.ignore(row.id);
      updateRow(row.id, "ignored");
    } catch (e) {
      fail(e);
    }
  }
  async function openManual(row: PaypalMatchRow) {
    if (manualFor === row.id) {
      setManualFor(null);
      return;
    }
    try {
      setManualCands(await paypalApi.manualCandidates(row.id));
      setManualFor(row.id);
    } catch (e) {
      fail(e);
    }
  }
  async function linkManual(rowId: string, bankId: string) {
    try {
      await paypalApi.setMatch(rowId, bankId);
      updateRow(rowId, "matched");
      setManualFor(null);
    } catch (e) {
      fail(e);
    }
  }

  return (
    <div className="table-scroll">
      <table className="data-table" ref={tableRef}>
        <thead>
          <tr>
            <th>{t("pp.colPaypalDate")}</th>
            <th>{t("pp.colPaypalMerchant")}</th>
            <th>{t("pp.colArticle")}</th>
            <th className="num">{t("pp.colAmount")}</th>
            <th>{t("pp.colBankDate")}</th>
            <th>{t("pp.colBankMerchant")}</th>
            <th className="num">{t("pp.colBankAmount")}</th>
            <th className="num">{t("pp.colConf")}</th>
            <th>{t("pp.colReason")}</th>
            <th>{t("pp.colStatus")}</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => (
            <Fragment key={row.id}>
              <tr>
                <td>{formatDate(row.paypalDate)}</td>
                <td>{row.paypalName ?? "—"}</td>
                <td className="muted">{row.paypalArticleName ?? "—"}</td>
                <td className="num">{formatAmount(row.paypalAmount)}</td>
                <td>{row.bank ? formatDate(row.bank.date) : "—"}</td>
                <td className="muted" title={row.bank?.description ?? undefined}>
                  {row.bankMerchant ?? row.bank?.description ?? "—"}
                </td>
                <td className="num">{row.bank ? formatAmount(row.bank.amount) : "—"}</td>
                <td className="num">{Math.round(row.matchConfidence * 100)}%</td>
                <td className="muted pp-reason">{row.matchReason}</td>
                <td>
                  <span className={`badge ${STATUS_BADGE[row.matchStatus] ?? "badge-review"}`}>
                    {t(`pp.st_${row.matchStatus}`)}
                  </span>
                </td>
                <td className="actions-cell">
                  {(row.matchStatus === "candidate" || row.matchStatus === "ambiguous") &&
                    row.bank && (
                      <button type="button" className="btn btn-sm btn-primary" onClick={() => confirm(row)}>
                        {t("pp.confirm")}
                      </button>
                    )}
                  {row.matchStatus !== "matched" && row.matchStatus !== "ignored" && (
                    <button type="button" className="btn btn-sm" onClick={() => openManual(row)}>
                      {manualFor === row.id ? t("pp.hide") : t("pp.findBankTx")}
                    </button>
                  )}
                  {row.matchStatus !== "ignored" && row.matchStatus !== "unmatched" && (
                    <button type="button" className="btn btn-sm" onClick={() => ignore(row)}>
                      {t("pp.ignore")}
                    </button>
                  )}
                </td>
              </tr>
              {manualFor === row.id && (
                <tr>
                  <td colSpan={11}>
                    {manualCands.length === 0 ? (
                      <p className="muted">{t("pp.noNearby")}</p>
                    ) : (
                      <ul className="action-list">
                        {manualCands.map((b) => (
                          <li key={b.id}>
                            <span>
                              {formatDate(b.date)} · {b.description} · {formatAmount(b.amount)}
                            </span>
                            <button
                              type="button"
                              className="btn btn-sm btn-primary"
                              onClick={() => linkManual(row.id, b.id)}
                            >
                              {t("pp.link")}
                            </button>
                          </li>
                        ))}
                      </ul>
                    )}
                  </td>
                </tr>
              )}
            </Fragment>
          ))}
        </tbody>
      </table>
    </div>
  );
}
