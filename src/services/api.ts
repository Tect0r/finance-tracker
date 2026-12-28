import { invoke } from "@tauri-apps/api/core";
import { getScopeAccountId } from "./accountScope";
import type { EnvelopeTx, Tag } from "../types/tag";
import type { AccountFlow, TransferLink, TransferSuggestion } from "../types/transfer";

const scope = () => getScopeAccountId();
import type {
  Category,
  CategoryUpdate,
  NewCategory,
} from "../types/category";
import type { NewRule, Rule, RuleUpdate } from "../types/rule";
import type {
  CsvPreview,
  ImportRequest,
  ImportBatchRow,
  ImportSummary,
} from "../types/import";
import type { BankRef, PaypalDeleteResult, PaypalImportResult, PaypalMatchRow, PaypalPreview } from "../types/paypal";
import type {
  NewTransaction,
  Transaction,
  TransactionFilter,
  TransactionUpdate,
} from "../types/transaction";
import type {
  CategoryBreakdownRow,
  CategorySpend,
  CategoryTrend,
  Dashboard,
  YearDashboard,
  ExpenseGroupRow,
  LargestTx,
  MerchantRow,
  MonthlyOverview,
  MonthNet,
  MonthSavings,
  RecurringRow,
  UnusualRow,
} from "../types/report";
import type { AppSettings, ImportJsonSummary } from "../types/settings";
import type { MlStatus, TrainResult } from "../types/ml";
import type { BudgetView } from "../types/budget";
import type {
  CloseReview,
  MatchCandidate,
  MonthPlan,
  PlannedPayment,
  UpcomingSummary,
} from "../types/plan";
import type { RecurringPayment, UpcomingPayment } from "../types/recurring";
import type {
  Account,
  AccountUpdate,
  NewAccount,
  SafeToSpend,
} from "../types/account";
import type { FinancialGoal, GoalUpdate, NewGoal } from "../types/goal";
import type { MonthlyCloseSummary, PlanningAction } from "../types/close";

/**
 * Thin wrappers around the Rust backend commands. Each function maps 1:1 to a
 * `#[tauri::command]`. Errors thrown by the backend surface as rejected
 * promises with a user-facing string message.
 */

export const categoriesApi = {
  list(): Promise<Category[]> {
    return invoke("list_categories");
  },
  create(payload: NewCategory): Promise<Category> {
    return invoke("create_category", { payload });
  },
  update(payload: CategoryUpdate): Promise<Category> {
    return invoke("update_category", { payload });
  },
  setActive(id: string, active: boolean): Promise<Category> {
    return invoke("set_category_active", { id, active });
  },
  /** Deletes the category and returns how many transactions moved to Unknown. */
  delete(id: string): Promise<number> {
    return invoke("delete_category", { id });
  },
};

export const rulesApi = {
  list(): Promise<Rule[]> {
    return invoke("list_rules");
  },
  create(payload: NewRule): Promise<Rule> {
    return invoke("create_rule", { payload });
  },
  update(payload: RuleUpdate): Promise<Rule> {
    return invoke("update_rule", { payload });
  },
  setActive(id: string, active: boolean): Promise<Rule> {
    return invoke("set_rule_active", { id, active });
  },
  delete(id: string): Promise<void> {
    return invoke("delete_rule", { id });
  },
  applyToUncategorized(): Promise<number> {
    return invoke("apply_rules_to_uncategorized");
  },
  applyToAll(): Promise<number> {
    return invoke("apply_rules_to_all");
  },
  reapplyToReview(): Promise<ReapplySummary> {
    return invoke("reapply_rules_to_review");
  },
};

export interface ReapplySummary {
  reapplied: number;
  categorized: number;
  stillNeedReview: number;
}

export const importApi = {
  preview(path: string): Promise<CsvPreview> {
    return invoke("preview_csv", { path });
  },
  run(req: ImportRequest): Promise<ImportSummary> {
    return invoke("import_transactions", { req });
  },
  listBatches(): Promise<ImportBatchRow[]> {
    return invoke("list_import_batches", { accountId: scope() });
  },
  moveBatch(batchId: string, accountId: string): Promise<number> {
    return invoke("move_import_batch_to_account", { batchId, accountId });
  },
  moveTransactions(ids: string[], accountId: string): Promise<number> {
    return invoke("move_transactions_to_account", { ids, accountId });
  },
};

