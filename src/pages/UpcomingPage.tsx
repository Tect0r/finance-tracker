import { useEffect, useState } from "react";
import { recurringApi } from "../services/api";
import { SortHeader, useSortable } from "../components/SortableTable";
import { PageHeader } from "../components/PageHeader";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { formatAmount, formatDate } from "../services/formatters";
import { t } from "../i18n";
import type { RecurringPayment, UpcomingPayment } from "../types/recurring";

export function UpcomingPage() {
  const candTableRef = useResizableColumns("upcoming-candidates");
  const confTableRef = useResizableColumns("upcoming-confirmed");
  const upTableRef = useResizableColumns("upcoming-payments");
  const [recurring, setRecurring] = useState<RecurringPayment[]>([]);
  const [upcoming, setUpcoming] = useState<UpcomingPayment[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const [editingId, setEditingId] = useState<string | null>(null);
  const [editValue, setEditValue] = useState("");

  async function load() {
    setLoading(true);
    setError(null);
    try {
      const [r, u] = await Promise.all([
        recurringApi.list(),
        recurringApi.listUpcoming(null),
      ]);
      setRecurring(r);
      setUpcoming(u);
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    // Detect/refresh candidates on entry, then load everything.
    recurringApi
      .detect()
      .catch(() => {})
      .finally(load);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function act(fn: () => Promise<unknown>, message?: string) {
    setError(null);
    setNotice(null);
    try {
      await fn();
      if (message) setNotice(message);
      await load();
    } catch (e) {
      setError(String(e));
    }
  }

  function startRename(r: RecurringPayment) {
    setEditingId(r.id);
    setEditValue(r.merchantName);
  }
  function cancelRename() {
    setEditingId(null);
    setEditValue("");
  }
  async function saveRename(id: string) {
    const name = editValue.trim();
    if (!name) return;
    await act(() => recurringApi.rename(id, name), t("upcoming.renamed"));
    setEditingId(null);
    setEditValue("");
  }

  // Merchant cell: inline text input while this row is being renamed, else the
  // name. The Rename trigger lives in the row's Actions cell.
  function merchantCell(r: RecurringPayment) {
    if (editingId !== r.id) return r.merchantName;
    return (
      <input
        type="text"
        className="rename-input"
        value={editValue}
        autoFocus
        onChange={(e) => setEditValue(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter") void saveRename(r.id);
          else if (e.key === "Escape") cancelRename();
        }}
      />
    );
  }

  const candidates = recurring.filter((r) => r.status === "candidate");
  const confirmed = recurring.filter((r) => r.status === "confirmed");
  const monthlyTotal = confirmed.reduce((s, r) => s + r.monthlyCost, 0);
  const yearlyTotal = confirmed.reduce((s, r) => s + r.yearlyCost, 0);

  const candSort = useSortable(candidates, {
    merchant: (r) => r.merchantName,
    frequency: (r) => r.frequency,
    avg: (r) => r.averageAmount,
    yearly: (r) => r.yearlyCost,
  });
  const confSort = useSortable(confirmed, {
    merchant: (r) => r.merchantName,
    frequency: (r) => r.frequency,
    next: (r) => r.nextExpectedDate,
    monthly: (r) => r.monthlyCost,
    yearly: (r) => r.yearlyCost,
    include: (r) => (r.includeInPlanning ? 1 : 0),
  });
  const upSort = useSortable(upcoming, {
    name: (u) => u.name,
    category: (u) => u.categoryName,
    due: (u) => u.expectedDate,
    amount: (u) => u.expectedAmount,
  });

  return (
    <div className="page">
      <PageHeader title={t("nav.Upcoming")}>
        <button
          type="button"
          className="btn btn-sm"
          onClick={() => act(() => recurringApi.detect(), t("upcoming.detectionRefreshed"))}
        >
          {t("upcoming.detectAgain")}
        </button>
        <button
          type="button"
          className="btn btn-primary"
          onClick={() =>
            act(async () => {
              const n = await recurringApi.generateUpcoming();
              setNotice(n > 0 ? t("upcoming.addedUpcoming") : t("upcoming.noNewUpcoming"));
            })
          }
        >
          {t("upcoming.generate")}
        </button>
      </PageHeader>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {loading ? (
        <p className="muted">{t("common.loading")}</p>
      ) : (
        <>
          {/* Candidates awaiting confirmation */}
          <section className="panel">
            <h2>{t("upcoming.detected")}</h2>
            {candidates.length === 0 ? (
              <p className="muted">{t("upcoming.noCandidates")}</p>
            ) : (
              <table className="data-table" ref={candTableRef}>
                <thead>
                  <tr>
                    <SortHeader label={t("upcoming.colMerchant")} sortKey="merchant" sort={candSort.sort} onSort={candSort.requestSort} />
                    <SortHeader label={t("upcoming.colFrequency")} sortKey="frequency" sort={candSort.sort} onSort={candSort.requestSort} />
                    <SortHeader label={t("upcoming.colAvg")} sortKey="avg" sort={candSort.sort} onSort={candSort.requestSort} className="num" />
                    <SortHeader label={t("upcoming.colYearly")} sortKey="yearly" sort={candSort.sort} onSort={candSort.requestSort} className="num" />
                    <th>{t("upcoming.colActions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {candSort.sorted.map((r) => (
                    <tr key={r.id}>
                      <td>{merchantCell(r)}</td>
                      <td>{t(`enums.freq_${r.frequency}`)}</td>
                      <td className="num">{formatAmount(r.averageAmount)}</td>
                      <td className="num">{formatAmount(r.yearlyCost)}</td>
                      <td className="actions-cell">
                        {editingId === r.id ? (
                          <>
                            <button type="button" className="btn btn-sm" onClick={() => saveRename(r.id)}>
                              {t("common.save")}
                            </button>
                            <button type="button" className="btn btn-sm" onClick={cancelRename}>
                              {t("common.cancel")}
                            </button>
                          </>
                        ) : (
                          <>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() =>
                                act(() => recurringApi.setStatus(r.id, "confirmed"))
                              }
                            >
                              {t("upcoming.confirm")}
                            </button>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() =>
                                act(() => recurringApi.setStatus(r.id, "ignored"))
                              }
                            >
                              {t("upcoming.ignore")}
                            </button>
                            <button type="button" className="btn btn-sm" onClick={() => startRename(r)}>
                              {t("upcoming.rename")}
                            </button>
                          </>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>

          {/* Confirmed recurring payments */}
          <section className="panel">
            <div className="panel-header">
              <h2>{t("upcoming.confirmed")}</h2>
              {confirmed.length > 0 && (
                <span className="muted">
                  {formatAmount(monthlyTotal)}{t("upcoming.perMo")} · {formatAmount(yearlyTotal)}{t("upcoming.perYr")}
                </span>
              )}
            </div>
            {confirmed.length === 0 ? (
              <p className="muted">{t("upcoming.confirmToTrack")}</p>
            ) : (
              <table className="data-table" ref={confTableRef}>
                <thead>
                  <tr>
                    <SortHeader label={t("upcoming.colMerchant")} sortKey="merchant" sort={confSort.sort} onSort={confSort.requestSort} />
                    <SortHeader label={t("upcoming.colFrequency")} sortKey="frequency" sort={confSort.sort} onSort={confSort.requestSort} />
                    <SortHeader label={t("upcoming.colNextDue")} sortKey="next" sort={confSort.sort} onSort={confSort.requestSort} />
                    <SortHeader label={t("upcoming.colMonthly")} sortKey="monthly" sort={confSort.sort} onSort={confSort.requestSort} className="num" />
                    <SortHeader label={t("upcoming.colYearly")} sortKey="yearly" sort={confSort.sort} onSort={confSort.requestSort} className="num" />
                    <SortHeader label={t("upcoming.colInPlanning")} sortKey="include" sort={confSort.sort} onSort={confSort.requestSort} />
                    <th>{t("upcoming.colActions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {confSort.sorted.map((r) => (
                    <tr key={r.id}>
                      <td>{merchantCell(r)}</td>
                      <td>{t(`enums.freq_${r.frequency}`)}</td>
                      <td>
                        {r.nextExpectedDate ? formatDate(r.nextExpectedDate) : "—"}
                      </td>
                      <td className="num">{formatAmount(r.monthlyCost)}</td>
                      <td className="num">{formatAmount(r.yearlyCost)}</td>
                      <td>
                        <label className="checkbox-inline">
                          <input
                            type="checkbox"
                            checked={r.includeInPlanning}
                            onChange={(e) =>
                              act(() =>
                                recurringApi.setIncludeInPlanning(
                                  r.id,
                                  e.target.checked,
                                ),
                              )
                            }
                          />
                        </label>
                      </td>
                      <td className="actions-cell">
                        {editingId === r.id ? (
                          <>
                            <button type="button" className="btn btn-sm" onClick={() => saveRename(r.id)}>
                              {t("common.save")}
                            </button>
                            <button type="button" className="btn btn-sm" onClick={cancelRename}>
                              {t("common.cancel")}
                            </button>
                          </>
                        ) : (
                          <>
                            <button
                              type="button"
                              className="btn btn-sm"
                              onClick={() =>
                                act(() => recurringApi.setStatus(r.id, "ended"))
                              }
                            >
                              {t("upcoming.end")}
                            </button>
                            <button type="button" className="btn btn-sm" onClick={() => startRename(r)}>
                              {t("upcoming.rename")}
                            </button>
                          </>
                        )}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>

          {/* Upcoming payments generated from confirmed recurring */}
          <section className="panel">
            <h2>{t("upcoming.upcomingPayments")}</h2>
            {upcoming.length === 0 ? (
              <p className="muted">{t("upcoming.generateHint")}</p>
            ) : (
              <table className="data-table" ref={upTableRef}>
                <thead>
                  <tr>
                    <SortHeader label={t("upcoming.colName")} sortKey="name" sort={upSort.sort} onSort={upSort.requestSort} />
                    <SortHeader label={t("upcoming.colCategory")} sortKey="category" sort={upSort.sort} onSort={upSort.requestSort} />
                    <SortHeader label={t("upcoming.colDue")} sortKey="due" sort={upSort.sort} onSort={upSort.requestSort} />
                    <SortHeader label={t("upcoming.colAmount")} sortKey="amount" sort={upSort.sort} onSort={upSort.requestSort} className="num" />
                    <th>{t("upcoming.colActions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {upSort.sorted.map((u) => (
                    <tr key={u.id}>
                      <td>{u.name}</td>
                      <td>{u.categoryName ?? "—"}</td>
                      <td>{formatDate(u.expectedDate)}</td>
                      <td className="num">{formatAmount(u.expectedAmount)}</td>
                      <td className="actions-cell">
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() =>
                            act(() => recurringApi.setUpcomingStatus(u.id, "paid"))
                          }
                        >
                          {t("upcoming.markPaid")}
                        </button>
                        <button
                          type="button"
                          className="btn btn-sm"
                          onClick={() =>
                            act(() =>
                              recurringApi.setUpcomingStatus(u.id, "skipped"),
                            )
                          }
                        >
                          {t("upcoming.skip")}
                        </button>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </section>
        </>
      )}
    </div>
  );
}
