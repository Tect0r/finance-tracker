import { Fragment, useEffect, useState } from "react";
import { ACCOUNT_COLORS, ACCOUNT_ICONS, colorHex } from "../services/accountMeta";
import { accountsApi } from "../services/api";
import { SortHeader, useSortable } from "../components/SortableTable";
import { PageHeader } from "../components/PageHeader";
import { useResizableColumns } from "../hooks/useResizableColumns";
import { currentMonth, formatAmount, formatDate } from "../services/formatters";
import { t } from "../i18n";
import {
  ACCOUNT_TYPES,
  type Account,
  type AccountType,
  type SafeToSpend,
} from "../types/account";

export function AccountsPage() {
  const tableRef = useResizableColumns("accounts");
  const month = currentMonth();
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [safe, setSafe] = useState<SafeToSpend | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<string | null>(null);

  // New-account form.
  const [name, setName] = useState("");
  const [type, setType] = useState<AccountType>("checking");
  const [balance, setBalance] = useState("");

  // Per-account balance drafts + next income date draft.
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [incomeDate, setIncomeDate] = useState("");

  // Inline details editor (one account at a time).
  const [editId, setEditId] = useState<string | null>(null);
  const [edit, setEdit] = useState({ name: "", provider: "", ibanSuffix: "", icon: "", colorToken: "" });

  async function refresh() {
    setLoading(true);
    setError(null);
    try {
      const [accs, s] = await Promise.all([
        accountsApi.list(),
        accountsApi.safeToSpend(month),
      ]);
      setAccounts(accs);
      setSafe(s);
      setDrafts(
        Object.fromEntries(accs.map((a) => [a.id, String(a.currentBalance)])),
      );
      setIncomeDate(s.horizonIsNextIncome ? s.horizonDate : "");
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  }

  useEffect(() => {
    refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  async function run(fn: () => Promise<unknown>) {
    setError(null);
    try {
      await fn();
      await refresh();
    } catch (e) {
      setError(String(e));
    }
  }

  async function createAccount(e: React.FormEvent) {
    e.preventDefault();
    const amount = balance.trim() === "" ? 0 : Number(balance.replace(",", "."));
    if (name.trim() === "" || Number.isNaN(amount)) {
      setError("Enter a name and a numeric balance.");
      return;
    }
    await run(async () => {
      await accountsApi.create({
        name: name.trim(),
        type,
        currentBalance: amount,
      });
      setName("");
      setBalance("");
      setType("checking");
    });
  }

  async function commitBalance(a: Account) {
    const raw = drafts[a.id] ?? "";
    const amount = Number(raw.replace(",", "."));
    if (Number.isNaN(amount) || amount === a.currentBalance) return;
    await run(() =>
      accountsApi.update({
        id: a.id,
        name: a.name,
        type: a.type,
        currentBalance: amount,
        includeInSafeToSpend: a.includeInSafeToSpend,
        isArchived: a.isArchived,
      }),
    );
  }

  function startEdit(a: Account) {
    setEditId(a.id);
    setEdit({
      name: a.name,
      provider: a.provider ?? "",
      ibanSuffix: a.ibanSuffix ?? "",
      icon: a.icon ?? "",
      colorToken: a.colorToken ?? "",
    });
  }

  async function saveEdit(a: Account) {
    if (edit.name.trim() === "") {
      setError(t("accounts.namePlaceholder"));
      return;
    }
    await run(async () => {
      await accountsApi.update({
        id: a.id,
        name: edit.name.trim(),
        type: a.type,
        currentBalance: a.currentBalance,
        includeInSafeToSpend: a.includeInSafeToSpend,
        isArchived: a.isArchived,
        provider: edit.provider.trim(),
        ibanSuffix: edit.ibanSuffix.trim(),
        icon: edit.icon,
        colorToken: edit.colorToken,
      });
      setEditId(null);
    });
  }

  async function move(index: number, delta: number) {
    const ids = accounts.map((a) => a.id);
    const j = index + delta;
    if (j < 0 || j >= ids.length) return;
    [ids[index], ids[j]] = [ids[j], ids[index]];
    await run(() => accountsApi.reorder(ids));
  }

  async function removeAccount(a: Account) {
    if (a.transactionCount > 0) {
      setError(t("accountMgmt.removeBlocked"));
      return;
    }
    if (!window.confirm(`${t("accountMgmt.removeConfirm")}\n\n${a.name}`)) return;
    await run(() => accountsApi.remove(a.id));
  }

  const accountSort = useSortable(accounts, {
    name: (a) => a.name,
    type: (a) => a.type,
    balance: (a) => a.currentBalance,
    include: (a) => (a.includeInSafeToSpend ? 1 : 0),
    status: (a) => (a.isArchived ? 1 : 0),
  });

  const statusClass =
    safe?.status === "negative"
      ? "budget-over"
      : safe?.status === "low"
        ? "budget-warning"
        : "budget-ok";

  return (
    <div className="page">
      <PageHeader title={`${t("nav.Accounts")} & Safe to spend`} />

      {error && <p className="form-error">{error}</p>}

      {loading ? (
        <p className="muted">{t("common.loading")}</p>
      ) : (
        <>
          {/* Safe-to-spend explanation */}
          <section className="panel">
            <div className="panel-header">
              <h2>{t("accounts.safeToSpend")}</h2>
              {safe && (
                <span className={`budget-status-label ${statusClass}`}>
                  {t(`accounts.status_${safe.status}`)}
                </span>
              )}
            </div>
            {!safe?.hasAccounts ? (
              <p className="muted">{t("accounts.addAccountHint")}</p>
            ) : (
              safe && (
                <>
                  <p className="safe-headline">
                    <span className={statusClass}>
                      {formatAmount(safe.safeToSpend)}
                    </span>{" "}
                    <span className="muted">
                      {t("accounts.safeUntil")}{" "}
                      {formatDate(safe.horizonDate)}
                      {safe.horizonIsNextIncome
                        ? ` ${t("accounts.nextIncomeTag")}`
                        : ` ${t("accounts.monthEndTag")}`}
                    </span>
                  </p>
                  {safe.status !== "ok" && (
                    <p className="banner-warn">
                      {t("accounts.lowBufferPrefix")}{" "}
                      {formatAmount(safe.safeToSpend)} {t("accounts.lowBufferSuffix")}
                    </p>
                  )}
                  <ul className="calc-explain">
                    <li>
                      <span>{t("accounts.currentBalanceIncluded")}</span>
                      <span className="num">{formatAmount(safe.currentBalance)}</span>
                    </li>
                    <li>
                      <span>{t("accounts.minusUpcoming")}</span>
                      <span className="num">−{formatAmount(safe.upcomingTotal)}</span>
                    </li>
                    <li>
                      <span>{t("accounts.minusSavings")}</span>
                      <span className="num">
                        −{formatAmount(safe.plannedSavingsRemaining)}
                      </span>
                    </li>
                    <li className="calc-total">
                      <span>{t("accounts.safeToSpend")}</span>
                      <span className="num">{formatAmount(safe.safeToSpend)}</span>
                    </li>
                  </ul>
                  {safe.upcoming.length > 0 && (
                    <div className="calc-upcoming">
                      <p className="muted">{t("accounts.subtractedUpcoming")}</p>
                      <ul>
                        {safe.upcoming.map((u, i) => (
                          <li key={i}>
                            {formatDate(u.expectedDate)} — {u.name}:{" "}
                            {formatAmount(u.expectedAmount)}
                          </li>
                        ))}
                      </ul>
                    </div>
                  )}
                </>
              )
            )}

            <div className="form-row">
              <label>
                {t("accounts.nextIncomeDate")}
                <input
                  type="date"
                  value={incomeDate}
                  onChange={(e) => setIncomeDate(e.target.value)}
                />
              </label>
              <button
                type="button"
                className="btn btn-sm"
                onClick={() =>
                  run(() =>
                    accountsApi.setNextIncomeDate(
                      month,
                      incomeDate === "" ? null : incomeDate,
                    ),
                  )
                }
              >
                {t("accounts.saveDate")}
              </button>
            </div>
          </section>

          {/* Account list */}
          <section className="panel">
            <h2>{t("accounts.accounts")}</h2>
            <p className="muted">{t("accounts.accountsHint")}</p>
            <table className="data-table" ref={tableRef}>
              <thead>
                <tr>
                  <SortHeader label={t("accounts.colName")} sortKey="name" sort={accountSort.sort} onSort={accountSort.requestSort} />
                  <SortHeader label={t("accounts.colType")} sortKey="type" sort={accountSort.sort} onSort={accountSort.requestSort} />
                  <SortHeader label={t("accounts.colBalance")} sortKey="balance" sort={accountSort.sort} onSort={accountSort.requestSort} className="num" />
                  <SortHeader label={t("accounts.colInSafe")} sortKey="include" sort={accountSort.sort} onSort={accountSort.requestSort} />
                  <SortHeader label={t("accounts.colStatus")} sortKey="status" sort={accountSort.sort} onSort={accountSort.requestSort} />
                  <th className="num">{t("accountMgmt.txCount")}</th>
                  <th>{t("accounts.colActions")}</th>
                </tr>
              </thead>
              <tbody>
                {accountSort.sorted.map((a) => {
                  const orderIdx = accounts.findIndex((x) => x.id === a.id);
                  const hex = colorHex(a.colorToken);
                  return (
                    <Fragment key={a.id}>
                      <tr className={a.isArchived ? "row-inactive" : ""}>
                        <td>
                          <span className="acct-chip">
                            {hex && <span className="acct-swatch" style={{ background: hex }} aria-hidden="true" />}
                            {a.icon && <span aria-hidden="true">{a.icon}</span>}
                            <span>{a.name}</span>
                            {a.isDefault && (
                              <span className="muted" title={t("accountMgmt.defaultHint")}>
                                [{t("accountMgmt.defaultBadge")}]
                              </span>
                            )}
                          </span>
                          {(a.provider || a.ibanSuffix) && (
                            <div className="muted">
                              {[a.provider, a.ibanSuffix ? `…${a.ibanSuffix}` : null].filter(Boolean).join(" · ")}
                            </div>
                          )}
                        </td>
                        <td>{t(`enums.acct_${a.type}`)}</td>
                        <td className="num">
                          <input
                            type="text"
                            inputMode="decimal"
                            className="budget-input"
                            value={drafts[a.id] ?? ""}
                            onChange={(e) => setDrafts((d) => ({ ...d, [a.id]: e.target.value }))}
                            onBlur={() => commitBalance(a)}
                            onKeyDown={(e) => {
                              if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                            }}
                          />
                        </td>
                        <td>
                          <input
                            type="checkbox"
                            checked={a.includeInSafeToSpend}
                            onChange={(e) =>
                              run(() =>
                                accountsApi.update({
                                  id: a.id,
                                  name: a.name,
                                  type: a.type,
                                  currentBalance: a.currentBalance,
                                  includeInSafeToSpend: e.target.checked,
                                  isArchived: a.isArchived,
                                }),
                              )
                            }
                          />
                        </td>
                        <td>{a.isArchived ? t("accounts.archived") : t("accounts.active")}</td>
                        <td className="num">{a.transactionCount}</td>
                        <td className="actions-cell">
                          <button type="button" className="btn btn-sm" aria-label={t("accountMgmt.moveUp")} title={t("accountMgmt.moveUp")} disabled={orderIdx <= 0} onClick={() => move(orderIdx, -1)}>
                            ↑
                          </button>{" "}
                          <button type="button" className="btn btn-sm" aria-label={t("accountMgmt.moveDown")} title={t("accountMgmt.moveDown")} disabled={orderIdx < 0 || orderIdx >= accounts.length - 1} onClick={() => move(orderIdx, 1)}>
                            ↓
                          </button>{" "}
                          <button type="button" className="btn btn-sm" onClick={() => (editId === a.id ? setEditId(null) : startEdit(a))}>
                            {t("accountMgmt.edit")}
                          </button>{" "}
                          <button
                            type="button"
                            className="btn btn-sm"
                            onClick={() =>
                              run(() =>
                                accountsApi.update({
                                  id: a.id,
                                  name: a.name,
                                  type: a.type,
                                  currentBalance: a.currentBalance,
                                  includeInSafeToSpend: a.includeInSafeToSpend,
                                  isArchived: !a.isArchived,
                                }),
                              )
                            }
                          >
                            {a.isArchived ? t("accounts.restore") : t("accounts.archive")}
                          </button>{" "}
                          <button
                            type="button"
                            className="btn btn-sm"
                            disabled={a.transactionCount > 0}
                            title={a.transactionCount > 0 ? t("accountMgmt.removeBlocked") : t("accountMgmt.remove")}
                            onClick={() => removeAccount(a)}
                          >
                            {t("accountMgmt.remove")}
                          </button>
                        </td>
                      </tr>
                      {editId === a.id && (
                        <tr className="acct-edit-row">
                          <td colSpan={7}>
                            <div className="acct-edit-grid">
                              <label>
                                {t("accounts.colName")}
                                <input type="text" value={edit.name} onChange={(e) => setEdit({ ...edit, name: e.target.value })} />
                              </label>
                              <label>
                                {t("accountMgmt.provider")}
                                <input type="text" value={edit.provider} onChange={(e) => setEdit({ ...edit, provider: e.target.value })} />
                              </label>
                              <label>
                                {t("accountMgmt.ibanSuffix")}
                                <input type="text" maxLength={8} value={edit.ibanSuffix} onChange={(e) => setEdit({ ...edit, ibanSuffix: e.target.value })} />
                              </label>
                              <label>
                                {t("accountMgmt.icon")}
                                <select value={edit.icon} onChange={(e) => setEdit({ ...edit, icon: e.target.value })}>
                                  <option value="">—</option>
                                  {ACCOUNT_ICONS.map((ic) => (
                                    <option key={ic} value={ic}>
                                      {ic}
                                    </option>
                                  ))}
                                </select>
                              </label>
                              <label>
                                {t("accountMgmt.color")}
                                <select value={edit.colorToken} onChange={(e) => setEdit({ ...edit, colorToken: e.target.value })}>
                                  <option value="">{t("accountMgmt.colorNone")}</option>
                                  {ACCOUNT_COLORS.map((c) => (
                                    <option key={c.token} value={c.token}>
                                      {t(`accountMgmt.c_${c.token}`)}
                                    </option>
                                  ))}
                                </select>
                              </label>
                              <button type="button" className="btn btn-primary btn-sm" onClick={() => saveEdit(a)}>
                                {t("accountMgmt.save")}
                              </button>
                              <button type="button" className="btn btn-sm" onClick={() => setEditId(null)}>
                                {t("accountMgmt.cancel")}
                              </button>
                            </div>
                          </td>
                        </tr>
                      )}
                    </Fragment>
                  );
                })}
                {accounts.length === 0 && (
                  <tr>
                    <td colSpan={7} className="muted">
                      {t("accounts.noAccounts")}
                    </td>
                  </tr>
                )}
              </tbody>
            </table>

            <form className="form-row" onSubmit={createAccount}>
              <label>
                {t("accounts.colName")}
                <input
                  type="text"
                  value={name}
                  onChange={(e) => setName(e.target.value)}
                  placeholder={t("accounts.namePlaceholder")}
                />
              </label>
              <label>
                {t("accounts.colType")}
                <select
                  value={type}
                  onChange={(e) => setType(e.target.value as AccountType)}
                >
                  {ACCOUNT_TYPES.map((ty) => (
                    <option key={ty} value={ty}>
                      {t(`enums.acct_${ty}`)}
                    </option>
                  ))}
                </select>
              </label>
              <label>
                {t("accounts.colBalance")}
                <input
                  type="text"
                  inputMode="decimal"
                  value={balance}
                  onChange={(e) => setBalance(e.target.value)}
                  placeholder="0.00"
                />
              </label>
              <button type="submit" className="btn btn-primary">
                {t("accounts.addAccount")}
              </button>
            </form>
          </section>
        </>
      )}
    </div>
  );
}
