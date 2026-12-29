mod ai;
mod db;
mod diagnose;
mod logging;
mod ocr;
mod pdf;
mod storage;
mod updater;
mod viewer;

use std::fs;
use std::path::Path;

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
fn list_stakeholders(app: tauri::AppHandle) -> Result<Vec<db::StakeholderProfile>, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    db::list_stakeholders(&conn)
}

#[tauri::command]
fn update_document_metadata(
    app: tauri::AppHandle,
    name: String,
    metadata: db::DocumentMetadataUpdate,
) -> Result<db::DocumentInfo, String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    db::update_metadata(&conn, &path_str, &metadata)
}

#[tauri::command]
async fn reanalyze_all_documents(app: tauri::AppHandle) -> Result<usize, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let conn = db::open(&db::db_path(&app)?)?;
        let ocr_paths = db::failed_ocr_paths(&conn)?;
        let mut re_ocrd = 0usize;
        for path_str in ocr_paths {
            let p = Path::new(&path_str);
            if !p.is_file() {
                continue;
            }
            if let Ok(info) = db::index_file(&conn, p) {
                if info.ocr_status == "erledigt" {
                    re_ocrd += 1;
                }
            }
        }
        let count = db::enqueue_reanalyze_all(&conn)?;
        logging::append(
            &app,
            "INFO",
            &format!(
                "Alle Dokumente zur KI-Analyse neu eingereiht: {count} (davon {re_ocrd} per lokalem OCR nachgelesen)"
            ),
        );
        Ok(count)
    })
    .await
    .map_err(|e| format!("Neu-Analyse abgebrochen: {e}"))?
}

#[tauri::command]
fn get_unsupported_formats(app: tauri::AppHandle) -> Result<Vec<db::UnsupportedFormatInfo>, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    db::list_unsupported_formats(&conn)
}

#[tauri::command]
fn get_unsupported_formats_protocol(app: tauri::AppHandle) -> Result<String, String> {
    diagnose::get_unsupported_formats_protocol(&app)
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
fn get_ai_queue_tasks(app: tauri::AppHandle) -> Result<Vec<db::AiTaskInfo>, String> {
    let conn = db::open(&db::db_path(&app)?)?;
    db::recent_ai_tasks(&conn, 30)
}

fn execute_analyze_task(
    app: &tauri::AppHandle,
    conn: &rusqlite::Connection,
    api_key: &str,
    task: &db::AiTask,
) -> Result<String, String> {
    let path = Path::new(&task.document_path);
    let doc_info = db::get_document_by_path(conn, &task.document_path).ok();
    let file_name = doc_info
        .as_ref()
        .map(|d| d.name.clone())
        .unwrap_or_else(|| {
            path.file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| task.document_path.clone())
        });
    let kind = doc_info
        .as_ref()
        .map(|d| d.kind.clone())
        .unwrap_or_else(|| ocr::kind_of(path).to_string());

    if kind == "bild" && path.is_file() {
        let mime = viewer::mime_type_for_path(path);
        let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
        if file_size > ai::MAX_VISION_IMAGE_BYTES as u64 {
            logging::append(
                app,
                "INFO",
                &format!(
                    "Mistral Vision für '{}' übersprungen ({file_size} Bytes > {} Bytes Limit) – Fallback auf Textanalyse.",
                    file_name,
                    ai::MAX_VISION_IMAGE_BYTES
                ),
            );
            return ai::analyze_document(api_key, &file_name, &kind, &task.payload);
        }
        if !ai::is_vision_supported_mime(mime) {
            logging::append(
                app,
                "INFO",
                &format!(
                    "Mistral Vision für '{}' übersprungen (Format '{mime}' nicht direkt unterstützt) – Fallback auf Textanalyse.",
                    file_name
                ),
            );
            return ai::analyze_document(api_key, &file_name, &kind, &task.payload);
        }
        match fs::read(path) {
            Ok(bytes) => {
                return ai::analyze_image(api_key, &file_name, mime, &bytes, &task.payload);
            }
            Err(e) => {
                logging::append(
                    app,
                    "WARN",
                    &format!(
                        "Bilddatei '{}' für Mistral Vision nicht lesbar ({e}) – Fallback auf Textanalyse.",
                        file_name
                    ),
                );
            }
        }
    }

    let mut effective_text = task.payload.clone();
    if kind == "pdf" && effective_text.trim().is_empty() && path.is_file() {
        // First retry local PDF OCR (embedded text, embedded scan images, or OS PDF renderer)
        let runtime = ocr::resolve_runtime(Some(app));
        let (local_text, local_status) = ocr::extract_text_with_runtime(path, "pdf", &runtime);
        if !local_text.trim().is_empty() {
            let _ = db::update_extracted_text(conn, &task.document_path, &local_text, &local_status);
            effective_text = local_text;
        } else {
            // Layer 4 safety net: Mistral OCR API for scanned PDFs when local OCR returned no text
            let file_size = fs::metadata(path).map(|m| m.len()).unwrap_or(u64::MAX);
            if file_size > 0 && file_size <= ai::MAX_OCR_PDF_BYTES as u64 {
                match fs::read(path) {
                    Ok(pdf_bytes) => match ai::ocr_pdf(api_key, &file_name, &pdf_bytes) {
                        Ok(ocr_md) if !ocr_md.trim().is_empty() => {
                            let _ = db::update_extracted_text(
                                conn,
                                &task.document_path,
                                &ocr_md,
                                "erledigt",
                            );
                            effective_text = ocr_md;
                        }
                        Ok(_) => {}
                        Err(e) => {
                            logging::append(
                                app,
                                "WARN",
                                &format!(
                                    "Mistral PDF-OCR Fallback für '{}' fehlgeschlagen ({e}) – fahre mit Dateinamen-Analyse fort.",
                                    file_name
                                ),
                            );
                        }
                    },
                    Err(e) => {
                        logging::append(
                            app,
                            "WARN",
                            &format!(
                                "PDF '{}' für Mistral OCR nicht lesbar ({e}).",
                                file_name
                            ),
                        );
                    }
                }
            }
        }
    }

    ai::analyze_document(api_key, &file_name, &kind, &effective_text)
}