export const paypalApi = {
  preview(path: string): Promise<PaypalPreview> {
    return invoke("preview_paypal_csv", { path });
  },
  import(path: string): Promise<PaypalImportResult> {
    return invoke("import_paypal_csv", { path });
  },
  confirm(rowId: string): Promise<void> {
    return invoke("confirm_paypal_match", { rowId });
  },
  ignore(rowId: string): Promise<void> {
    return invoke("ignore_paypal_match", { rowId });
  },
  setMatch(rowId: string, transactionId: string): Promise<void> {
    return invoke("set_paypal_match", { rowId, transactionId });
  },
  manualCandidates(rowId: string): Promise<BankRef[]> {
    return invoke("list_manual_bank_candidates", { rowId });
  },
  listMatches(status?: string): Promise<PaypalMatchRow[]> {
    return invoke("list_paypal_matches", { status: status ?? null, accountId: scope() });
  },
  deleteAll(): Promise<PaypalDeleteResult> {
    return invoke("delete_all_paypal_data");
  },
};

export const transactionsApi = {
  list(filter: TransactionFilter): Promise<Transaction[]> {
    return invoke("list_transactions", { filter: { accountId: scope(), ...filter } });
  },
  months(): Promise<string[]> {
    return invoke("list_transaction_months", { accountId: scope() });
  },
  /** Whether an active rule already categorizes this description to the category
   * (so learning it again would be redundant). */
  checkAlreadyLearned(description: string, categoryId: string): Promise<boolean> {
    return invoke("check_already_learned", { description, categoryId });
  },
  create(payload: NewTransaction): Promise<Transaction> {
    return invoke("create_transaction", { payload });
  },
  update(payload: TransactionUpdate): Promise<Transaction> {
    return invoke("update_transaction", { payload });
  },
  bulkSetCategory(ids: string[], categoryId: string): Promise<number> {
    return invoke("bulk_set_category", { ids, categoryId });
  },
  delete(ids: string[]): Promise<number> {
    return invoke("delete_transactions", { ids });
  },
};

export const tagsApi = {
  list(): Promise<Tag[]> {
    return invoke("list_tags");
  },
  rename(id: string, name: string): Promise<void> {
    return invoke("rename_tag", { id, name });
  },
  delete(id: string): Promise<void> {
    return invoke("delete_tag", { id });
  },
  /** Replace the tag set of one transaction (names; new ones are created). */
  setForTransaction(transactionId: string, tags: string[]): Promise<void> {
    return invoke("set_transaction_tags", { transactionId, tags });
  },
  addToTransactions(ids: string[], tags: string[]): Promise<number> {
    return invoke("add_tags_to_transactions", { ids, tags });
  },
  removeFromTransactions(ids: string[], tagId: string): Promise<number> {
    return invoke("remove_tag_from_transactions", { ids, tagId });
  },
};

export const transfersApi = {
  /** Link two transactions (any order) as an internal transfer. */
  link(transactionA: string, transactionB: string): Promise<string> {
    return invoke("link_transfer", { transactionA, transactionB });
  },
  /** `id` = link id or either transaction id. */
  unlink(id: string): Promise<number> {
    return invoke("unlink_transfer", { id });
  },
  /** Linked transfers touching the sidebar account (all when Gesamtübersicht). */
  list(): Promise<TransferLink[]> {
    return invoke("list_transfers", { accountId: scope() });
  },
  suggestions(limit?: number): Promise<TransferSuggestion[]> {
    return invoke("suggest_transfers", { limit: limit ?? null });
  },
  /** Per-account flow; independent of the sidebar selection. */
  flows(month?: string | null): Promise<AccountFlow[]> {
    return invoke("account_flows", { month: month ?? null });
  },
};

