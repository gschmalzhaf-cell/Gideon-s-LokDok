use rusqlite::Connection;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{ai, db, logging};

const RECENT_AI_TASK_LIMIT: usize = 30;
const RECENT_LOG_LINES: usize = 80;

#[derive(Debug, Serialize)]
pub struct CheckEntry {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct DiagnoseReport {
    pub timestamp: String,
    pub app_version: String,
    pub os: String,
    pub ai_model: String,
    pub checks: Vec<CheckEntry>,
    pub ai_queue_tasks: Vec<db::AiTaskInfo>,
    pub recent_logs: Vec<String>,
    pub unsupported_formats: Vec<db::UnsupportedFormatInfo>,
}

fn timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

fn os_label() -> String {
    format!("{} ({})", std::env::consts::OS, std::env::consts::ARCH)
}

fn format_extension_label(ext: &str) -> String {
    let trimmed = ext.trim();
    if trimmed.is_empty() {
        "(ohne Endung)".to_string()
    } else if trimmed.starts_with('.') || trimmed.starts_with('(') {
        trimmed.to_string()
    } else {
        format!(".{}", trimmed.to_ascii_lowercase())
    }
}

pub fn check_writable_dir(dir: &Path) -> CheckEntry {
    let test_file = dir.join(".lokdok-schreibtest.tmp");
    let result = fs::write(&test_file, b"test").and_then(|_| fs::remove_file(&test_file));
    match result {
        Ok(()) => CheckEntry {
            name: "Ablageordner schreibbar".to_string(),
            ok: true,
            detail: dir.display().to_string(),
        },
        Err(e) => CheckEntry {
            name: "Ablageordner schreibbar".to_string(),
            ok: false,
            detail: format!("{}: {e}", dir.display()),
        },
    }
}

pub fn check_database(db_file: &Path) -> (CheckEntry, Option<Connection>) {
    match db::open(db_file) {
        Ok(conn) => {
            let count = conn
                .query_row("SELECT COUNT(*) FROM documents", [], |r| r.get::<_, i64>(0))
                .unwrap_or(-1);
            (
                CheckEntry {
                    name: "Datenbank".to_string(),
                    ok: count >= 0,
                    detail: format!("{count} Dokumente, Datei: {}", db_file.display()),
                },
                Some(conn),
            )
        }
        Err(e) => (
            CheckEntry {
                name: "Datenbank".to_string(),
                ok: false,
                detail: e,
            },
            None,
        ),
    }
}

pub fn check_index_consistency(conn: &Connection) -> CheckEntry {
    let docs: i64 = conn
        .query_row("SELECT COUNT(*) FROM documents", [], |r| r.get(0))
        .unwrap_or(-1);
    let fts: i64 = conn
        .query_row("SELECT COUNT(*) FROM documents_fts", [], |r| r.get(0))
        .unwrap_or(-1);
    CheckEntry {
        name: "Volltextindex konsistent".to_string(),
        ok: docs == fts && docs >= 0,
        detail: format!("{docs} Dokumente, {fts} Indexeinträge"),
    }
}

pub fn check_tesseract_status(app: Option<&tauri::AppHandle>) -> CheckEntry {
    let status = crate::ocr::get_status(app);
    if status.available {
        let origin = if status.source == "lokdok" {
            "LokDok-integriert"
        } else {
            "System"
        };
        CheckEntry {
            name: "OCR (Tesseract)".to_string(),
            ok: true,
            detail: format!("{} ({origin}, deu+eng)", status.version),
        }
    } else if status.binary_found {
        CheckEntry {
            name: "OCR (Tesseract)".to_string(),
            ok: false,
            detail: format!(
                "{} gefunden, aber Sprachpakete fehlen: {}",
                status.version,
                status.missing_languages.join(", ")
            ),
        }
    } else {
        CheckEntry {
            name: "OCR (Tesseract)".to_string(),
            ok: false,
            detail: "Tesseract OCR noch nicht eingerichtet".to_string(),
        }
    }
}

pub fn check_file_formats(entries: &[db::UnsupportedFormatInfo]) -> CheckEntry {
    if entries.is_empty() {
        CheckEntry {
            name: "Dateiformate".to_string(),
            ok: true,
            detail: "Alle importierten Dateiformate werden unterstützt".to_string(),
        }
    } else {
        let exts: Vec<String> = entries
            .iter()
            .map(|e| format_extension_label(&e.extension))
            .collect();
        CheckEntry {
            name: "Dateiformate".to_string(),
            ok: false,
            detail: format!(
                "{} unbekannte(s) Dateiformat(e) erkannt: {}",
                entries.len(),
                exts.join(", ")
            ),
        }
    }
}

pub fn run_checks(
    app: Option<&tauri::AppHandle>,
    ablage_dir: &str,
    db_file: &Path,
    has_key: bool,
    pending: usize,
    failed: usize,
) -> DiagnoseReport {
    let mut checks = Vec::new();
    if ablage_dir.is_empty() {
        checks.push(CheckEntry {
            name: "Ablageordner schreibbar".to_string(),
            ok: false,
            detail: "Kein Ablageordner gewählt.".to_string(),
        });
    } else {
        checks.push(check_writable_dir(Path::new(ablage_dir)));
    }
    let (db_check, conn) = check_database(db_file);
    checks.push(db_check);
    let (ai_queue_tasks, unsupported_formats) = if let Some(conn) = conn {
        checks.push(check_index_consistency(&conn));
        let tasks = db::recent_ai_tasks(&conn, RECENT_AI_TASK_LIMIT).unwrap_or_default();
        let formats = db::list_unsupported_formats(&conn).unwrap_or_default();
        (tasks, formats)
    } else {
        (Vec::new(), Vec::new())
    };
    checks.push(CheckEntry {
        name: "Mistral API-Schlüssel".to_string(),
        ok: has_key,
        detail: if has_key {
            format!("hinterlegt (Modell: {})", ai::MODEL)
        } else {
            format!("nicht hinterlegt (Modell: {})", ai::MODEL)
        },
    });
    let latest_ai_error = ai_queue_tasks
        .iter()
        .filter(|t| t.status != "erledigt")
        .find_map(|t| t.error.as_deref())
        .map(|s| s.trim())
        .filter(|s| !s.is_empty());
    let queue_detail = if let Some(err) = latest_ai_error {
        format!("{pending} ausstehend, {failed} fehlgeschlagen – Letzter Fehler: {err}")
    } else {
        format!("{pending} ausstehend, {failed} fehlgeschlagen")
    };
    checks.push(CheckEntry {
        name: "KI-Queue".to_string(),
        ok: failed == 0 && latest_ai_error.is_none(),
        detail: queue_detail,
    });
    checks.push(check_tesseract_status(app));
    checks.push(check_file_formats(&unsupported_formats));

    let recent_logs = app
        .map(|handle| logging::read_recent(handle, RECENT_LOG_LINES))
        .unwrap_or_default();

    DiagnoseReport {
        timestamp: timestamp(),
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        os: os_label(),
        ai_model: ai::MODEL.to_string(),
        checks,
        ai_queue_tasks,
        recent_logs,
        unsupported_formats,
    }
}

pub fn run(app: &tauri::AppHandle) -> Result<DiagnoseReport, String> {
    let ablage = crate::storage::get_ablage_dir(app)?;
    let db_file = db::db_path(app)?;
    let key = crate::storage::get_mistral_api_key(app)?;
    let conn = db::open(&db_file)?;
    let counts = db::queue_counts(&conn)?;
    Ok(run_checks(
        Some(app),
        &ablage,
        &db_file,
        key.map(|k| !k.is_empty()).unwrap_or(false),
        counts.pending,
        counts.failed,
    ))
}

fn append_unsupported_format_lines(lines: &mut Vec<String>, entries: &[db::UnsupportedFormatInfo]) {
    if entries.is_empty() {
        lines.push("(Keine unbekannten Dateiformate erfasst)".to_string());
    } else {
        for entry in entries {
            let ext_label = format_extension_label(&entry.extension);
            let magic = if entry.magic_hex.trim().is_empty() {
                "(leer)"
            } else {
                entry.magic_hex.trim()
            };
            let mime = if entry.guessed_mime.trim().is_empty() {
                "unbekannt"
            } else {
                entry.guessed_mime.trim()
            };
            lines.push(format!(
                "- Endung: {ext_label} | Anzahl: {} | Beispieldatei: {} | Größe: {} Bytes | Vermuteter Typ: {mime} | Magic-Header (Hex): {magic}",
                entry.count, entry.sample_file_name, entry.size
            ));
        }
    }
}

pub fn format_unsupported_formats_protocol(
    entries: &[db::UnsupportedFormatInfo],
    app_version: &str,
    os: &str,
) -> String {
    let mut lines = Vec::new();
    lines.push("=== Gideon's LokDok – Format-Protokoll (Unbekannte Dateiformate) ===".to_string());
    lines.push(format!("App-Version: {app_version}"));
    lines.push(format!("Betriebssystem: {os}"));
    lines.push(format!("Erfasste unbekannte Formate: {}", entries.len()));
    lines.push(
        "Hinweis: Enthält ausschließlich technische Datei-Metadaten (keine Dokumentinhalte, IBANs oder API-Schlüssel)."
            .to_string(),
    );
    lines.push(String::new());
    append_unsupported_format_lines(&mut lines, entries);
    logging::redact_secrets(&lines.join("\n"))
}

pub fn get_unsupported_formats_protocol(app: &tauri::AppHandle) -> Result<String, String> {
    let db_file = db::db_path(app)?;
    let conn = db::open(&db_file)?;
    let entries = db::list_unsupported_formats(&conn)?;
    Ok(format_unsupported_formats_protocol(
        &entries,
        env!("CARGO_PKG_VERSION"),
        &os_label(),
    ))
}

pub fn format_protocol_text(report: &DiagnoseReport) -> String {
    let mut lines = Vec::new();
    lines.push("=== Gideon's LokDok – Diagnoseprotokoll ===".to_string());
    lines.push(format!("Zeitstempel (Unix UTC): {}", report.timestamp));
    lines.push(format!("App-Version: {}", report.app_version));
    lines.push(format!("Betriebssystem: {}", report.os));
    lines.push(format!("KI-Modell: {}", report.ai_model));
    lines.push(String::new());

    lines.push("--- Systemprüfungen ---".to_string());
    for check in &report.checks {
        let marker = if check.ok { "OK" } else { "FEHLER" };
        lines.push(format!("[{marker}] {}: {}", check.name, check.detail));
    }
    lines.push(String::new());

    lines.push("=== Unbekannte Dateiformate (Format-Protokoll) ===".to_string());
    append_unsupported_format_lines(&mut lines, &report.unsupported_formats);
    lines.push(String::new());

    lines.push("--- KI-Warteschlange (letzte Aufgaben) ---".to_string());
    if report.ai_queue_tasks.is_empty() {
        lines.push("(Keine KI-Aufgaben vorhanden)".to_string());
    } else {
        for task in &report.ai_queue_tasks {
            lines.push(format!(
                "- #{} | {} | {} | {} (Versuche: {})",
                task.id, task.document_name, task.task, task.status, task.retries
            ));
            if let Some(err) = task.error.as_deref().filter(|s| !s.trim().is_empty()) {
                lines.push(format!("  Fehler: {err}"));
            }
        }
    }
    lines.push(String::new());

    lines.push("--- Anwendungsprotokoll (letzte Einträge) ---".to_string());
    if report.recent_logs.is_empty() {
        lines.push("(Keine Protokolleinträge vorhanden)".to_string());
    } else {
        for entry in &report.recent_logs {
            lines.push(entry.clone());
        }
    }

    logging::redact_secrets(&lines.join("\n"))
}

pub fn get_protocol_text(app: &tauri::AppHandle) -> Result<String, String> {
    let report = run(app)?;
    Ok(format_protocol_text(&report))
}

pub fn save_report(app: &tauri::AppHandle, target: &str) -> Result<(), String> {
    let report = run(app)?;
    let content = if target.to_ascii_lowercase().ends_with(".txt") {
        format_protocol_text(&report)
    } else {
        serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?
    };
    fs::write(target, content).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn database_and_index_checks() {
        let dir = std::env::temp_dir().join(format!("lokdok-diag-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("test.db");
        let conn = db::open(&db_file).unwrap();
        let doc = dir.join("a.txt");
        fs::write(&doc, "Test").unwrap();
        db::index_file(&conn, &doc).unwrap();

        let (check, conn) = check_database(&db_file);
        assert!(check.ok);
        let conn = conn.unwrap();
        assert!(check_index_consistency(&conn).ok);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_dir_fails() {
        let check = check_writable_dir(Path::new("/pfad/gibt/es/nicht"));
        assert!(!check.ok);
    }

    #[test]
    fn enriched_report_and_protocol_text_include_errors_formats_and_redact_secrets() {
        let dir =
            std::env::temp_dir().join(format!("lokdok-diag-proto-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let db_file = dir.join("test.db");
        let conn = db::open(&db_file).unwrap();
        let doc = dir.join("rechnung.txt");
        fs::write(&doc, "Rechnung 123 Euro").unwrap();
        db::index_file(&conn, &doc).unwrap();
        let path_str = doc.to_string_lossy().to_string();
        db::enqueue_ai_tasks(&conn, &path_str, "Rechnung 123 Euro").unwrap();
        let pending = db::pending_tasks(&conn).unwrap();
        db::finish_failure(
            &conn,
            pending[0].id,
            "Mistral API Fehler 401 Unauthorized (API-Schlüssel ungültig)",
        )
        .unwrap();

        // Initially no unsupported formats -> Dateiformate check is OK
        let report_clean = run_checks(
            None,
            &dir.to_string_lossy(),
            &db_file,
            true,
            2,
            0,
        );
        let fmt_ok = report_clean
            .checks
            .iter()
            .find(|c| c.name == "Dateiformate")
            .unwrap();
        assert!(fmt_ok.ok);
        assert!(report_clean.unsupported_formats.is_empty());

        // Record an unsupported format (.docx)
        db::record_unsupported_format(
            &conn,
            "docx",
            "Vertrag_Entwurf.docx",
            48120,
            "50 4B 03 04 14 00 06 00",
            "application/zip (Office/OOXML)",
        )
        .unwrap();

        let mut report = run_checks(
            None,
            &dir.to_string_lossy(),
            &db_file,
            true,
            2,
            0,
        );
        report.recent_logs.push(
            "[1700000000] [ERROR] Header Bearer supersecret_key_xyz".to_string(),
        );

        assert_eq!(report.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(report.ai_model, ai::MODEL);
        assert!(!report.os.is_empty());
        assert_eq!(report.ai_queue_tasks.len(), 2);
        assert_eq!(report.unsupported_formats.len(), 1);

        let queue_check = report.checks.iter().find(|c| c.name == "KI-Queue").unwrap();
        assert!(!queue_check.ok);
        assert!(queue_check.detail.contains("401"));

        let fmt_check = report
            .checks
            .iter()
            .find(|c| c.name == "Dateiformate")
            .unwrap();
        assert!(!fmt_check.ok);
        assert!(fmt_check.detail.contains("1 unbekannte(s) Dateiformat(e) erkannt"));
        assert!(fmt_check.detail.contains(".docx"));

        let text = format_protocol_text(&report);
        assert!(text.contains("Gideon's LokDok – Diagnoseprotokoll"));
        assert!(text.contains("KI-Modell: mistral-small-latest"));
        assert!(text.contains("=== Unbekannte Dateiformate (Format-Protokoll) ==="));
        assert!(text.contains("Vertrag_Entwurf.docx"));
        assert!(text.contains("50 4B 03 04 14 00 06 00"));
        assert!(text.contains("rechnung.txt"));
        assert!(text.contains("401 Unauthorized"));
        assert!(!text.contains("supersecret_key_xyz"));
        assert!(text.contains("[REDACTED]"));

        let fmt_proto = format_unsupported_formats_protocol(
            &report.unsupported_formats,
            "0.6.0",
            "windows (x86_64)",
        );
        assert!(fmt_proto.contains("Format-Protokoll"));
        assert!(fmt_proto.contains("App-Version: 0.6.0"));
        assert!(fmt_proto.contains("Endung: .docx"));
        assert!(fmt_proto.contains("Beispieldatei: Vertrag_Entwurf.docx"));
        assert!(fmt_proto.contains("48120 Bytes"));
        assert!(fmt_proto.contains("50 4B 03 04 14 00 06 00"));
        assert!(fmt_proto.contains("application/zip (Office/OOXML)"));
        assert!(fmt_proto.contains("Anzahl: 1"));

        let _ = fs::remove_dir_all(&dir);
    }
}
