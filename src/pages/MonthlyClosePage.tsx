import { Fragment, useEffect, useState } from "react";
import { MonthSelector } from "../components/MonthSelector";
import { PageHeader } from "../components/PageHeader";
import { closeApi, paymentsApi, planApi, transactionsApi } from "../services/api";
import { currentMonth, formatAmount, formatDate } from "../services/formatters";
import { t } from "../i18n";
import { useResizableColumns } from "../hooks/useResizableColumns";
import type {
  CloseReview,
  EnvelopeCloseRow,
  MatchCandidate,
  PlanStatus,
} from "../types/plan";
import type { PlanningAction } from "../types/close";

/** Status is always text plus a symbol, never color alone. */
const STATUS_SYMBOL: Record<PlanStatus, string> = {
  ok: "✓",
  over: "✕",
  under: "▽",
  not_planned: "–",
  needs_review: "!",
};

function statusLabel(status: PlanStatus): string {
  return `${STATUS_SYMBOL[status]} ${t(`close.status_${status}`)}`;
}

function statusClass(status: PlanStatus): string {
  if (status === "over") return "budget-over";
  if (status === "under" || status === "needs_review") return "budget-warning";
  if (status === "ok") return "budget-ok";
  return "muted";
}

function pct(p: number | null): string {
  return p == null ? "—" : `${Math.round(p)}%`;
}

