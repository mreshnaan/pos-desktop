pub mod auth;
pub mod branding;
mod commands;
mod config;
mod db;
mod models;
mod pagination;

use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let handle = app.handle().clone();
            tauri::async_runtime::block_on(async move {
                let local_pool = db::init_local_pool(&handle)
                    .await
                    .expect("failed to initialize local sqlite database");
                handle.manage(local_pool.clone());

                let database_url = config::load_config()
                    .database_url
                    .or(db::do_get_remote_database_url(&local_pool).await.unwrap_or(None));

                let remote_pool = match database_url {
                    Some(url) => db::init_remote_pool(&url).await.ok(),
                    None => None,
                };
                handle.manage(db::RemotePool(std::sync::Mutex::new(remote_pool)));

                handle.manage(auth::SessionState(std::sync::Mutex::new(None)));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            auth::login,
            auth::remember_user,
            auth::get_remembered_user,
            auth::get_current_session,
            auth::forget_user,
            commands::backup::backup_now,
            commands::backup::list_backups,
            commands::backup::restore_backup,
            commands::backup::get_backup_dir,
            commands::backup::get_pending_sync_count,
            commands::categories::list_categories,
            commands::categories::create_category,
            commands::categories::update_category,
            commands::categories::deactivate_category,
            commands::products::list_products,
            commands::products::search_products_by_name,
            commands::products::get_product_by_sku,
            commands::products::get_product,
            commands::products::create_product,
            commands::products::update_product,
            commands::products::deactivate_product,
            commands::products::adjust_stock,
            commands::products::get_total_stock_value,
            commands::customers::list_customers,
            commands::customers::search_customers_by_name,
            commands::customers::list_customers_with_dues,
            commands::customers::get_total_dues,
            commands::customers::get_customer,
            commands::customers::list_ledger_for_customer,
            commands::customers::create_customer,
            commands::customers::update_customer,
            commands::customers::deactivate_customer,
            commands::customers::receive_payment,
            commands::sales::list_sales,
            commands::sales::search_sales_by_invoice_no,
            commands::sales::get_sale,
            commands::sales::commit_sale,
            commands::devices::claim_device_code,
            commands::files::save_bytes_to_downloads,
            commands::reports::get_summary_range,
            commands::sales::get_my_sales_total,
            commands::quotations::list_quotations,
            commands::quotations::search_quotations_by_quote_no,
            commands::quotations::get_quotation,
            commands::quotations::create_quotation,
            commands::quotations::convert_quotation_to_sale,
            commands::suppliers::list_suppliers,
            commands::suppliers::search_suppliers_by_name,
            commands::suppliers::get_supplier,
            commands::suppliers::create_supplier,
            commands::suppliers::update_supplier,
            commands::suppliers::deactivate_supplier,
            commands::purchases::list_purchases,
            commands::purchases::get_purchase,
            commands::purchases::record_purchase,
            commands::users::list_users,
            commands::users::create_user,
            commands::users::update_user,
            commands::settings::get_business_settings,
            commands::settings::save_business_settings,
            commands::settings::get_invoicing_settings,
            commands::settings::save_invoicing_settings,
            commands::remote_config::save_remote_database_url,
            commands::remote_config::get_remote_connection_status,
            commands::remote_config::has_any_local_users,
            commands::sync::drain_and_push,
            commands::sync::pull_and_apply,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
