use std::sync::Mutex;

use serde::Serialize;

mod chat;
mod commands;
mod data;
mod db;
mod error;
mod memory;
mod providers;
mod tools;
mod vault;
mod window;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_stream;
#[cfg(test)]
mod tests_tools;
#[cfg(test)]
mod tests_compact;

use chat::commands::{Approvals, Processes};
use chat::runner::ChatRuntime;
use commands::HttpState;
use db::Db;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppInfo {
    name: String,
    version: String,
    platform: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        name: "HomeGPT".into(),
        version: env!("CARGO_PKG_VERSION").into(),
        platform: std::env::consts::OS,
    }
}

pub fn run() {
    let db_path = db::default_db_path();
    if let Some(parent) = db_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let db = Db::open(&db_path).unwrap_or_else(|e| panic!("gagal membuka database {}: {e}", db_path.display()));
    db.with(|conn| db::migrate(conn))
        .unwrap_or_else(|e| panic!("gagal migrasi database: {e}"));

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(db)
        .manage(HttpState(Mutex::new(None)))
        .manage(ChatRuntime::default())
        .manage(Approvals::default())
        .manage(Processes::default())
        .invoke_handler(tauri::generate_handler![
            app_info,
            window::window_action,
            commands::providers_list,
            commands::providers_save,
            commands::providers_delete,
            commands::providers_test,
            commands::providers_list_models,
            commands::providers_status,
            commands::models_set_default,
            commands::default_work_dir,
            commands::settings_get,
            commands::settings_set,
            chat::commands::sessions_list,
            chat::commands::session_create,
            chat::commands::session_rename,
            chat::commands::session_delete,
            chat::commands::session_set_model,
            chat::commands::session_set_work_dir,
            chat::commands::session_todos,
            chat::commands::messages_list,
            chat::commands::message_feedback,
            chat::commands::chat_send,
            chat::commands::chat_stop,
            chat::commands::chat_edit_user,
            chat::commands::context_get,
            chat::commands::compact_run,
            chat::commands::tool_approve,
            chat::commands::activity_list,
            chat::commands::activity_clear,
            chat::commands::activity_tools,
            memory::commands::memories_list,
            memory::commands::memory_save,
            memory::commands::memory_delete,
            memory::commands::memory_pin,
            memory::commands::memory_search,
            memory::commands::profile_get,
            memory::commands::profile_set,
            memory::commands::profile_versions,
            memory::commands::profile_rollback,
            chat::commands::feedback_evaluate,
            data::data_export,
            data::data_export_file,
            data::data_import,
            data::data_import_file,
            data::data_reset,
        ])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan HomeGPT");
}
