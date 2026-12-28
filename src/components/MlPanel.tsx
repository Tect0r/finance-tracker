import { useEffect, useState } from "react";
import { mlApi } from "../services/api";
import { formatDate, formatPercent } from "../services/formatters";
import type { ConfusedPair, MlStatus } from "../types/ml";

const THRESHOLDS = [0.6, 0.7, 0.75, 0.8, 0.85, 0.9, 0.95];

/**
 * Smart categorization (local ML) settings + diagnostics (spec §37.6 / §33.7).
 * The classifier is local-only, optional, and a fallback after rules. This
 * panel surfaces eligibility, lets the user enable it, set the auto-assign
 * threshold, train, and see plain-language model status.
 */
export function MlPanel() {
  const [status, setStatus] = useState<MlStatus | null>(null);
  const [confused, setConfused] = useState<ConfusedPair[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [trainMsg, setTrainMsg] = useState<string | null>(null);

  useEffect(() => {
    mlApi.status().then(setStatus).catch((e) => setError(String(e)));
  }, []);

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setError(null);
    try {
      await fn();
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function toggleEnabled(enabled: boolean) {
    await run(async () => setStatus(await mlApi.setEnabled(enabled)));
  }

  async function changeThreshold(threshold: number) {
    await run(async () => setStatus(await mlApi.setThreshold(threshold)));
  }

  async function train() {
    setTrainMsg(null);
    await run(async () => {
      const result = await mlApi.train();
      setStatus(result.status);
      setConfused(result.confused);
      setTrainMsg(
        `Trained on ${result.status.trainingExampleCount} examples across ` +
          `${result.status.categoryCount} categories.`,
      );
    });
  }

  if (!status) {
    return (
      <section className="panel">
        <h2>Smart categorization (local ML)</h2>
        {error ? (
          <p className="form-error">{error}</p>
        ) : (
          <p className="muted">Loading…</p>
        )}
      </section>
    );
  }

  const totalPct = Math.min(
    100,
    (status.confirmedTotal / status.minTotal) * 100,
  );

  return (
    <section className="panel">
      <h2>Smart categorization (local ML)</h2>
      <p className="muted">
        An optional, fully local classifier that learns from the categories
        you confirm and suggests categories when no rule matches. It never
        leaves your computer and never overwrites a category you confirmed.
      </p>

      {error && <p className="form-error">{error}</p>}
      <p className={status.eligible ? "notice-ok" : "notice-warn"}>
        {status.message}
      </p>

      <div className="settings-row" style={{ marginBottom: 16 }}>
        <label className="checkbox-inline" style={{ color: "var(--text)" }}>
          <input
            type="checkbox"
            checked={status.enabled}
            disabled={busy}
            onChange={(e) => toggleEnabled(e.target.checked)}
          />
          Enable the classifier
        </label>
        <label>
          Auto-assign at confidence
          <select
            value={status.threshold}
            disabled={busy}
            onChange={(e) => changeThreshold(Number(e.target.value))}
          >
            {THRESHOLDS.map((t) => (
              <option key={t} value={t}>
                {Math.round(t * 100)}%
              </option>
            ))}
          </select>
        </label>
        <button
          type="button"
          className="btn btn-primary"
          disabled={busy || !status.eligible}
          onClick={train}
        >
          {status.hasModel ? "Retrain now" : "Train now"}
        </button>
      </div>

      <div className="ml-diagnostics">
        <div className="bar-row">
          <span>Confirmed transactions</span>
          <span>
            {status.confirmedTotal} / {status.minTotal}
          </span>
        </div>
        <div className="bar-track">
          <div className="bar-fill" style={{ width: `${totalPct}%` }} />
        </div>
        <p className="muted" style={{ marginTop: 8 }}>
          Categories with at least {status.minPerCategory} confirmed:{" "}
          <strong>{status.categoriesReady}</strong> / {status.minCategories}{" "}
          needed.
        </p>

        {status.hasModel && (
          <ul className="ml-stats">
            <li>
              <span className="muted">Last trained</span>
              <strong>
                {status.lastTrainedAt
                  ? formatDate(status.lastTrainedAt)
                  : "—"}
              </strong>
            </li>
            <li>
              <span className="muted">Training examples</span>
              <strong>{status.trainingExampleCount ?? "—"}</strong>
            </li>
            <li>
              <span className="muted">Validation accuracy</span>
              <strong>
                {status.validationAccuracy === null
                  ? "—"
                  : formatPercent(status.validationAccuracy * 100)}
              </strong>
            </li>
          </ul>
        )}

        {trainMsg && <p className="notice-ok">{trainMsg}</p>}

        {confused.length > 0 && (
          <>
            <p className="muted" style={{ marginTop: 12 }}>
              Most confused categories (from the last training run):
            </p>
            <ul className="recurring-list">
              {confused.map((c, i) => (
                <li key={i}>
                  <span>
                    {c.actual} → {c.predicted}
                  </span>
                  <span className="muted">
                    {c.count} time{c.count === 1 ? "" : "s"}
                  </span>
                </li>
              ))}
            </ul>
          </>
        )}
      </div>
    </section>
  );
}
