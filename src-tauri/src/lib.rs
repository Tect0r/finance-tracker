mod accounts;
mod budget;
mod categories;
mod categorization;
mod close;
mod corrections;
mod db;
mod migrations;
mod goals;
mod import;
mod ml;
mod models;
mod paypal;
mod payments;
mod plan;
mod recurring;
mod reports;
mod scope;
mod rules;
mod settings;
mod fullbackup;
mod multicat;
mod tags;
mod transactions;
mod transfers;

use rusqlite::Connection;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::Manager;

/// Shared application state. Holds the single SQLite connection behind a Mutex,
/// the path to the database file (for backup / display), and the cached local
/// ML model (None until trained). Lock order is always `db` before `ml`.
pub struct AppState {
    pub db: Mutex<Connection>,
    pub db_path: PathBuf,
    pub ml: Mutex<Option<ml::MlModel>>,
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            // Store the database in the OS app-data directory so it persists
            // across runs and stays local to the user's machine.
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("failed to resolve app data dir");
            std::fs::create_dir_all(&data_dir)?;
            let db_path = data_dir.join("finance.db");

            let conn = db::init_db(&db_path).expect("failed to initialize database");
            let cached_model = ml::load_cached_model(&db_path);
            app.manage(AppState {
                db: Mutex::new(conn),
                db_path,
                ml: Mutex::new(cached_model),
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            categories::list_categories,
            categories::create_category,
            categories::update_category,
            categories::set_category_active,
            categories::delete_category,
            rules::list_rules,
            rules::create_rule,
            rules::update_rule,
            rules::set_rule_active,
            rules::delete_rule,
            import::preview_csv,
            import::import_transactions,
            import::list_import_batches,
            import::move_transactions_to_account,
            import::move_import_batch_to_account,
            paypal::preview_paypal_csv,
            paypal::import_paypal_csv,
            paypal::confirm_paypal_match,
            paypal::ignore_paypal_match,
            paypal::set_paypal_match,
            paypal::list_manual_bank_candidates,
            paypal::list_paypal_matches,
            paypal::delete_all_paypal_data,
            categorization::apply_rules_to_uncategorized,
            categorization::apply_rules_to_all,
            categorization::reapply_rules_to_review,
            transactions::list_transactions,
            transactions::list_transaction_months,
            transactions::check_already_learned,
            transactions::create_transaction,
            transactions::update_transaction,
            transactions::bulk_set_category,
            transactions::delete_transactions,
            fullbackup::create_full_backup,
            fullbackup::inspect_full_backup,
            fullbackup::restore_full_backup,
            tags::list_tags,
            tags::rename_tag,
            tags::delete_tag,
            tags::set_transaction_tags,
            tags::add_tags_to_transactions,
            tags::remove_tag_from_transactions,
            tags::set_envelope_scope,
            multicat::set_item_categories,
            transfers::link_transfer,
            transfers::unlink_transfer,
            transfers::list_transfers,
            transfers::suggest_transfers,
            transfers::account_flows,
            reports::monthly_overview,
            reports::dashboard,
            reports::dashboard_year,
            reports::report_category_breakdown,
            reports::report_top_descriptions,
            reports::report_recurring,
            reports::report_net_by_month,
            reports::report_savings_trend,
            reports::report_category_trend,
            reports::report_unusual_spending,
            reports::report_largest_expenses,
            reports::report_expense_groups,
            reports::report_category_spend_ranking,
            budget::get_budget,
            budget::save_budget_period,
            budget::set_category_budget,
            budget::copy_previous_month_budgets,
            plan::get_month_plan,
            plan::envelope_transactions,
            plan::get_close_review,
            plan::save_expected_income,
            plan::save_close_notes,
            plan::create_fixed_commitment,
            plan::update_fixed_commitment,
            plan::delete_fixed_commitment,
            plan::copy_fixed_commitments_from_previous,
            plan::create_savings_allocation,
            plan::update_savings_allocation,
            plan::delete_savings_allocation,
            plan::create_envelope,
            plan::update_envelope,
            plan::delete_envelope,
            plan::copy_envelopes_from_previous,
            payments::list_planned_payments,
            payments::create_planned_payment,
            payments::update_planned_payment,
            payments::delete_planned_payment,
            payments::set_planned_payment_status,
            payments::get_upcoming_irregular_payments,
            payments::list_payment_match_candidates,
            payments::confirm_payment_match,
            payments::unmatch_payment,
            recurring::detect_recurring_payments,
            recurring::list_recurring_payments,
            recurring::set_recurring_status,
            recurring::rename_recurring_payment,
            recurring::set_recurring_include_in_planning,
            recurring::generate_upcoming_payments,
            recurring::list_upcoming_payments,
            recurring::set_upcoming_status,
            accounts::list_accounts,
            accounts::create_account,
            accounts::update_account,
            accounts::delete_account,
            accounts::reorder_accounts,
            accounts::set_next_income_date,
            accounts::get_safe_to_spend,
            goals::list_goals,
            goals::create_goal,
            goals::update_goal,
            goals::delete_goal,
            close::get_monthly_close,
            close::close_month,
            close::reopen_month,
            close::list_planning_actions,
            close::list_open_actions,
            close::create_planning_action,
            close::set_planning_action_status,
            settings::get_settings,
            settings::set_settings,
            settings::get_db_path,
            settings::backup_database,
            settings::restore_database,
            settings::export_transactions_csv,
            settings::export_categories_json,
            settings::export_rules_json,
            settings::import_categories_json,
            settings::import_rules_json,
            settings::delete_all_transactions,
            settings::reset_database,
            ml::ml_status,
            ml::ml_train,
            ml::set_ml_enabled,
            ml::set_ml_threshold,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