export const reportsApi = {
  dashboard(month: string): Promise<Dashboard> {
    return invoke("dashboard", { month, accountId: scope() });
  },
  dashboardYear(year: string): Promise<YearDashboard> {
    return invoke("dashboard_year", { year, accountId: scope() });
  },
  monthlyOverview(month: string): Promise<MonthlyOverview> {
    return invoke("monthly_overview", { month, accountId: scope() });
  },
  categoryBreakdown(month: string): Promise<CategoryBreakdownRow[]> {
    return invoke("report_category_breakdown", { month, accountId: scope() });
  },
  topDescriptions(month: string, limit: number): Promise<MerchantRow[]> {
    return invoke("report_top_descriptions", { month, limit, accountId: scope() });
  },
  recurring(limit: number): Promise<RecurringRow[]> {
    return invoke("report_recurring", { limit, accountId: scope() });
  },
  netByMonth(limit: number): Promise<MonthNet[]> {
    return invoke("report_net_by_month", { limit, accountId: scope() });
  },
  savingsTrend(limit: number): Promise<MonthSavings[]> {
    return invoke("report_savings_trend", { limit, accountId: scope() });
  },
  categoryTrend(categoryIds: string[], months: number): Promise<CategoryTrend> {
    return invoke("report_category_trend", { categoryIds, months, accountId: scope() });
  },
  unusualSpending(month: string): Promise<UnusualRow[]> {
    return invoke("report_unusual_spending", { month, accountId: scope() });
  },
  largestExpenses(
    month: string,
    parentId: string | null,
    categoryId: string | null,
    includeInternal: boolean,
    limit: number,
  ): Promise<LargestTx[]> {
    return invoke("report_largest_expenses", {
      month,
      parentId,
      categoryId,
      includeInternal,
      limit,
      accountId: scope(),
    });
  },
  expenseGroups(
    month: string,
    parentId: string | null,
    includeInternal: boolean,
  ): Promise<ExpenseGroupRow[]> {
    return invoke("report_expense_groups", { month, parentId, includeInternal, accountId: scope() });
  },
  categorySpendRanking(
    month: string,
    parentId: string,
  ): Promise<CategorySpend[]> {
    return invoke("report_category_spend_ranking", { month, parentId, accountId: scope() });
  },
};

export const budgetApi = {
  get(month: string): Promise<BudgetView> {
    return invoke("get_budget", { month });
  },
  savePeriod(
    month: string,
    expectedIncome: number,
    plannedSavings: number,
    notes: string | null,
  ): Promise<BudgetView["period"]> {
    return invoke("save_budget_period", {
      month,
      expectedIncome,
      plannedSavings,
      notes,
    });
  },
  setCategoryBudget(
    month: string,
    categoryId: string,
    amount: number,
  ): Promise<void> {
    return invoke("set_category_budget", { month, categoryId, amount });
  },
  copyPreviousMonth(month: string): Promise<number> {
    return invoke("copy_previous_month_budgets", { month });
  },
};

export const planApi = {
  getPlan(month: string): Promise<MonthPlan> {
    return invoke("get_month_plan", { month });
  },
  getCloseReview(month: string): Promise<CloseReview> {
    return invoke("get_close_review", { month });
  },
  saveExpectedIncome(
    month: string,
    expectedIncome: number,
    notes: string | null,
  ): Promise<void> {
    return invoke("save_expected_income", { month, expectedIncome, notes });
  },
  saveCloseNotes(month: string, notes: string | null): Promise<void> {
    return invoke("save_close_notes", { month, notes });
  },
  // Fixed commitments
  createFixed(
    month: string,
    name: string,
    linkedCategoryId: string | null,
    plannedAmount: number,
    dueDay: number | null,
    frequency: string,
    notes: string | null,
  ): Promise<string> {
    return invoke("create_fixed_commitment", {
      month,
      name,
      linkedCategoryId,
      plannedAmount,
      dueDay,
      frequency,
      notes,
    });
  },
  updateFixed(
    id: string,
    name: string,
    linkedCategoryId: string | null,
    plannedAmount: number,
    dueDay: number | null,
    frequency: string,
    isActive: boolean,
    notes: string | null,
  ): Promise<void> {
    return invoke("update_fixed_commitment", {
      id,
      name,
      linkedCategoryId,
      plannedAmount,
      dueDay,
      frequency,
      isActive,
      notes,
    });
  },
  deleteFixed(id: string): Promise<void> {
    return invoke("delete_fixed_commitment", { id });
  },
  copyFixedFromPrevious(month: string): Promise<number> {
    return invoke("copy_fixed_commitments_from_previous", { month });
  },
  // Savings allocations
  createSavings(
    month: string,
    name: string,
    linkedGoalId: string | null,
    linkedCategoryId: string | null,
    plannedAmount: number,
  ): Promise<string> {
    return invoke("create_savings_allocation", {
      month,
      name,
      linkedGoalId,
      linkedCategoryId,
      plannedAmount,
    });
  },
  updateSavings(
    id: string,
    name: string,
    linkedGoalId: string | null,
    linkedCategoryId: string | null,
    plannedAmount: number,
  ): Promise<void> {
    return invoke("update_savings_allocation", {
      id,
      name,
      linkedGoalId,
      linkedCategoryId,
      plannedAmount,
    });
  },
  deleteSavings(id: string): Promise<void> {
    return invoke("delete_savings_allocation", { id });
  },
  // Flexible envelopes
  setItemCategories(kind: "fixed" | "savings" | "payment", itemId: string, categoryIds: string[]): Promise<void> {
    return invoke("set_item_categories", { kind, itemId, categoryIds });
  },
  setEnvelopeScope(envelopeId: string, tags: string[], accountIds: string[]): Promise<void> {
    return invoke("set_envelope_scope", { envelopeId, tags, accountIds });
  },
  envelopeTransactions(month: string, envelopeId: string): Promise<EnvelopeTx[]> {
    return invoke("envelope_transactions", { month, envelopeId });
  },
  createEnvelope(
    month: string,
    name: string,
    plannedAmount: number,
    isBuffer: boolean,
    notes: string | null,
    categoryIds: string[],
  ): Promise<string> {
    return invoke("create_envelope", {
      month,
      name,
      plannedAmount,
      isBuffer,
      notes,
      categoryIds,
    });
  },
  updateEnvelope(
    id: string,
    name: string,
    plannedAmount: number,
    isBuffer: boolean,
    notes: string | null,
    categoryIds: string[],
  ): Promise<void> {
    return invoke("update_envelope", {
      id,
      name,
      plannedAmount,
      isBuffer,
      notes,
      categoryIds,
    });
  },
  deleteEnvelope(id: string): Promise<void> {
    return invoke("delete_envelope", { id });
  },
  copyEnvelopesFromPrevious(month: string): Promise<number> {
    return invoke("copy_envelopes_from_previous", { month });
  },
};