#[tauri::command]
async fn process_ai_queue(app: tauri::AppHandle) -> Result<String, String> {
    tauri::async_runtime::spawn_blocking(move || {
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
            let doc_name = Path::new(&task.document_path)
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| task.document_path.clone());
            let ai_result = if task.task == "analyze" {
                execute_analyze_task(&app, &conn, &key, &task)
            } else {
                ai::generate(&key, &task.task, &task.payload)
            };
            match ai_result {
                Ok(result) => {
                    match db::finish_success(&conn, task.id, &task.document_path, &task.task, &result)
                    {
                        Ok(()) => done += 1,
                        Err(e) => {
                            logging::append(
                                &app,
                                "ERROR",
                                &format!(
                                    "KI-Ergebnis '{}' für {} konnte nicht gespeichert werden: {e}",
                                    task.task, doc_name
                                ),
                            );
                            let _ = db::finish_failure(&conn, task.id, &e);
                            failed += 1;
                        }
                    }
                }
                Err(e) => {
                    logging::append(
                        &app,
                        "ERROR",
                        &format!("KI-Aufgabe '{}' für {} fehlgeschlagen: {e}", task.task, doc_name),
                    );
                    db::finish_failure(&conn, task.id, &e)?;
                    failed += 1;
                }
            }
        }
        let message = format!("Queue abgearbeitet: {done} erledigt, {failed} fehlgeschlagen.");
        logging::append(&app, "INFO", &message);
        Ok(message)
    })
    .await
    .map_err(|e| format!("KI-Queue Verarbeitung abgebrochen: {e}"))?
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
fn get_diagnostics_protocol(app: tauri::AppHandle) -> Result<String, String> {
    diagnose::get_protocol_text(&app)
}

#[tauri::command]
fn export_document_pdfa(app: tauri::AppHandle, name: String, target: String) -> Result<(), String> {
    let path = storage::document_path(&app, &name)?;
    let path_str = path.to_string_lossy().to_string();
    let conn = db::open(&db::db_path(&app)?)?;
    let text = db::text_by_path_or_name(&conn, &path_str, &name)?;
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
    db::text_by_path_or_name(&conn, &path_str, &name)
}

