mod ai;
mod db;
mod ocr;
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
fn set_mistral_api_key(app: tauri::AppHandle, key: String) -> Result<(), String> {
    storage::set_mistral_api_key(&app, &key)
}

#[tauri::command]
fn import_file(app: tauri::AppHandle, source: String) -> Result<db::DocumentInfo, String> {
    storage::import_file(&app, &source)
}

#[tauri::command]
fn list_documents(app: tauri::AppHandle) -> Result<Vec<db::DocumentInfo>, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    db::list(&conn)
}

#[tauri::command]
fn search_documents(app: tauri::AppHandle, query: String) -> Result<Vec<db::DocumentInfo>, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    db::search(&conn, &query)
}

#[tauri::command]
fn get_ai_status(app: tauri::AppHandle) -> Result<db::AiStatus, String> {
    let key = storage::get_mistral_api_key(&app)?;
    let conn = db::open(&db::db_path(&app)?)?;
    let counts = db::queue_counts(&conn)?;
    Ok(db::AiStatus {
        has_key: key.map(|k| !k.is_empty()).unwrap_or(false),
        pending: counts.pending,
        done: counts.done,
        failed: counts.failed,
    })
}

#[tauri::command]
fn process_ai_queue(app: tauri::AppHandle) -> Result<String, String> {
    let key = storage::get_mistral_api_key(&app)?.filter(|k| !k.is_empty());
    let conn = db::open(&db::db_path(&app)?)?;
    let Some(key) = key else {
        return Ok("Kein Mistral-API-Schlüssel hinterlegt.".to_string());
    };
    let tasks = db::pending_tasks(&conn)?;
    if tasks.is_empty() {
        return Ok("Keine ausstehenden KI-Aufgaben.".to_string());
    }
    let mut done = 0;
    let mut failed = 0;
    for task in tasks {
        db::mark_running(&conn, task.id)?;
        match ai::generate(&key, &task.task, &task.payload) {
            Ok(result) => {
                db::finish_success(&conn, task.id, &task.document_path, &task.task, &result)?;
                done += 1;
            }
            Err(e) => {
                db::finish_failure(&conn, task.id, &e)?;
                failed += 1;
            }
        }
    }
    Ok(format!(
        "Queue abgearbeitet: {done} erledigt, {failed} fehlgeschlagen."
    ))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            set_ablage_dir,
            get_ablage_dir,
            set_mistral_api_key,
            import_file,
            list_documents,
            search_documents,
            get_ai_status,
            process_ai_queue
        ])
        .run(tauri::generate_context!())
        .expect("error while running Gideon's LokDok");
}
