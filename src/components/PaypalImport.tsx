import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { paypalApi, rulesApi } from "../services/api";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { PaypalMatchTable } from "./PaypalMatchTable";
import { reapplyMsg } from "../services/messages";
import { t } from "../i18n";
import type { PaypalImportResult, PaypalMatchRow, PaypalPreview } from "../types/paypal";

/** PayPal CSV enrichment: match PayPal activity to existing PayPal bank
 * transactions and improve their descriptions. Does not create transactions. */
export function PaypalImport() {
  const previewTableRef = useResizableColumns("paypal-preview");
  const [path, setPath] = useState<string | null>(null);
  const [preview, setPreview] = useState<PaypalPreview | null>(null);
  const [result, setResult] = useState<PaypalImportResult | null>(null);
  const [rows, setRows] = useState<PaypalMatchRow[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  async function selectFile() {
    setError(null);
    setNotice(null);
    try {
      const selected = await open({
        multiple: false,
        directory: false,
        filters: [{ name: "PayPal CSV", extensions: ["csv", "txt"] }],
      });
      if (typeof selected !== "string") return;
      setBusy(true);
      setResult(null);
      const p = await paypalApi.preview(selected);
      setPath(selected);
      setPreview(p);
    } catch (e) {
      setError(String(e));
      setPreview(null);
      setPath(null);
    } finally {
      setBusy(false);
    }
  }

  async function runImport() {
    if (!path) return;
    setError(null);
    setBusy(true);
    try {
      const r = await paypalApi.import(path);
      setResult(r);
      setRows(r.rows);
      setPreview(null);
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  async function reapply() {
    setError(null);
    setNotice(null);
    setBusy(true);
    try {
      const s = await rulesApi.reapplyToReview();
      setNotice(reapplyMsg(s.reapplied, s.categorized, s.stillNeedReview));
    } catch (e) {
      setError(String(e));
    } finally {
      setBusy(false);
    }
  }

  function clear() {
    setPath(null);
    setPreview(null);
    setResult(null);
    setRows([]);
    setError(null);
    setNotice(null);
  }

  return (
    <section className="panel paypal-panel">
      <div className="panel-header">
        <h2>{t("pp.importTitle")}</h2>
        <div className="header-actions">
          <button type="button" className="btn" onClick={selectFile} disabled={busy}>
            {preview || result ? t("pp.chooseAnother") : t("pp.selectPaypal")}
          </button>
          {(preview || result) && (
            <button type="button" className="btn" onClick={clear} disabled={busy}>
              {t("common.clear")}
            </button>
          )}
        </div>
      </div>
      <p className="muted">{t("pp.intro1")}</p>
      <p className="muted">{t("pp.intro2")}</p>

      {error && <p className="form-error">{error}</p>}
      {notice && <p className="notice-ok">{notice}</p>}

      {preview && (
        <>
          <div className="preview-summary">
            <span><strong>{preview.fileName}</strong></span>
            <span className="muted">{preview.totalDataRows} {t("pp.rows")}</span>
            <span className="muted">{t("pp.delimiter")} {preview.delimiter}</span>
          </div>
          {!preview.detected.valid ? (
            <p className="notice-warn">
              {t("pp.missingCols")} {preview.detected.missing.join(", ")}.{" "}
              {t("pp.notPaypalExport")}
            </p>
          ) : (
            <p className="muted">{t("pp.detectedCols")}</p>
          )}
          <div className="table-scroll">
            <table className="data-table" ref={previewTableRef}>
              <thead>
                <tr>
                  {preview.headers.map((h, i) => (
                    <th key={i}>{h || `${t("pp.column")} ${i + 1}`}</th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {preview.rows.map((row, r) => (
                  <tr key={r}>
                    {preview.headers.map((_, c) => (
                      <td key={c}>{row[c] ?? ""}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          <div className="import-footer">
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy || !preview.detected.valid}
              onClick={runImport}
            >
              {busy ? t("pp.matching") : t("pp.matchEnrich")}
            </button>
          </div>
        </>
      )}

      {result && (
        <>
          <ul className="summary-stats">
            <li><span className="stat-num">{result.rowCount}</span>{t("pp.canonicalEntries")}</li>
            <li className="stat-good"><span className="stat-num">{result.matchedCount}</span>{t("pp.autoMatched")}</li>
            <li><span className="stat-num">{result.referenceMatchedCount}</span>{t("pp.byBankreferenz")}</li>
            <li><span className="stat-num">{result.candidateCount}</span>{t("pp.needConfirmation")}</li>
            <li><span className="stat-num">{result.ambiguousCount}</span>{t("pp.ambiguousCount")}</li>
            <li><span className="stat-num">{result.unmatchedCount}</span>{t("pp.unmatchedOutside")}</li>
            <li className="muted"><span className="stat-num">{result.ignoredCount}</span>{t("pp.ignoredRows")}</li>
          </ul>

          <p className="muted pp-legend">{t("pp.legend")}</p>

          {result.warnings.map((w, i) => (
            <p key={i} className="notice-warn">{w}</p>
          ))}

          <p className="muted">{t("pp.enrichmentDone")}</p>
          <div className="import-footer">
            <button type="button" className="btn btn-primary" onClick={reapply} disabled={busy}>
              {t("pp.reapply")}
            </button>
          </div>

          <div style={{ marginTop: 12 }}>
            <PaypalMatchTable
              rows={rows}
              setRows={setRows}
              storageKey="paypal-matches"
              onError={setError}
            />
          </div>
        </>
      )}
    </section>
  );
}