export const paymentsApi = {
  list(): Promise<PlannedPayment[]> {
    return invoke("list_planned_payments");
  },
  create(
    name: string,
    categoryId: string | null,
    plannedAmount: number,
    dueDate: string,
    frequency: string,
    paymentType: string,
    includeInPlanning: boolean,
    notes: string | null,
  ): Promise<string> {
    return invoke("create_planned_payment", {
      name,
      categoryId,
      plannedAmount,
      dueDate,
      frequency,
      paymentType,
      includeInPlanning,
      notes,
    });
  },
  update(
    id: string,
    name: string,
    categoryId: string | null,
    plannedAmount: number,
    dueDate: string,
    frequency: string,
    paymentType: string,
    includeInPlanning: boolean,
    status: string,
    notes: string | null,
  ): Promise<void> {
    return invoke("update_planned_payment", {
      id,
      name,
      categoryId,
      plannedAmount,
      dueDate,
      frequency,
      paymentType,
      includeInPlanning,
      status,
      notes,
    });
  },
  delete(id: string): Promise<void> {
    return invoke("delete_planned_payment", { id });
  },
  setStatus(id: string, status: string): Promise<void> {
    return invoke("set_planned_payment_status", { id, status });
  },
  upcoming(monthsAhead: number | null): Promise<UpcomingSummary> {
    return invoke("get_upcoming_irregular_payments", { monthsAhead });
  },
  matchCandidates(plannedPaymentId: string): Promise<MatchCandidate[]> {
    return invoke("list_payment_match_candidates", { plannedPaymentId });
  },
  confirmMatch(
    plannedPaymentId: string,
    transactionId: string,
    matchSource: string | null,
  ): Promise<void> {
    return invoke("confirm_payment_match", {
      plannedPaymentId,
      transactionId,
      matchSource,
    });
  },
  unmatch(plannedPaymentId: string, transactionId: string): Promise<void> {
    return invoke("unmatch_payment", { plannedPaymentId, transactionId });
  },
};

export const recurringApi = {
  detect(): Promise<number> {
    return invoke("detect_recurring_payments");
  },
  list(): Promise<RecurringPayment[]> {
    return invoke("list_recurring_payments", { accountId: scope() });
  },
  setStatus(id: string, status: string): Promise<void> {
    return invoke("set_recurring_status", { id, status });
  },
  rename(id: string, name: string): Promise<void> {
    return invoke("rename_recurring_payment", { id, name });
  },
  setIncludeInPlanning(id: string, include: boolean): Promise<void> {
    return invoke("set_recurring_include_in_planning", { id, include });
  },
  generateUpcoming(): Promise<number> {
    return invoke("generate_upcoming_payments");
  },
  listUpcoming(until: string | null): Promise<UpcomingPayment[]> {
    return invoke("list_upcoming_payments", { until, accountId: scope() });
  },
  setUpcomingStatus(id: string, status: string): Promise<void> {
    return invoke("set_upcoming_status", { id, status });
  },
};

