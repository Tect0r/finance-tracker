import { useEffect, useState } from "react";
import { open, save } from "@tauri-apps/plugin-dialog";
import { backupApi, paypalApi, settingsApi } from "../services/api";
import { CURRENCIES, DATE_FORMATS, DESCRIPTION_SOURCES } from "../types/settings";
import { MlPanel } from "../components/MlPanel";
import { LANGUAGES, t } from "../i18n";
import {
  exportedTxMsg,
  deletedTxMsg,
  importedMsg,
  deletedPaypalMsg,
} from "../services/messages";

interface SettingsPageProps {
  onSettingsChanged: () => void;
}

type Status = { kind: "ok" | "err"; text: string } | null;

export function SettingsPage({ onSettingsChanged }: SettingsPageProps) {
  const [currency, setCurrency] = useState("EUR");
  const [dateFormat, setDateFormat] = useState("DD.MM.YYYY");
  const [descriptionSource, setDescriptionSource] = useState("enriched");
  const [language, setLanguage] = useState("en");
  const [fuzzyAmountTolerance, setFuzzyAmountTolerance] = useState(1.0);
  const [dbPath, setDbPath] = useState("");
  const [status, setStatus] = useState<Status>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    settingsApi.get().then((s) => {
      setCurrency(s.currency);
      setDateFormat(s.dateFormat);
      setDescriptionSource(s.descriptionSource);
      setLanguage(s.language);
      setFuzzyAmountTolerance(s.fuzzyAmountTolerance);
    });
    settingsApi.dbPath().then(setDbPath).catch(() => {});
  }, []);

  function ok(text: string) {
    setStatus({ kind: "ok", text });
  }
  function err(e: unknown) {
    setStatus({ kind: "err", text: String(e) });
  }

  async function run(fn: () => Promise<void>) {
    setBusy(true);
    setStatus(null);
    try {
      await fn();
    } catch (e) {
      err(e);
    } finally {
      setBusy(false);
    }
  }

  async function saveSettings() {
    await run(async () => {
      await settingsApi.set({
        currency,
        dateFormat,
        descriptionSource,
        language,
        fuzzyAmountTolerance,
      });
      onSettingsChanged();
      ok(t("settings.saved"));
    });
  }

  async function backup() {
    const dest = await save({
      defaultPath: "finance-backup.db",
      filters: [{ name: "SQLite database", extensions: ["db"] }],
    });
    if (!dest) return;
    await run(async () => {
      await settingsApi.backup(dest);
      ok(t("settings.backedUp"));
    });
  }

  async function restore() {
    if (
      !window.confirm(t("settings.confirmRestore"))
    )
      return;
    const src = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "SQLite database", extensions: ["db"] }],
    });
    if (typeof src !== "string") return;
    await run(async () => {
      await settingsApi.restore(src);
      // The restored database may carry different preferences — reload them.
      const s = await settingsApi.get();
      setCurrency(s.currency);
      setDateFormat(s.dateFormat);
      setDescriptionSource(s.descriptionSource);
      setLanguage(s.language);
      setFuzzyAmountTolerance(s.fuzzyAmountTolerance);
      onSettingsChanged();
      ok(t("settings.restored"));
    });
  }

  function backupDate() {
    return new Date().toISOString().slice(0, 10);
  }

  async function fullBackup() {
    const dest = await save({
      defaultPath: `FinanceTracker-Backup-${backupDate()}.financebackup`,
      filters: [{ name: "Finance Tracker backup", extensions: ["financebackup"] }],
    });
    if (!dest) return;
    await run(async () => {
      await backupApi.create(dest);
      ok(t("settings.fullBackupDone"));
    });
  }

  async function fullRestore() {
    const src = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "Finance Tracker backup", extensions: ["financebackup"] }],
    });
    if (typeof src !== "string") return;
    await run(async () => {
      // Verify first (nothing is changed yet) so the confirmation can show what is inside.
      const m = await backupApi.inspect(src);
      const summary = `${t("settings.fullRestoreSummary")}\n${m.createdAt.slice(0, 19).replace("T", " ")} · v${m.appVersion}\n` +
        Object.entries(m.counts).map(([k, v]) => `${k}: ${v}`).join(", ");
      if (!window.confirm(`${summary}\n\n${t("settings.fullRestoreConfirm")}`)) return;
      await backupApi.restore(src);
      const s = await settingsApi.get();
      setCurrency(s.currency);
      setDateFormat(s.dateFormat);
      setDescriptionSource(s.descriptionSource);
      setLanguage(s.language);
      setFuzzyAmountTolerance(s.fuzzyAmountTolerance);
      onSettingsChanged();
      ok(t("settings.fullRestoreDone"));
    });
  }

  async function exportCsv() {
    const dest = await save({
      defaultPath: "transactions.csv",
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    if (!dest) return;
    await run(async () => {
      const n = await settingsApi.exportTransactionsCsv(dest);
      ok(exportedTxMsg(n));
    });
  }

  async function exportJson(kind: "categories" | "rules") {
    const dest = await save({
      defaultPath: `${kind}.json`,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (!dest) return;
    await run(async () => {
      if (kind === "categories") await settingsApi.exportCategoriesJson(dest);
      else await settingsApi.exportRulesJson(dest);
      ok(t("msg.exportDone"));
    });
  }

  async function importJson(kind: "categories" | "rules") {
    const path = await open({
      multiple: false,
      directory: false,
      filters: [{ name: "JSON", extensions: ["json"] }],
    });
    if (typeof path !== "string") return;
    await run(async () => {
      const summary =
        kind === "categories"
          ? await settingsApi.importCategoriesJson(path)
          : await settingsApi.importRulesJson(path);
      ok(importedMsg(summary.imported, summary.skipped));
      onSettingsChanged();
    });
  }

  async function deleteAllTransactions() {
    if (
      !window.confirm(t("settings.confirmDeleteAll"))
    )
      return;
    await run(async () => {
      const n = await settingsApi.deleteAllTransactions();
      ok(deletedTxMsg(n));
      onSettingsChanged();
    });
  }

  async function deletePaypalData() {
    if (
      !window.confirm(t("settings.confirmDeletePaypal"))
    )
      return;
    await run(async () => {
      const r = await paypalApi.deleteAll();
      ok(deletedPaypalMsg(r.importsDeleted, r.transactionsReverted));
      onSettingsChanged();
    });
  }

  async function resetDatabase() {
    if (
      !window.confirm(t("settings.confirmReset"))
    )
      return;
    await run(async () => {
      await settingsApi.resetDatabase();
      ok(t("settings.resetDone"));
      onSettingsChanged();
    });
  }

  return (
    <div className="page">
      <header className="page-header">
        <h1>{t("settings.title")}</h1>
      </header>

      {status && (
        <p className={status.kind === "ok" ? "notice-ok" : "form-error"}>
          {status.text}
        </p>
      )}

      <section className="panel">
        <h2>{t("settings.languageDisplay")}</h2>
        <div className="settings-row">
          <label>
            {t("settings.language")}
            <select value={language} onChange={(e) => setLanguage(e.target.value)}>
              {LANGUAGES.map((l) => (
                <option key={l.value} value={l.value}>
                  {l.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("settings.currency")}
            <select
              value={currency}
              onChange={(e) => setCurrency(e.target.value)}
            >
              {CURRENCIES.map((c) => (
                <option key={c} value={c}>
                  {c}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("settings.dateFormat")}
            <select
              value={dateFormat}
              onChange={(e) => setDateFormat(e.target.value)}
            >
              {DATE_FORMATS.map((d) => (
                <option key={d} value={d}>
                  {d}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("settings.descriptionShown")}
            <select
              value={descriptionSource}
              onChange={(e) => setDescriptionSource(e.target.value)}
            >
              {DESCRIPTION_SOURCES.map((d) => (
                <option key={d.value} value={d.value}>
                  {d.label}
                </option>
              ))}
            </select>
          </label>
          <label>
            {t("settings.fuzzyTolerance")}
            <input
              type="number"
              min={0}
              max={20}
              step={0.1}
              value={fuzzyAmountTolerance}
              onChange={(e) => setFuzzyAmountTolerance(Number(e.target.value))}
            />
          </label>
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy}
            onClick={saveSettings}
          >
            {t("settings.save")}
          </button>
        </div>
        <p className="muted">{t("settings.descriptionHelp")}</p>
        <p className="muted">{t("settings.fuzzyToleranceHelp")}</p>
      </section>

      <MlPanel />

      <section className="panel">
        <h2>{t("settings.dataLocation")}</h2>
        <p className="muted">{t("settings.dataStoredAt")}</p>
        <p>
          <code>{dbPath || "…"}</code>
        </p>
      </section>

      <section className="panel">
        <h2>{t("settings.backup")}</h2>
        <p className="muted">{t("settings.fullBackupHint")}</p>
        <p className="form-warning" role="note">
          ⚠ {t("settings.fullBackupPrivacy")}
        </p>
        <div className="settings-actions">
          <button type="button" className="btn btn-primary" disabled={busy} onClick={fullBackup}>
            {t("settings.fullBackup")}
          </button>
          <button type="button" className="btn" disabled={busy} onClick={backup}>
            {t("settings.backupDb")}
          </button>
          <button type="button" className="btn" disabled={busy} onClick={exportCsv}>
            {t("settings.exportTx")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => exportJson("categories")}
          >
            {t("settings.exportCategories")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => exportJson("rules")}
          >
            {t("settings.exportRules")}
          </button>
        </div>
      </section>

      <section className="panel">
        <h2>{t("settings.importRestore")}</h2>
        <div className="settings-actions">
          <button type="button" className="btn" disabled={busy} onClick={fullRestore}>
            {t("settings.fullRestore")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={restore}
          >
            {t("settings.restoreDb")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => importJson("categories")}
          >
            {t("settings.importCategories")}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={() => importJson("rules")}
          >
            {t("settings.importRules")}
          </button>
        </div>
        <p className="muted">{t("settings.importHelp")}</p>
      </section>

      <section className="panel danger-zone">
        <h2>{t("settings.danger")}</h2>
        <div className="settings-actions">
          <button
            type="button"
            className="btn btn-danger"
            disabled={busy}
            onClick={deleteAllTransactions}
          >
            {t("settings.delAllTx")}
          </button>
          <button
            type="button"
            className="btn btn-danger"
            disabled={busy}
            onClick={deletePaypalData}
          >
            {t("settings.delPaypal")}
          </button>
          <button
            type="button"
            className="btn btn-danger"
            disabled={busy}
            onClick={resetDatabase}
          >
            {t("settings.resetDb")}
          </button>
        </div>
        <p className="muted">{t("settings.dangerHelp")}</p>
      </section>
    </div>
  );
}