#[tauri::command]
async fn get_document_preview(
    app: tauri::AppHandle,
    name: String,
) -> Result<viewer::DocumentPreview, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let ablage_dir = storage::ablage_dir(&app)?;
        let path = viewer::resolve_document_path(&ablage_dir, &name)?;
        let path_str = path.to_string_lossy().to_string();
        let conn = db::open(&db::db_path(&app)?)?;
        let extracted_text = db::text_by_path_or_name(&conn, &path_str, &name).unwrap_or_default();
        viewer::load_preview(&ablage_dir, &name, extracted_text)
    })
    .await
    .map_err(|e| format!("Dokumentvorschau abgebrochen: {e}"))?
}

#[tauri::command]
fn open_document_external(app: tauri::AppHandle, name: String) -> Result<(), String> {
    let ablage_dir = storage::ablage_dir(&app)?;
    let opened = viewer::open_document_external_in_dir(&ablage_dir, &name)?;
    logging::append(
        &app,
        "INFO",
        &format!("Extern geöffnet: {}", opened.display()),
    );
    Ok(())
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
        let mut queued_for_ai_ocr = 0usize;
        for path_str in paths {
            let p = std::path::Path::new(&path_str);
            if !p.is_file() {
                continue;
            }
            if let Ok(info) = db::index_file(&conn, p) {
                let text = db::text_of(&conn, &path_str).unwrap_or_default();
                if info.ocr_status == "erledigt" {
                    let _ = db::enqueue_analysis_task(&conn, &path_str, &info.kind, &text);
                    updated += 1;
                } else if info.kind == "pdf" {
                    // Queue PDF for Layer-4 Mistral OCR fallback if local OCR could not extract text
                    let _ = db::enqueue_analysis_task(&conn, &path_str, &info.kind, &text);
                    queued_for_ai_ocr += 1;
                }
            }
        }
        logging::append(
            &app,
            "INFO",
            &format!(
                "OCR-Nachverarbeitung abgeschlossen: {updated} PDF(s)/Bild(er) lokal ausgelesen, {queued_for_ai_ocr} PDF(s) für KI-OCR eingereiht"
            ),
        );
        Ok(updated)
    })
    .await
    .map_err(|e| format!("Nachverarbeitung abgebrochen: {e}"))?
}

#[tauri::command]
async fn reprocess_document_ocr(
    app: tauri::AppHandle,
    name: String,
) -> Result<db::DocumentInfo, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let path = storage::document_path(&app, &name)?;
        if !path.is_file() {
            return Err(format!("Datei '{name}' wurde in der Ablage nicht gefunden."));
        }
        let path_str = path.to_string_lossy().to_string();
        let conn = db::open(&db::db_path(&app)?)?;
        let info = db::index_file(&conn, &path)?;
        let text = db::text_of(&conn, &path_str).unwrap_or_default();
        let _ = db::enqueue_analysis_task(&conn, &path_str, &info.kind, &text);
        logging::append(
            &app,
            "INFO",
            &format!(
                "OCR für '{}' neu ausgeführt (Status: {}, {} Zeichen)",
                info.name, info.ocr_status, info.text_len
            ),
        );
        Ok(info)
    })
    .await
    .map_err(|e| format!("OCR-Nachverarbeitung abgebrochen: {e}"))?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    use tauri::Manager;
    tauri::Builder::default()
        .setup(|app| {
            if let Ok(dir) = app.path().app_data_dir() {
                logging::init_dir(dir.clone());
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
            list_stakeholders,
            update_document_metadata,
            reanalyze_all_documents,
            get_unsupported_formats,
            get_unsupported_formats_protocol,
            get_ai_status,
            get_ai_queue_tasks,
            process_ai_queue,
            run_diagnostics,
            save_diagnostics_report,
            get_diagnostics_protocol,
            export_document_pdfa,
            get_document_text,
            get_document_preview,
            open_document_external,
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
            reprocess_failed_ocr,
            reprocess_document_ocr
        ])
        .run(tauri::generate_context!())
        .expect("error while running Gideon's LokDok");
}
