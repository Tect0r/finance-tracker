import { Fragment, useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { accountsApi, importApi } from "../services/api";
import { getScopeAccountId } from "../services/accountScope";
import { accountLabel } from "../services/accountMeta";
import type { Account } from "../types/account";
import { PaypalImport } from "../components/PaypalImport";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { t } from "../i18n";
import type {
  ColumnMapping,
  CsvPreview,
  ImportBatchRow,
  ImportSummary,
} from "../types/import";

type Field = "dateColumn" | "descriptionColumn" | "amountColumn";

const FIELD_LABELS: Record<Field, string> = {
  dateColumn: "Date",
  descriptionColumn: "Description",
  amountColumn: "Amount",
};

function fieldLabel(f: Field): string {
  if (f === "dateColumn") return t("imp.fieldDate");
  if (f === "descriptionColumn") return t("imp.fieldDescription");
  return t("imp.fieldAmount");
}

export function ImportPage() {
  const tableRef = useResizableColumns("import-preview");
  // All selected files; the first drives the preview + column mapping, which is
  // then applied to every file (bank exports of the same account share a format).
  const [paths, setPaths] = useState<string[]>([]);
  const [preview, setPreview] = useState<CsvPreview | null>(null);
  const [mapping, setMapping] = useState<ColumnMapping>({
    dateColumn: null,
    descriptionColumn: null,
    amountColumn: null,
  });
  const [loading, setLoading] = useState(false);
  const [importing, setImporting] = useState(false);
  const [summaries, setSummaries] = useState<ImportSummary[] | null>(null);
  const [error, setError] = useState<string | null>(null);

  const path = paths[0] ?? null;

  // Account choice is mandatory. Preselect the sidebar account; in
  // Gesamtübersicht nothing is preselected so the user must choose explicitly.
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [accountId, setAccountId] = useState<string>(getScopeAccountId() ?? "");
  const [batches, setBatches] = useState<ImportBatchRow[]>([]);
  const [moveFor, setMoveFor] = useState<string | null>(null);
  const [moveTarget, setMoveTarget] = useState("");
  const [notice, setNotice] = useState<string | null>(null);

  async function refreshBatches() {
    try {
      setBatches(await importApi.listBatches());
    } catch (e) {
      setError(String(e));
    }
  }

  useEffect(() => {
    accountsApi
      .list()
      .then((list) => setAccounts(list.filter((a) => !a.isArchived)))
      .catch((e) => setError(String(e)));
    refreshBatches();
  }, []);

  async function runMove(batchId: string) {
    if (!moveTarget) return;
    setError(null);
    try {
      const n = await importApi.moveBatch(batchId, moveTarget);
      setNotice(t("imp.moved").replace("{n}", String(n)));
      setMoveFor(null);
      setMoveTarget("");
      await refreshBatches();
    } catch (e) {
      setError(String(e));
    }
  }

  async function selectFile() {
    setError(null);
    try {
      const selected = await open({
        multiple: true,
        directory: false,
        filters: [{ name: "CSV files", extensions: ["csv", "txt"] }],
      });
      const list = Array.isArray(selected) ? selected : selected ? [selected] : [];
      if (list.length === 0) return; // cancelled
      setLoading(true);
      setSummaries(null);
      const result = await importApi.preview(list[0]);
      setPaths(list);
      setPreview(result);
      setMapping({
        dateColumn: result.detected.dateColumn,
        descriptionColumn: result.detected.descriptionColumn,
        amountColumn: result.detected.amountColumn,
      });
    } catch (e) {
      setPreview(null);
      setPaths([]);
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  function reset() {
    setPaths([]);
    setPreview(null);
    setSummaries(null);
    setError(null);
    setMapping({
      dateColumn: null,
      descriptionColumn: null,
      amountColumn: null,
    });
  }

  function setField(field: Field, value: number | null) {
    setMapping((m) => ({ ...m, [field]: value }));
  }

  const mappingComplete =
    mapping.dateColumn !== null &&
    mapping.descriptionColumn !== null &&
    mapping.amountColumn !== null;

  async function runImport() {
    if (!path || !preview || !mappingComplete) return;
    if (!accountId) {
      setError(t("imp.accountRequired"));
      return;
    }
    setError(null);
    setImporting(true);
    try {
      const results: ImportSummary[] = [];
      for (const p of paths) {
        // The mapping is detected on the first file; the same column indices,
        // delimiter and decimal separator are applied to the rest.
        results.push(
          await importApi.run({
            path: p,
            delimiter: preview.delimiter,
            dateColumn: mapping.dateColumn!,
            descriptionColumn: mapping.descriptionColumn!,
            amountColumn: mapping.amountColumn!,
            decimalSeparator: preview.detected.decimalSeparator,
            accountName: null,
            accountId,
          }),
        );
      }
      setSummaries(results);
      setPreview(null); // collapse the preview; show the summary
      refreshBatches();
    } catch (e) {
      setError(String(e));
    } finally {
      setImporting(false);
    }
  }

  function fieldForColumn(index: number): Field | null {
    if (mapping.dateColumn === index) return "dateColumn";
    if (mapping.descriptionColumn === index) return "descriptionColumn";
    if (mapping.amountColumn === index) return "amountColumn";
    return null;
  }

  return (
    <div className="page">
      <header className="page-header">
        <div>
          <h1>{t("nav.Import")}</h1>
          <p className="muted">{t("imp.bankIntro")}</p>
        </div>
      </header>

      <section className="panel">
        <div className="panel-header">
          <h2>{t("imp.bankCsv")}</h2>
          <div className="header-actions">
            <button
              type="button"
              className="btn btn-primary"
              onClick={selectFile}
              disabled={loading || importing}
            >
              {preview || summaries ? t("imp.chooseOther") : t("imp.selectBank")}
            </button>
            {(preview || summaries) && (
              <button
                type="button"
                className="btn"
                onClick={reset}
                disabled={importing}
              >
                {t("common.clear")}
              </button>
            )}
          </div>
        </div>

      <p className="muted">{t("imp.bankHint")}</p>

      {error && <p className="form-error">{error}</p>}
      {loading && <p className="muted">{t("imp.readingFile")}</p>}

      {summaries && (
        <div className="summary-card">
          {(() => {
            const total = summaries.reduce(
              (a, s) => ({
                rowsTotal: a.rowsTotal + s.rowsTotal,
                rowsValid: a.rowsValid + s.rowsValid,
                rowsImported: a.rowsImported + s.rowsImported,
                rowsDuplicate: a.rowsDuplicate + s.rowsDuplicate,
                rowsUncategorized: a.rowsUncategorized + s.rowsUncategorized,
                rowsInvalid: a.rowsInvalid + s.rowsInvalid,
              }),
              { rowsTotal: 0, rowsValid: 0, rowsImported: 0, rowsDuplicate: 0, rowsUncategorized: 0, rowsInvalid: 0 },
            );
            return (
              <>
                <h2>
                  {t("imp.importComplete")} —{" "}
                  {summaries.length === 1
                    ? summaries[0].fileName
                    : `${summaries.length} ${t("imp.files")}`}
                </h2>
                <ul className="summary-stats">
                  <li>
                    <span className="stat-num">{total.rowsTotal}</span>
                    {t("imp.rowsFound")}
                  </li>
                  <li>
                    <span className="stat-num">{total.rowsValid}</span>
                    {t("imp.valid")}
                  </li>
                  <li className="stat-good">
                    <span className="stat-num">{total.rowsImported}</span>
                    {t("imp.imported")}
                  </li>
                  <li>
                    <span className="stat-num">{total.rowsDuplicate}</span>
                    {t("imp.duplicatesSkipped")}
                  </li>
                  <li>
                    <span className="stat-num">{total.rowsUncategorized}</span>
                    {t("imp.uncategorized")}
                  </li>
                  <li className={total.rowsInvalid > 0 ? "stat-bad" : ""}>
                    <span className="stat-num">{total.rowsInvalid}</span>
                    {t("imp.invalid")}
                  </li>
                </ul>

                {summaries.length > 1 && (
                  <div className="table-scroll">
                    <table className="data-table">
                      <thead>
                        <tr>
                          <th>{t("imp.colFile")}</th>
                          <th className="num">{t("imp.colImported")}</th>
                          <th className="num">{t("imp.colDuplicates")}</th>
                          <th className="num">{t("imp.colInvalid")}</th>
                        </tr>
                      </thead>
                      <tbody>
                        {summaries.map((s) => (
                          <tr key={s.fileName}>
                            <td>{s.fileName}</td>
                            <td className="num">{s.rowsImported}</td>
                            <td className="num">{s.rowsDuplicate}</td>
                            <td className={`num ${s.rowsInvalid > 0 ? "stat-bad" : ""}`}>
                              {s.rowsInvalid}
                            </td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                )}

                {summaries.flatMap((s) => s.invalidSamples).length > 0 && (
                  <div className="invalid-list">
                    <strong>{t("imp.invalidRows")}</strong>
                    <ul>
                      {summaries.flatMap((s) =>
                        s.invalidSamples.map((r) => (
                          <li key={`${s.fileName}-${r.rowNumber}`}>
                            {summaries.length > 1 ? `${s.fileName} — ` : ""}{t("imp.row")}{" "}
                            {r.rowNumber}: {r.reason}
                          </li>
                        )),
                      )}
                    </ul>
                  </div>
                )}

                <p className="muted">{t("imp.dupNote")}</p>
              </>
            );
          })()}
        </div>
      )}

      {preview && (
        <>
          <div className="preview-summary">
            <span>
              <strong>{preview.fileName}</strong>
              {paths.length > 1 && (
                <span className="muted"> +{paths.length - 1} {t("imp.more")}</span>
              )}
            </span>
            <span className="muted">{preview.totalDataRows} {t("imp.dataRows")}</span>
            <span className="muted">{t("imp.delimiter")} {preview.delimiter}</span>
            <span className="muted">
              {t("imp.decimal")} “{preview.detected.decimalSeparator}”
            </span>
          </div>

          {paths.length > 1 && (
            <p className="notice-warn">
              {paths.length} {t("imp.multiSelected")}
            </p>
          )}

          {!preview.detected.confident && (
            <p className="notice-warn">{t("imp.notConfident")}</p>
          )}

          <div className="mapping-row">
            {(Object.keys(FIELD_LABELS) as Field[]).map((field) => (
              <label key={field} className="mapping-field">
                {fieldLabel(field)}
                <select
                  value={mapping[field] ?? ""}
                  onChange={(e) =>
                    setField(
                      field,
                      e.target.value === "" ? null : Number(e.target.value),
                    )
                  }
                >
                  <option value="">{t("imp.notMapped")}</option>
                  {preview.headers.map((h, i) => (
                    <option key={i} value={i}>
                      {h || `${t("imp.column")} ${i + 1}`}
                    </option>
                  ))}
                </select>
              </label>
            ))}
          </div>

          <div className="table-scroll">
            <table className="data-table" ref={tableRef}>
              <thead>
                <tr>
                  {preview.headers.map((h, i) => {
                    const f = fieldForColumn(i);
                    return (
                      <th key={i} className={f ? "col-mapped" : ""}>
                        {h || `${t("imp.column")} ${i + 1}`}
                        {f && (
                          <span className="col-tag">{fieldLabel(f)}</span>
                        )}
                      </th>
                    );
                  })}
                </tr>
              </thead>
              <tbody>
                {preview.rows.map((row, r) => (
                  <tr key={r}>
                    {preview.headers.map((_, c) => (
                      <td
                        key={c}
                        className={fieldForColumn(c) ? "col-mapped" : ""}
                      >
                        {row[c] ?? ""}
                      </td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {preview.totalDataRows > preview.rows.length && (
            <p className="muted">
              {t("imp.showingFirst")} {preview.rows.length} {t("imp.of")}{" "}
              {preview.totalDataRows} {t("imp.rows")}.
            </p>
          )}

          <div className="import-account">
            <label>
              <strong>{t("imp.account")}</strong>{" "}
              <select value={accountId} onChange={(e) => setAccountId(e.target.value)} aria-required="true">
                <option value="">{t("imp.accountChoose")}</option>
                {accounts.map((a) => (
                  <option key={a.id} value={a.id}>
                    {accountLabel(a)}
                  </option>
                ))}
              </select>
            </label>
            <p className="muted">
              {accountId
                ? `${t("imp.importInto")} ${accountLabel(accounts.find((a) => a.id === accountId) ?? { name: "?", icon: null })}`
                : t("imp.accountHelp")}
            </p>
          </div>

          <div className="import-footer">
            <button
              type="button"
              className="btn btn-primary"
              disabled={!mappingComplete || importing || !accountId}
              onClick={runImport}
            >
              {importing
                ? t("imp.importing")
                : paths.length > 1
                  ? `${t("imp.importN")} ${paths.length} ${t("imp.files")}`
                  : t("imp.importTransactions")}
            </button>
            <span className="muted">
              {mappingComplete ? t("imp.dupAuto") : t("imp.mapToEnable")}
            </span>
          </div>
        </>
      )}

      {!preview && !summaries && !loading && (
        <div className="placeholder-note">
          <p>{t("imp.noFiles")}</p>
        </div>
      )}
      </section>

      <section className="panel">
        <div className="panel-header">
          <h2>{t("imp.historyTitle")}</h2>
        </div>
        {notice && <p role="status">{notice}</p>}
        {batches.length === 0 ? (
          <p className="muted">{t("imp.historyEmpty")}</p>
        ) : (
          <table className="data-table">
            <thead>
              <tr>
                <th>{t("imp.colFile")}</th>
                <th>{t("imp.colWhen")}</th>
                <th className="num">{t("imp.colRows")}</th>
                <th>{t("imp.colAccount")}</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {batches.map((b) => (
                <Fragment key={b.id}>
                  <tr>
                    <td>{b.fileName}</td>
                    <td>{b.importedAt.slice(0, 16).replace("T", " ")}</td>
                    <td className="num">
                      {b.rowsImported} / {b.rowsDuplicate} / {b.rowsInvalid}
                    </td>
                    <td>{b.accountName ?? "—"}</td>
                    <td>
                      <button
                        type="button"
                        className="btn btn-sm"
                        onClick={() => {
                          setMoveFor(moveFor === b.id ? null : b.id);
                          setMoveTarget("");
                        }}
                      >
                        {t("imp.moveBatch")}
                      </button>
                    </td>
                  </tr>
                  {moveFor === b.id && (
                    <tr>
                      <td colSpan={5}>
                        {t("imp.moveBatchTitle")}{" "}
                        <select value={moveTarget} onChange={(e) => setMoveTarget(e.target.value)}>
                          <option value="">{t("imp.accountChoose")}</option>
                          {accounts
                            .filter((a) => a.id !== b.accountId)
                            .map((a) => (
                              <option key={a.id} value={a.id}>
                                {accountLabel(a)}
                              </option>
                            ))}
                        </select>{" "}
                        <button type="button" className="btn btn-primary btn-sm" disabled={!moveTarget} onClick={() => runMove(b.id)}>
                          {t("imp.moveConfirm")}
                        </button>{" "}
                        <button type="button" className="btn btn-sm" onClick={() => setMoveFor(null)}>
                          {t("imp.moveCancel")}
                        </button>
                      </td>
                    </tr>
                  )}
                </Fragment>
              ))}
            </tbody>
          </table>
        )}
      </section>

      <PaypalImport />
    </div>
  );
}
