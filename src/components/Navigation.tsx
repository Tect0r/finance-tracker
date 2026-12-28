import { t } from "../i18n";
import { accountLabel } from "../services/accountMeta";
import type { Account } from "../types/account";

export const SECTIONS = [
  "Dashboard",
  "Budget",
  "Upcoming",
  "Accounts",
  "Goals",
  "Close",
  "Transactions",
  "Review",
  "Categories",
  "Rules",
  "Import",
  "PayPal",
  "Reports",
  "Settings",
  "Help",
] as const;

export type Section = (typeof SECTIONS)[number];

/** Grouped sidebar (redesign spec §2). Internal section keys stay stable; only
 * the displayed group titles and item labels are translated. */
const NAV_GROUPS: { titleKey: string; items: Section[] }[] = [
  { titleKey: "nav.groupOverview", items: ["Dashboard", "Reports", "Close"] },
  { titleKey: "nav.groupPlanning", items: ["Budget", "Upcoming", "Accounts", "Goals"] },
  { titleKey: "nav.groupTransactions", items: ["Transactions", "Review", "Import", "PayPal"] },
  { titleKey: "nav.groupConfiguration", items: ["Categories", "Rules", "Settings", "Help"] },
];

interface NavigationProps {
  active: Section;
  onSelect: (section: Section) => void;
  /** Active (non-archived) accounts for the view selector. */
  accounts: Account[];
  /** Selected account id, or null for Gesamtübersicht. */
  scopeId: string | null;
  onScopeChange: (id: string | null) => void;
}

const MANAGE = "__manage__";

export function Navigation({
  active,
  onSelect,
  accounts,
  scopeId,
  onScopeChange,
}: NavigationProps) {
  return (
    <nav className="sidebar">
      <div className="sidebar-brand">Local Finance Tracker</div>
      <div className="account-scope">
        <label htmlFor="account-scope-select" className="sidebar-group-title">
          {t("accountScope.label")}
        </label>
        <select
          id="account-scope-select"
          className="account-scope-select"
          value={scopeId ?? ""}
          onChange={(e) => {
            const v = e.target.value;
            if (v === MANAGE) {
              onSelect("Accounts");
            } else {
              onScopeChange(v === "" ? null : v);
            }
          }}
        >
          <option value="">{t("accountScope.all")}</option>
          {accounts.length > 0 && <option disabled>────────────</option>}
          {accounts.map((a) => (
            <option key={a.id} value={a.id}>
              {accountLabel(a)} ({t(`enums.acct_${a.type}`)})
            </option>
          ))}
          <option disabled>────────────</option>
          <option value={MANAGE}>{t("accountScope.manage")}</option>
        </select>
      </div>
      {NAV_GROUPS.map((group) => (
        <div key={group.titleKey} className="sidebar-group">
          <div className="sidebar-group-title">{t(group.titleKey)}</div>
          <ul className="sidebar-nav">
            {group.items.map((section) => (
              <li key={section}>
                <button
                  type="button"
                  className={section === active ? "nav-item active" : "nav-item"}
                  onClick={() => onSelect(section)}
                >
                  {t(`nav.${section}`)}
                </button>
              </li>
            ))}
          </ul>
        </div>
      ))}
    </nav>
  );
}
