use serde::Serialize;

mod window;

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
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![app_info, window::window_action])
        .run(tauri::generate_context!())
        .expect("gagal menjalankan HomeGPT");
}
