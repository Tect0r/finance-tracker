import { useEffect, useState } from "react";
import { Navigation, type Section } from "./components/Navigation";
import { DashboardPage } from "./pages/DashboardPage";
import { BudgetPage } from "./pages/BudgetPage";
import { UpcomingPage } from "./pages/UpcomingPage";
import { AccountsPage } from "./pages/AccountsPage";
import { GoalsPage } from "./pages/GoalsPage";
import { MonthlyClosePage } from "./pages/MonthlyClosePage";
import { ImportPage } from "./pages/ImportPage";
import { PaypalReviewPage } from "./pages/PaypalReviewPage";
import { ReviewPage } from "./pages/ReviewPage";
import { TransactionsPage } from "./pages/TransactionsPage";
import { CategoriesPage } from "./pages/CategoriesPage";
import { RulesPage } from "./pages/RulesPage";
import { ReportsPage } from "./pages/ReportsPage";
import { SettingsPage } from "./pages/SettingsPage";
import { HelpPage } from "./pages/HelpPage";
import { accountsApi, settingsApi } from "./services/api";
import { getScopeAccountId, setScopeAccountId } from "./services/accountScope";
import { accountLabel } from "./services/accountMeta";
import type { Account } from "./types/account";
import { t } from "./i18n";
import { setFormatterConfig } from "./services/formatters";
import { setLanguage } from "./i18n";
import "./App.css";

function renderSection(
  section: Section,
  onNavigate: (s: Section) => void,
  onSettingsChanged: () => void,
) {
  switch (section) {
    case "Dashboard":
      return <DashboardPage onNavigate={onNavigate} />;
    case "Budget":
      return <BudgetPage />;
    case "Upcoming":
      return <UpcomingPage />;
    case "Accounts":
      return <AccountsPage />;
    case "Goals":
      return <GoalsPage />;
    case "Close":
      return <MonthlyClosePage />;
    case "Import":
      return <ImportPage />;
    case "PayPal":
      return <PaypalReviewPage />;
    case "Review":
      return <ReviewPage onNavigate={onNavigate} />;
    case "Transactions":
      return <TransactionsPage />;
    case "Categories":
      return <CategoriesPage />;
    case "Rules":
      return <RulesPage />;
    case "Reports":
      return <ReportsPage />;
    case "Settings":
      return <SettingsPage onSettingsChanged={onSettingsChanged} />;
    case "Help":
      return <HelpPage />;
  }
}

function App() {
  const [section, setSection] = useState<Section>("Dashboard");
  const [ready, setReady] = useState(false);
  const [reloadKey, setReloadKey] = useState(0);
  const [accounts, setAccounts] = useState<Account[]>([]);
  const [scopeId, setScopeId] = useState<string | null>(getScopeAccountId());
  // Bumped when accounts are edited elsewhere so the selector stays current.
  const [accountsKey, setAccountsKey] = useState(0);

  // Active accounts feed the selector. A persisted selection that is archived or
  // gone falls back to Gesamtübersicht.
  useEffect(() => {
    accountsApi
      .list()
      .then((list) => {
        const active = list.filter((a) => !a.isArchived);
        setAccounts(active);
        const saved = getScopeAccountId();
        if (saved && !active.some((a) => a.id === saved)) {
          setScopeAccountId(null);
          setScopeId(null);
        }
      })
      .catch(() => {});
  }, [accountsKey, section]);

  function handleScopeChange(id: string | null) {
    setScopeAccountId(id);
    setScopeId(id);
  }

  useEffect(() => {
    settingsApi
      .get()
      .then((s) => {
        setFormatterConfig(s.currency, s.dateFormat, s.descriptionSource);
        setLanguage(s.language);
      })
      .catch(() => {}) // fall back to defaults
      .finally(() => setReady(true));
  }, []);

  // Re-apply formatting/language config and force the whole tree to refresh
  // (the sidebar too, so translated labels update).
  async function handleSettingsChanged() {
    try {
      const s = await settingsApi.get();
      setFormatterConfig(s.currency, s.dateFormat, s.descriptionSource);
      setLanguage(s.language);
    } catch {
      // keep current config
    }
    setReloadKey((k) => k + 1);
  }

  if (!ready) return null;

  const scopeAccount = accounts.find((a) => a.id === scopeId) ?? null;

  return (
    <div className="app-shell" key={reloadKey}>
      <Navigation
        active={section}
        onSelect={(s) => {
          setSection(s);
          setAccountsKey((k) => k + 1);
        }}
        accounts={accounts}
        scopeId={scopeId}
        onScopeChange={handleScopeChange}
      />
      <main className="content">
        {scopeAccount ? (
          <div className="scope-banner" role="status">
            <strong>{t("accountScope.viewing")}:</strong> {accountLabel(scopeAccount)} (
            {t(`enums.acct_${scopeAccount.type}`)}) — {t("accountScope.hintOne")}
          </div>
        ) : (
          <div className="scope-banner scope-banner-all" role="status">
            <strong>{t("accountScope.viewing")}:</strong> {t("accountScope.viewingAll")} —{" "}
            {t("accountScope.hintAll")}
          </div>
        )}
        {/* Remount on scope change so every page re-fetches with the new view. */}
        <div key={scopeId ?? "all"}>
          {renderSection(section, setSection, handleSettingsChanged)}
        </div>
      </main>
    </div>
  );
}

export default App;
