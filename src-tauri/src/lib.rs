mod storage;

#[tauri::command]
fn set_ablage_dir(app: tauri::AppHandle, dir: String) -> Result<(), String> {
    storage::set_ablage_dir(&app, &dir)
}

#[tauri::command]
fn get_ablage_dir(app: tauri::AppHandle) -> Result<String, String> {
    storage::get_ablage_dir(&app)
}

#[tauri::command]
fn import_file(app: tauri::AppHandle, source: String) -> Result<storage::DocumentInfo, String> {
    storage::import_file(&app, &source)
}

#[tauri::command]
fn list_documents(app: tauri::AppHandle) -> Result<Vec<storage::DocumentInfo>, String> {
    storage::list_documents(&app)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            set_ablage_dir,
            get_ablage_dir,
            import_file,
            list_documents
        ])
        .run(tauri::generate_context!())
        .expect("error while running Gideon's LokDok");
}
