use rusqlite::Connection;
use serde::Serialize;
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::db;

#[derive(Debug, Serialize)]
pub struct CheckEntry {
    pub name: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Debug, Serialize)]
pub struct DiagnoseReport {
    pub timestamp: String,
    pub checks: Vec<CheckEntry>,
}

fn timestamp() -> String {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_default()
}

pub fn check_writable_dir(dir: &Path) -> CheckEntry {
    let test_file = dir.join(".loklok-schreibtest.tmp");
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
    if let Some(conn) = conn {
        checks.push(check_index_consistency(&conn));
    }
    checks.push(CheckEntry {
        name: "Mistral API-Schlüssel".to_string(),
        ok: has_key,
        detail: if has_key {
            "hinterlegt".to_string()
        } else {
            "nicht hinterlegt".to_string()
        },
    });
    checks.push(CheckEntry {
        name: "KI-Queue".to_string(),
        ok: failed == 0,
        detail: format!("{pending} ausstehend, {failed} fehlgeschlagen"),
    });
    checks.push(check_tesseract_status(app));
    DiagnoseReport {
        timestamp: timestamp(),
        checks,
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

pub fn save_report(app: &tauri::AppHandle, target: &str) -> Result<(), String> {
    let report = run(app)?;
    let json = serde_json::to_string_pretty(&report).map_err(|e| e.to_string())?;
    fs::write(target, json).map_err(|e| e.to_string())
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
}
