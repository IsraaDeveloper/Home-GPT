use tauri::Window;

/// Kontrol jendela untuk titlebar kustom (window frameless).
#[tauri::command]
pub fn window_action(window: Window, action: &str) -> Result<(), String> {
    match action {
        "minimize" => window.minimize().map_err(|e| e.to_string()),
        "toggle-maximize" => {
            if window.is_maximized().map_err(|e| e.to_string())? {
                window.unmaximize().map_err(|e| e.to_string())
            } else {
                window.maximize().map_err(|e| e.to_string())
            }
        }
        "close" => window.close().map_err(|e| e.to_string()),
        _ => Err(format!("aksi jendela tidak dikenal: {action}")),
    }
}
