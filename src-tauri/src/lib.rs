mod ai;
mod db;
mod diagnose;
mod logging;
mod ocr;
mod pdf;
mod storage;
mod updater;

use std::fs;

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
    logging::append(&app, "INFO", "KI-Queue Verarbeitung gestartet");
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
    let message = format!("Queue abgearbeitet: {done} erledigt, {failed} fehlgeschlagen.");
    logging::append(&app, "INFO", &message);
    Ok(message)
}

#[tauri::command]
fn run_diagnostics(app: tauri::AppHandle) -> Result<diagnose::DiagnoseReport, String> {
    logging::append(&app, "INFO", "Diagnose gestartet");
    diagnose::run(&app)
}

#[tauri::command]
fn save_diagnostics_report(app: tauri::AppHandle, target: String) -> Result<(), String> {
    diagnose::save_report(&app, &target)
}

#[tauri::command]
fn export_document_pdfa(app: tauri::AppHandle, name: String, target: String) -> Result<(), String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    let text = db::text_of(&conn, &path_str)?;
    if text.trim().is_empty() {
        return Err(
            "Kein Text für den PDF/A-Export vorhanden (OCR bzw. Textextraktion fehlt).".to_string(),
        );
    }
    let bytes = pdf::export_text_pdfa(&name, &text)?;
    fs::write(&target, bytes).map_err(|e| e.to_string())?;
    logging::append(&app, "INFO", &format!("PDF/A-Export: {name} -> {target}"));
    Ok(())
}

#[tauri::command]
fn get_document_text(app: tauri::AppHandle, name: String) -> Result<String, String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    db::text_of(&conn, &path_str)
}

#[tauri::command]
fn update_document_tags(
    app: tauri::AppHandle,
    name: String,
    tags: String,
) -> Result<db::DocumentInfo, String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    db::update_tags(&conn, &path_str, &tags)
}

#[tauri::command]
fn remove_document_from_index(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    db::delete_by_path(&conn, &path_str)?;
    logging::append(&app, "INFO", &format!("Aus Index entfernt: {name}"));
    Ok(())
}

#[tauri::command]
fn retry_failed_ai_tasks(app: tauri::AppHandle) -> Result<usize, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    let count = db::retry_failed_tasks(&conn)?;
    logging::append(
        &app,
        "INFO",
        &format!("Fehlgeschlagene KI-Aufgaben erneut eingereiht: {count}"),
    );
    Ok(count)
}

#[tauri::command]
fn sync_ablage_dir(app: tauri::AppHandle) -> Result<storage::SyncResult, String> {
    storage::sync_ablage_dir(&app)
}

#[tauri::command]
fn get_app_version() -> String {
    updater::CURRENT_VERSION.to_string()
}

#[tauri::command]
fn get_auto_check_updates(app: tauri::AppHandle) -> Result<bool, String> {
    storage::get_auto_check_updates(&app)
}

#[tauri::command]
fn set_auto_check_updates(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    storage::set_auto_check_updates(&app, enabled)
}

#[tauri::command]
async fn check_for_update() -> Result<updater::UpdateInfo, String> {
    tauri::async_runtime::spawn_blocking(updater::check_for_update)
        .await
        .map_err(|e| format!("Update-Prüfung abgebrochen: {e}"))?
}

#[tauri::command]
async fn download_and_install_update(
    app: tauri::AppHandle,
    url: String,
    file_name: String,
) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
        updater::download_and_install(&app, &url, &file_name)
    })
    .await
    .map_err(|e| format!("Update-Download abgebrochen: {e}"))?
}

#[tauri::command]
fn open_release_page(url: String) -> Result<(), String> {
    updater::open_release_page(&url)
}

#[tauri::command]
async fn get_ocr_status(app: tauri::AppHandle) -> Result<ocr::OcrStatus, String> {
    tauri::async_runtime::spawn_blocking(move || ocr::get_status(Some(&app)))
        .await
        .map_err(|e| format!("OCR-Statusprüfung abgebrochen: {e}"))
}

#[tauri::command]
async fn setup_tesseract_ocr(app: tauri::AppHandle) -> Result<ocr::OcrStatus, String> {
    tauri::async_runtime::spawn_blocking(move || ocr::setup_tesseract(&app))
        .await
        .map_err(|e| format!("OCR-Einrichtung abgebrochen: {e}"))?
}

#[tauri::command]
fn get_auto_install_ocr(app: tauri::AppHandle) -> Result<bool, String> {
    storage::get_auto_install_ocr(&app)
}

#[tauri::command]
fn set_auto_install_ocr(app: tauri::AppHandle, enabled: bool) -> Result<(), String> {
    storage::set_auto_install_ocr(&app, enabled)
}

#[tauri::command]
async fn reprocess_failed_ocr(app: tauri::AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&db::db_path(&app)?)?;
        let paths = db::failed_ocr_paths(&conn)?;
        let mut updated = 0usize;
        for path_str in paths {
            let p = std::path::Path::new(&path_str);
            if !p.is_file() {
                continue;
            }
            if let Ok(info) = db::index_file(&conn, p) {
                if info.ocr_status == "erledigt" {
                    if let Ok(text) = db::text_of(&conn, &path_str) {
                        let _ = db::enqueue_ai_tasks(&conn, &path_str, &text);
                    }
                    updated += 1;
                }
            }
        }
        logging::append(
            &app,
            "INFO",
            &format!("Fehlgeschlagene OCR-Bilder nachverarbeitet: {updated}"),
        );
        Ok(updated)
    })
    .await
    .map_err(|e| format!("Nachverarbeitung abgebrochen: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::Manager;
    tauri::Builder::default()
        .setup(|app| {
            if let Ok(dir) = app.path().app_data_dir() {
                ocr::init_managed_root(dir);
            }
            Ok(())
        })
        .plugin(tauri_plugin_dialog::init())
        .invoke_handler(tauri::generate_handler![
            set_ablage_dir,
            get_ablage_dir,
            set_mistral_api_key,
            import_file,
            list_documents,
            search_documents,
            get_ai_status,
            process_ai_queue,
            run_diagnostics,
            save_diagnostics_report,
            export_document_pdfa,
            get_document_text,
            update_document_tags,
            remove_document_from_index,
            retry_failed_ai_tasks,
            sync_ablage_dir,
            get_app_version,
            get_auto_check_updates,
            set_auto_check_updates,
            check_for_update,
            download_and_install_update,
            open_release_page,
            get_ocr_status,
            setup_tesseract_ocr,
            get_auto_install_ocr,
            set_auto_install_ocr,
            reprocess_failed_ocr
        ])
        .run(tauri::generate_context!())
        .expect("error while running Gideon's LokDok");
}