export const accountsApi = {
  list(): Promise<Account[]> {
    return invoke("list_accounts");
  },
  create(payload: NewAccount): Promise<Account> {
    return invoke("create_account", { payload });
  },
  update(payload: AccountUpdate): Promise<Account> {
    return invoke("update_account", { payload });
  },
  remove(id: string): Promise<void> {
    return invoke("delete_account", { id });
  },
  reorder(ids: string[]): Promise<void> {
    return invoke("reorder_accounts", { ids });
  },
  setNextIncomeDate(month: string, date: string | null): Promise<void> {
    return invoke("set_next_income_date", { month, date });
  },
  safeToSpend(month: string): Promise<SafeToSpend> {
    return invoke("get_safe_to_spend", { month });
  },
};

export const goalsApi = {
  list(): Promise<FinancialGoal[]> {
    return invoke("list_goals");
  },
  create(payload: NewGoal): Promise<FinancialGoal> {
    return invoke("create_goal", { payload });
  },
  update(payload: GoalUpdate): Promise<FinancialGoal> {
    return invoke("update_goal", { payload });
  },
  delete(id: string): Promise<void> {
    return invoke("delete_goal", { id });
  },
};

export const closeApi = {
  get(month: string): Promise<MonthlyCloseSummary> {
    return invoke("get_monthly_close", { month });
  },
  close(month: string): Promise<MonthlyCloseSummary> {
    return invoke("close_month", { month });
  },
  reopen(month: string): Promise<void> {
    return invoke("reopen_month", { month });
  },
  listActions(month: string): Promise<PlanningAction[]> {
    return invoke("list_planning_actions", { month });
  },
  listOpenActions(): Promise<PlanningAction[]> {
    return invoke("list_open_actions");
  },
  createAction(month: string, title: string): Promise<void> {
    return invoke("create_planning_action", { month, title });
  },
  setActionStatus(id: string, status: string): Promise<void> {
    return invoke("set_planning_action_status", { id, status });
  },
};

export interface BackupManifest {
  formatVersion: number;
  appVersion: string;
  schemaVersion: number;
  createdAt: string;
  counts: Record<string, number>;
}

export const backupApi = {
  create: (dest: string) => invoke<BackupManifest>("create_full_backup", { dest }),
  inspect: (src: string) => invoke<BackupManifest>("inspect_full_backup", { src }),
  restore: (src: string) =>
    invoke<{ safetyBackup: string; manifest: BackupManifest }>("restore_full_backup", { src }),
};

export const settingsApi = {
  get(): Promise<AppSettings> {
    return invoke("get_settings");
  },
  set(settings: AppSettings): Promise<void> {
    return invoke("set_settings", { settings });
  },
  dbPath(): Promise<string> {
    return invoke("get_db_path");
  },
  backup(dest: string): Promise<void> {
    return invoke("backup_database", { dest });
  },
  restore(src: string): Promise<void> {
    return invoke("restore_database", { src });
  },
  exportTransactionsCsv(dest: string): Promise<number> {
    return invoke("export_transactions_csv", { dest });
  },
  exportCategoriesJson(dest: string): Promise<void> {
    return invoke("export_categories_json", { dest });
  },
  exportRulesJson(dest: string): Promise<void> {
    return invoke("export_rules_json", { dest });
  },
  importCategoriesJson(path: string): Promise<ImportJsonSummary> {
    return invoke("import_categories_json", { path });
  },
  importRulesJson(path: string): Promise<ImportJsonSummary> {
    return invoke("import_rules_json", { path });
  },
  deleteAllTransactions(): Promise<number> {
    return invoke("delete_all_transactions");
  },
  resetDatabase(): Promise<void> {
    return invoke("reset_database");
  },
};

export const mlApi = {
  status(): Promise<MlStatus> {
    return invoke("ml_status");
  },
  train(): Promise<TrainResult> {
    return invoke("ml_train");
  },
  setEnabled(enabled: boolean): Promise<MlStatus> {
    return invoke("set_ml_enabled", { enabled });
  },
  setThreshold(threshold: number): Promise<MlStatus> {
    return invoke("set_ml_threshold", { threshold });
  },
};