export function MonthlyClosePage() {
  const summaryRef = useResizableColumns("close-summary");
  const fixedRef = useResizableColumns("close-fixed");
  const savingsRef = useResizableColumns("close-savings");
  const envelopesRef = useResizableColumns("close-envelopes");
  const plannedRef = useResizableColumns("close-planned");
  const unplannedRef = useResizableColumns("close-unplanned");
  const [month, setMonth] = useState<string>(currentMonth());
  const [months, setMonths] = useState<string[]>([]);
  const [data, setData] = useState<CloseReview | null>(null);
  const [actions, setActions] = useState<PlanningAction[]>([]);
  const [newAction, setNewAction] = useState("");
  const [notes, setNotes] = useState("");
  // Match-candidate expander keyed by planned-payment id.
  const [matchFor, setMatchFor] = useState<string | null>(null);
  const [candidates, setCandidates] = useState<MatchCandidate[]>([]);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      const [review, acts] = await Promise.all([
        planApi.getCloseReview(month),
        closeApi.listActions(month),
      ]);
      setData(review);
      setActions(acts);
      setNotes(review.closeNotes ?? "");
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    transactionsApi.months().then(setMonths).catch(() => {});
  }, []);

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [month]);

  async function run(fn: () => Promise<unknown>, message?: string) {
    setError(null);
    setNotice(null);
    try {
      await fn();
      if (message) setNotice(message);
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function addAction(e: React.FormEvent) {
    e.preventDefault();
    if (newAction.trim() === "") return;
    await run(async () => {
      await closeApi.createAction(month, newAction.trim());
      setNewAction("");
    });
  }

  async function openMatch(paymentId: string) {
    if (matchFor === paymentId) {
      setMatchFor(null);
      return;
    }
    setError(null);
    try {
      const c = await paymentsApi.matchCandidates(paymentId);
      setCandidates(c);
      setMatchFor(paymentId);
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page">
      <PageHeader title={t("nav.Close")}>
        <MonthSelector value={month} onChange={setMonth} months={months} />
      </PageHeader>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {loading || !data ? (
        <p className="muted">{t("common.loading")}</p>
      ) : (
        <>
          {/* Status card (redesign §17): month status, review status, result. */}
          {(() => {
            const reviewed = data.reviewTransactionCount === 0;
            const withinPlan = data.summary.flexibleSpent <= data.summary.flexiblePlanned;
            const headline = data.isClosed
              ? `${data.periodName} ${t("close.isClosed")}`
              : reviewed
                ? `${data.periodName} ${t("close.isReady")}`
                : `${data.periodName} ${t("close.isOpen")}`;
            return (
              <section className="panel close-status">
                <div className="close-status-head">
                  <h2>{headline}</h2>
                  <span className={`badge ${data.isClosed ? "badge-income" : "badge-review"}`}>
                    {data.isClosed ? t("close.closed") : t("close.open")}
                  </span>
                </div>
                <ul className="close-status-lines">
                  <li className={reviewed ? "budget-ok" : "budget-warning"}>
                    {reviewed
                      ? t("close.allReviewed")
                      : `${data.reviewTransactionCount} ${t("close.transactionsNeedReview")} (${formatAmount(data.reviewAmount)}).`}
                  </li>
                  <li className={withinPlan ? "budget-ok" : "budget-warning"}>
                    {withinPlan
                      ? t("close.withinPlan")
                      : `${t("close.overPlanBy")} ${formatAmount(
                          data.summary.flexibleSpent - data.summary.flexiblePlanned,
                        )}.`}
                  </li>
                  <li>
                    {t("close.monthResult")}{" "}
                    <strong className={data.summary.monthResult < 0 ? "budget-over" : "budget-ok"}>
                      {formatAmount(data.summary.monthResult)}
                    </strong>
                  </li>
                </ul>
                <div className="header-actions">
                  {data.isClosed ? (
                    <button
                      type="button"
                      className="btn"
                      onClick={() => run(() => closeApi.reopen(month), t("close.monthReopened"))}
                    >
                      {t("close.reopenMonth")}
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="btn btn-primary"
                      onClick={() => run(() => closeApi.close(month), t("close.monthClosed"))}
                    >
                      {t("close.closeMonth")}
                    </button>
                  )}
                </div>
              </section>
            );
          })()}

          <section className="panel">
            <div className="panel-header">
              <h2>{data.periodName} — {t("close.planVsActual")}</h2>
            </div>

            <table className="data-table close-summary" ref={summaryRef}>
              <thead>
                <tr>
                  <th>{t("close.colGroup")}</th>
                  <th className="num">{t("close.colPlanned")}</th>
                  <th className="num">{t("close.colActual")}</th>
                  <th className="num">{t("close.colDifference")}</th>
                </tr>
              </thead>
              <tbody>
                <SummaryLine
                  label={t("close.sumIncome")}
                  planned={data.summary.expectedIncome}
                  actual={data.summary.actualIncome}
                  diff={data.summary.incomeDifference}
                />
                <SummaryLine
                  label={t("close.sumFixed")}
                  planned={data.summary.plannedFixed}
                  actual={data.summary.actualFixed}
                  diff={data.summary.fixedDifference}
                />
                <SummaryLine
                  label={t("close.sumSavings")}
                  planned={data.summary.plannedSavings}
                  actual={data.summary.actualSavings}
                  diff={data.summary.savingsDifference}
                />
                <SummaryLine
                  label={t("close.sumIrregular")}
                  planned={data.summary.plannedIrregular}
                  actual={data.summary.actualIrregular}
                  diff={data.summary.irregularDifference}
                />
                <SummaryLine
                  label={t("close.sumFlexible")}
                  planned={data.summary.flexiblePlanned}
                  actual={data.summary.flexibleSpent}
                  diff={data.summary.flexibleRemaining}
                  diffLabel={t("close.remaining")}
                />
                <tr className="plan-calc-strong">
                  <td>{t("close.monthResultRow")}</td>
                  <td className="num">—</td>
                  <td className="num">{formatAmount(data.summary.totalActual)}</td>
                  <td className={`num ${data.summary.monthResult < 0 ? "budget-over" : "budget-ok"}`}>
                    {formatAmount(data.summary.monthResult)}
                  </td>
                </tr>
              </tbody>
            </table>

            <p className={data.summary.flexibleSpent > data.summary.flexiblePlanned ? "budget-warning" : "muted"}>
              {data.summary.flexibleMessage}
            </p>
          </section>

          {/* Fixed commitments: planned vs actual */}
          <CollapsibleSection title={t("close.fixedCommitments")} meta={`${data.fixed.length} ${t("close.items")}`}>
            {data.fixed.length === 0 ? (
              <p className="muted">{t("close.noFixedPlanned")}</p>
            ) : (
              <table className="data-table" ref={fixedRef}>
                <thead>
                  <tr>
                    <th>{t("close.colName")}</th>
                    <th>{t("close.colCategory")}</th>
                    <th className="num">{t("close.colPlanned")}</th>
                    <th className="num">{t("close.colActual")}</th>
                    <th className="num">{t("close.colDifference")}</th>
                    <th className="num">{t("close.colUsed")}</th>
                    <th>{t("close.colStatus")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.fixed.map((f) => (
                    <tr key={f.id}>
                      <td>{f.name}</td>
                      <td className="muted">{f.linkedCategoryName ?? "—"}</td>
                      <td className="num">{formatAmount(f.planned)}</td>
                      <td className="num">{formatAmount(f.actual)}</td>
                      <td className={`num ${f.difference < 0 ? "budget-over" : ""}`}>
                        {formatAmount(f.difference)}
                      </td>
                      <td className="num">{pct(f.usagePercent)}</td>
                      <td className={statusClass(f.status)}>{statusLabel(f.status)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </CollapsibleSection>

          {/* Savings: planned vs actual */}
          <CollapsibleSection title={t("close.savings")} meta={`${data.savings.length} ${t("close.items")}`}>
            {data.savings.length === 0 ? (
              <p className="muted">{t("close.noSavingsPlanned")}</p>
            ) : (
              <table className="data-table" ref={savingsRef}>
                <thead>
                  <tr>
                    <th>{t("close.colName")}</th>
                    <th>{t("close.colGoal")}</th>
                    <th className="num">{t("close.colPlanned")}</th>
                    <th className="num">{t("close.colActual")}</th>
                    <th className="num">{t("close.colDifference")}</th>
                    <th className="num">{t("close.colUsed")}</th>
                    <th>{t("close.colStatus")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.savings.map((s) => (
                    <tr key={s.id}>
                      <td>{s.name}</td>
                      <td className="muted">{s.linkedGoalName ?? "—"}</td>
                      <td className="num">{formatAmount(s.planned)}</td>
                      <td className="num">{formatAmount(s.actual)}</td>
                      <td className={`num ${s.difference < 0 ? "budget-warning" : ""}`}>
                        {formatAmount(s.difference)}
                      </td>
                      <td className="num">{pct(s.usagePercent)}</td>
                      <td className={statusClass(s.status)}>{statusLabel(s.status)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </CollapsibleSection>

          {/* Flexible envelopes: planned vs spent + usage chart */}
          <CollapsibleSection
            title={t("close.flexibleEnvelopes")}
            defaultOpen
            meta={`${formatAmount(data.summary.flexibleSpent)} / ${formatAmount(data.summary.flexiblePlanned)}`}
          >
            {data.envelopes.length === 0 ? (
              <p className="muted">{t("close.noEnvelopesPlanned")}</p>
            ) : (
              <>
                <table className="data-table" ref={envelopesRef}>
                  <thead>
                    <tr>
                      <th>{t("close.colName")}</th>
                      <th>{t("close.colCategories")}</th>
                      <th className="num">{t("close.colPlanned")}</th>
                      <th className="num">{t("close.colSpent")}</th>
                      <th className="num">{t("close.colRemaining")}</th>
                      <th className="num">{t("close.colUsed")}</th>
                      <th>{t("close.colStatus")}</th>
                    </tr>
                  </thead>
                  <tbody>
                    {data.envelopes.map((e) => (
                      <tr key={e.id}>
                        <td>
                          {e.name}
                          {e.isBuffer && <span className="badge badge-income"> {t("close.buffer")}</span>}
                        </td>
                        <td className="muted">
                          {e.categoryNames.length > 0 ? e.categoryNames.join(", ") : "—"}
                        </td>
                        <td className="num">{formatAmount(e.planned)}</td>
                        <td className="num">
                          {formatAmount(e.spent)}
                          {e.received > 0 && ` · ${t("budget.received")}: ${formatAmount(e.received)}`}
                        </td>
                        <td className={`num ${e.remaining < 0 ? "budget-over" : ""}`}>
                          {formatAmount(e.remaining)}
                        </td>
                        <td className="num">{pct(e.usagePercent)}</td>
                        <td className={statusClass(e.status)}>{statusLabel(e.status)}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
                <h3 className="rank-title">{t("close.plannedVsActual")}</h3>
                <PlannedActualChart envelopes={data.envelopes} />
              </>
            )}
          </CollapsibleSection>

          {/* Planned irregular payments: planned vs actual */}
          <CollapsibleSection
            title={t("close.plannedIrregular")}
            meta={`${data.plannedPayments.length} ${t("close.due")}`}
          >
            {data.plannedPayments.length === 0 ? (
              <p className="muted">{t("close.noPlannedDue")}</p>
            ) : (
              <table className="data-table" ref={plannedRef}>
                <thead>
                  <tr>
                    <th>{t("close.colName")}</th>
                    <th>{t("close.colCategory")}</th>
                    <th className="num">{t("close.colPlanned")}</th>
                    <th className="num">{t("close.colActual")}</th>
                    <th>{t("close.colDue")}</th>
                    <th className="num">{t("close.colDifference")}</th>
                    <th>{t("close.colStatus")}</th>
                    <th>{t("close.colMatch")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.plannedPayments.map((p) => (
                    <Fragment key={p.id}>
                      <tr>
                        <td>{p.name}</td>
                        <td className="muted">{p.categoryName ?? "—"}</td>
                        <td className="num">{formatAmount(p.planned)}</td>
                        <td className="num">{formatAmount(p.actual)}</td>
                        <td className="muted">{formatDate(p.dueDate)}</td>
                        <td className={`num ${p.difference < 0 ? "budget-over" : ""}`}>
                          {formatAmount(p.difference)}
                        </td>
                        <td>
                          {p.found ? (
                            <span className="budget-ok">{t("close.matched")} ({p.matchedCount})</span>
                          ) : (
                            <span className="muted">{t("close.notFound")}</span>
                          )}
                        </td>
                        <td>
                          <button
                            type="button"
                            className="btn btn-sm"
                            onClick={() => openMatch(p.id)}
                          >
                            {matchFor === p.id ? t("close.hide") : t("close.findMatch")}
                          </button>
                        </td>
                      </tr>
                      {matchFor === p.id && (
                        <tr>
                          <td colSpan={8}>
                            {candidates.length === 0 ? (
                              <p className="muted">{t("close.noCandidates")}</p>
                            ) : (
                              <ul className="action-list">
                                {candidates.map((c) => (
                                  <li key={c.transactionId}>
                                    <span>
                                      {formatDate(c.date)} · {c.description} ·{" "}
                                      {formatAmount(c.amount)}
                                      {c.categoryName ? ` · ${c.categoryName}` : ""}
                                      {c.alreadyMatched && (
                                        <span className="budget-ok"> · {t("close.matched")}</span>
                                      )}
                                    </span>
                                    {!c.alreadyMatched && (
                                      <button
                                        type="button"
                                        className="btn btn-sm btn-primary"
                                        onClick={() =>
                                          run(async () => {
                                            await paymentsApi.confirmMatch(
                                              p.id,
                                              c.transactionId,
                                              "manual",
                                            );
                                            setMatchFor(null);
                                          })
                                        }
                                      >
                                        {t("close.confirmMatch")}
                                      </button>
                                    )}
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
            )}
          </CollapsibleSection>

          {/* Unplanned spending (spec §20) */}
          <CollapsibleSection
            title={t("close.unplanned")}
            defaultOpen
            meta={`${data.unplanned.length} ${t("close.colCategory")}`}
          >
            {data.unplanned.length === 0 ? (
              <p className="muted">{t("close.everythingCovered")}</p>
            ) : (
              <table className="data-table" ref={unplannedRef}>
                <thead>
                  <tr>
                    <th>{t("close.colCategory")}</th>
                    <th className="num">{t("close.colAmount")}</th>
                    <th className="num">{t("close.colTransactions")}</th>
                  </tr>
                </thead>
                <tbody>
                  {data.unplanned.map((u) => (
                    <tr key={u.categoryId ?? u.categoryName}>
                      <td>{u.categoryName}</td>
                      <td className="num">{formatAmount(u.amount)}</td>
                      <td className="num">{u.transactionCount}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            )}
          </CollapsibleSection>

          {/* Notes / lessons (spec §17) */}
          <CollapsibleSection title={t("close.notes")}>
            <p className="muted">{t("close.notesIntro")}</p>
            <textarea
              className="close-notes"
              rows={3}
              value={notes}
              onChange={(e) => setNotes(e.target.value)}
              placeholder={t("close.notesPlaceholder")}
            />
            <div>
              <button
                type="button"
                className="btn btn-sm btn-primary"
                onClick={() => run(() => planApi.saveCloseNotes(month, notes), t("close.notesSaved"))}
              >
                {t("close.saveNotes")}
              </button>
            </div>
          </CollapsibleSection>

          {/* Next-month actions */}
          <CollapsibleSection title={t("close.nextActions")} meta={String(actions.length)}>
            <p className="muted">{t("close.actionsIntro")}</p>
            <ul className="action-list">
              {actions.map((a) => (
                <li key={a.id} className={a.status !== "open" ? "row-inactive" : ""}>
                  <span>
                    {a.title}
                    {a.status !== "open" && <span className="muted"> — {a.status}</span>}
                  </span>
                  {a.status === "open" && (
                    <span className="actions-cell">
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => run(() => closeApi.setActionStatus(a.id, "done"))}
                      >
                        {t("close.done")}
                      </button>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => run(() => closeApi.setActionStatus(a.id, "dismissed"))}
                      >
                        {t("close.dismiss")}
                      </button>
                    </span>
                  )}
                </li>
              ))}
              {actions.length === 0 && <li className="muted">{t("close.noActions")}</li>}
            </ul>
            <form className="form-row" onSubmit={addAction}>
              <input
                type="text"
                value={newAction}
                onChange={(e) => setNewAction(e.target.value)}
                placeholder={t("close.actionPlaceholder")}
                style={{ flex: 1 }}
              />
              <button type="submit" className="btn btn-primary">
                {t("close.addAction")}
              </button>
            </form>
          </CollapsibleSection>
        </>
      )}
    </div>
  );
}

/** A panel whose body collapses behind a clickable header (redesign §17).
 * `meta` shows a short summary on the right even when collapsed. */
function CollapsibleSection({
  title,
  meta,
  defaultOpen = false,
  children,
}: {
  title: string;
  meta?: string;
  defaultOpen?: boolean;
  children: React.ReactNode;
}) {
  const [open, setOpen] = useState(defaultOpen);
  return (
    <section className={`panel collapsible ${open ? "is-open" : ""}`}>
      <button
        type="button"
        className="collapsible-header"
        onClick={() => setOpen((o) => !o)}
        aria-expanded={open}
      >
        <span className="collapsible-caret">{open ? "▾" : "▸"}</span>
        <h2>{title}</h2>
        {meta && <span className="collapsible-meta muted">{meta}</span>}
      </button>
      {open && <div className="collapsible-body">{children}</div>}
    </section>
  );
}

function SummaryLine({
  label,
  planned,
  actual,
  diff,
  diffLabel,
}: {
  label: string;
  planned: number;
  actual: number;
  diff: number;
  diffLabel?: string;
}) {
  return (
    <tr>
      <td>{label}</td>
      <td className="num">{formatAmount(planned)}</td>
      <td className="num">{formatAmount(actual)}</td>
      <td className={`num ${diff < 0 ? "budget-over" : ""}`}>
        {formatAmount(diff)}
        {diffLabel && <span className="muted"> {diffLabel}</span>}
      </td>
    </tr>
  );
}

/** Horizontal planned-vs-actual bars (spec §15). Shows up to 8 envelopes; the
 * table above remains the source of truth. */
function PlannedActualChart({ envelopes }: { envelopes: EnvelopeCloseRow[] }) {
  const shown = [...envelopes]
    .sort((a, b) => Math.max(b.planned, b.spent) - Math.max(a.planned, a.spent))
    .slice(0, 8);
  const max = Math.max(1, ...shown.map((e) => Math.max(e.planned, e.spent)));
  return (
    <div className="pa-chart">
      {shown.map((e) => (
        <div key={e.id} className="pa-row">
          <div className="pa-name">{e.name}</div>
          <div className="pa-bars">
            <div className="pa-bar-track" title={`Planned ${formatAmount(e.planned)}`}>
              <div className="pa-bar pa-planned" style={{ width: `${(e.planned / max) * 100}%` }} />
            </div>
            <div className="pa-bar-track" title={`Actual ${formatAmount(e.spent)}`}>
              <div
                className={`pa-bar ${e.spent > e.planned ? "pa-over" : "pa-actual"}`}
                style={{ width: `${(e.spent / max) * 100}%` }}
              />
            </div>
          </div>
        </div>
      ))}
      <div className="pa-legend">
        <span><span className="legend-swatch pa-planned" /> Planned</span>
        <span><span className="legend-swatch pa-actual" /> Actual</span>
        <span><span className="legend-swatch pa-over" /> Over</span>
      </div>
    </div>
  );
}
