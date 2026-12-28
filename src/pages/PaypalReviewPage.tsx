import { useEffect, useMemo, useState } from "react";
import { paypalApi, rulesApi } from "../services/api";
import { PaypalMatchTable } from "../components/PaypalMatchTable";
import { reapplyMsg } from "../services/messages";
import { t } from "../i18n";
import type { PaypalMatchRow } from "../types/paypal";

const FILTERS = ["all", "matched", "candidate", "ambiguous", "unmatched", "ignored"] as const;
type Filter = (typeof FILTERS)[number];

/** Standalone review of all PayPal matches across past imports — auto-matched
 * or not — so the user can confirm, ignore, or re-link them after the import
 * screen has been closed. */
export function PaypalReviewPage() {
  const [rows, setRows] = useState<PaypalMatchRow[]>([]);
  const [filter, setFilter] = useState<Filter>("all");
  const [query, setQuery] = useState("");
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function load() {
    setLoading(true);
    setError(null);
    try {
      // Load everything once; status + search filtering happen client-side so the
      // summary cards always reflect the full picture.
      setRows(await paypalApi.listMatches("all"));
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Summary counts across all rows (redesign §7).
  const summary = useMemo(() => {
    const s = { matched: 0, needsConfirmation: 0, unmatched: 0, ignored: 0 };
    for (const r of rows) {
      if (r.matchStatus === "matched") s.matched++;
      else if (r.matchStatus === "candidate" || r.matchStatus === "ambiguous") s.needsConfirmation++;
      else if (r.matchStatus === "ignored") s.ignored++;
      else s.unmatched++;
    }
    return s;
  }, [rows]);

  const visibleRows = useMemo(() => {
    const q = query.trim().toLowerCase();
    return rows.filter((r) => {
      const statusOk = filter === "all" || r.matchStatus === filter;
      if (!statusOk) return false;
      if (!q) return true;
      const hay = [
        r.paypalName,
        r.paypalArticleName,
        r.bankMerchant,
        r.bank?.description,
        r.matchReason,
      ]
        .filter(Boolean)
        .join(" ")
        .toLowerCase();
      return hay.includes(q);
    });
  }, [rows, filter, query]);

  async function reapply() {
    setError(null);
    setNotice(null);
    try {
      const s = await rulesApi.reapplyToReview();
      setNotice(reapplyMsg(s.reapplied, s.categorized, s.stillNeedReview));
    } catch (e) {
      setError(String(e));
    }
  }

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>{t("nav.PayPal")}</h1>
          <p className="muted">{t("pp.reviewIntro")}</p>
        </div>
        <div className="header-actions">
          <button type="button" className="btn btn-sm" onClick={reapply}>
            {t("pp.reapply")}
          </button>
        </div>
      </header>

      <ul className="summary-stats kpi-row">
        <li className="stat-good"><span className="stat-num">{summary.matched}</span>{t("pp.matched")}</li>
        <li><span className="stat-num">{summary.needsConfirmation}</span>{t("pp.needsConfirmation")}</li>
        <li><span className="stat-num">{summary.unmatched}</span>{t("pp.unmatched")}</li>
        <li className="muted"><span className="stat-num">{summary.ignored}</span>{t("pp.ignoredScope")}</li>
      </ul>

      <div className="filter-bar">
        <input
          type="search"
          placeholder={t("pp.searchPlaceholder")}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          aria-label="Search"
        />
        <select value={filter} onChange={(e) => setFilter(e.target.value as Filter)} aria-label="Status">
          {FILTERS.map((f) => (
            <option key={f} value={f}>
              {f === "all" ? t("pp.allStatuses") : t(`pp.st_${f}`)}
            </option>
          ))}
        </select>
        <span className="muted">{visibleRows.length} {t("pp.shown")}</span>
        <button type="button" className="btn btn-sm" onClick={load}>
          {t("pp.refresh")}
        </button>
      </div>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {loading ? (
        <p className="muted">{t("common.loading")}</p>
      ) : visibleRows.length === 0 ? (
        <div className="placeholder-note">
          <p>
            {t("pp.noRowsPrefix")}
            {filter !== "all" ? ` ${t("pp.withStatus")} “${t(`pp.st_${filter}`)}”` : ""}
            {query ? ` ${t("pp.matchingText")} “${query}”` : ""}. {t("pp.importToPopulate")}
          </p>
        </div>
      ) : (
        <PaypalMatchTable
          rows={visibleRows}
          setRows={setRows}
          storageKey="paypal-review"
          onError={setError}
        />
      )}
    </div>
  );
}
