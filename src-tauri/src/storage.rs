use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Manager;

const SETTINGS_FILE: &str = "settings.json";

fn default_true() -> bool {
    true
}

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    ablage_dir: Option<String>,
    #[serde(default)]
    mistral_api_key: Option<String>,
    #[serde(default = "default_true")]
    auto_check_updates: bool,
    #[serde(default = "default_true")]
    auto_install_ocr: bool,
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(SETTINGS_FILE))
}

fn load_settings(app: &tauri::AppHandle) -> Result<Settings, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        return Ok(Settings {
            ablage_dir: None,
            mistral_api_key: None,
            auto_check_updates: true,
            auto_install_ocr: true,
        });
    }
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

fn save_settings(app: &tauri::AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let raw = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, raw).map_err(|e| e.to_string())
}

pub fn set_ablage_dir(app: &tauri::AppHandle, dir: &str) -> Result<(), String> {
    if !Path::new(dir).is_dir() {
        return Err(format!("Ablageordner existiert nicht: {dir}"));
    }
    let mut settings = load_settings(app)?;
    settings.ablage_dir = Some(dir.to_string());
    save_settings(app, &settings)
}

pub fn get_ablage_dir(app: &tauri::AppHandle) -> Result<String, String> {
    let settings = load_settings(app)?;
    Ok(settings.ablage_dir.unwrap_or_default())
}

pub fn set_mistral_api_key(app: &tauri::AppHandle, key: &str) -> Result<(), String> {
    let mut settings = load_settings(app)?;
    let trimmed = key.trim();
    settings.mistral_api_key = if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    };
    save_settings(app, &settings)
}

pub fn get_mistral_api_key(app: &tauri::AppHandle) -> Result<Option<String>, String> {
    let settings = load_settings(app)?;
    Ok(settings.mistral_api_key)
}

pub fn get_auto_check_updates(app: &tauri::AppHandle) -> Result<bool, String> {
    let settings = load_settings(app)?;
    Ok(settings.auto_check_updates)
}

pub fn set_auto_check_updates(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = load_settings(app)?;
    settings.auto_check_updates = enabled;
    save_settings(app, &settings)
}

pub fn get_auto_install_ocr(app: &tauri::AppHandle) -> Result<bool, String> {
    let settings = load_settings(app)?;
    Ok(settings.auto_install_ocr)
}

pub fn set_auto_install_ocr(app: &tauri::AppHandle, enabled: bool) -> Result<(), String> {
    let mut settings = load_settings(app)?;
    settings.auto_install_ocr = enabled;
    save_settings(app, &settings)
}

pub fn ablage_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let settings = load_settings(app)?;
    let dir = settings
        .ablage_dir
        .ok_or_else(|| "Kein Ablageordner gewählt.".to_string())?;
    Ok(PathBuf::from(dir))
}

fn record_if_unsupported(
    conn: &rusqlite::Connection,
    path: &Path,
    app: Option<&tauri::AppHandle>,
) {
    if crate::ocr::kind_of(path) != "sonstiges" {
        return;
    }
    let (magic_hex, guessed_mime) = crate::ocr::inspect_magic_header(path);
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("");
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let size = fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let _ = crate::db::record_unsupported_format(
        conn,
        ext,
        &file_name,
        size,
        &magic_hex,
        &guessed_mime,
    );
    let ext_label = if ext.is_empty() {
        "(ohne Endung)".to_string()
    } else {
        format!(".{}", ext.to_ascii_lowercase())
    };
    let msg = format!(
        "Unbekanntes Dateiformat erfasst: {file_name} (Endung: {ext_label}, Größe: {size} B, Magic: {magic_hex}, Vermutet: {guessed_mime})"
    );
    if let Some(app_handle) = app {
        crate::logging::append(app_handle, "WARN", &msg);
    } else {
        crate::logging::append_global("WARN", &msg);
    }
}

pub fn import_file(
    app: &tauri::AppHandle,
    source: &str,
) -> Result<crate::db::DocumentInfo, String> {
    let src = Path::new(source);
    if !src.is_file() {
        return Err(format!("Datei existiert nicht: {source}"));
    }
    let dir = ablage_dir(app)?;
    let name = src
        .file_name()
        .ok_or_else(|| "Ungültiger Dateiname.".to_string())?;
    let dest = dir.join(name);
    if dest.exists() {
        return Err(format!(
            "Datei existiert bereits im Ablageordner: {}",
            dest.display()
        ));
    }
    fs::copy(src, &dest).map_err(|e| e.to_string())?;
    crate::logging::append(app, "INFO", &format!("Import: {}", dest.display()));
    let conn = crate::db::open(&crate::db::db_path(app)?)?;
    record_if_unsupported(&conn, &dest, Some(app));
    let info = crate::db::index_file(&conn, &dest)?;
    let path_str = dest.to_string_lossy().to_string();
    let text = crate::db::text_of(&conn, &path_str).unwrap_or_default();
    let _ = crate::db::enqueue_analysis_task(&conn, &path_str, &info.kind, &text);
    Ok(info)
}

#[derive(Debug, Serialize)]
pub struct SyncResult {
    pub added: usize,
    pub skipped: usize,
    pub failed: usize,
}

pub fn document_path(app: &tauri::AppHandle, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name == "."
        || name == ".."
    {
        return Err("Ungültiger Dateiname.".to_string());
    }
    let dir = ablage_dir(app)?;
    Ok(dir.join(name))
}

fn is_indexable_file(path: &Path) -> bool {
    if !path.is_file() {
        return false;
    }
    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
        if name.starts_with('.') {
            return false;
        }
        let lower = name.to_ascii_lowercase();
        if matches!(
            lower.as_str(),
            "thumbs.db"
                | "desktop.ini"
                | "lokdok.db"
                | "lokdok.db-wal"
                | "lokdok.db-shm"
                | "lokdok.db-journal"
        ) {
            return false;
        }
    }
    true
}

pub fn sync_dir(conn: &rusqlite::Connection, dir: &Path) -> Result<SyncResult, String> {
    if !dir.is_dir() {
        return Err(format!("Ablageordner existiert nicht: {}", dir.display()));
    }
    let entries = fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut added = 0;
    let mut skipped = 0;
    let mut failed = 0;

    for entry in entries {
        let Ok(entry) = entry else {
            failed += 1;
            continue;
        };
        let path = entry.path();
        if !is_indexable_file(&path) {
            continue;
        }
        let path_str = path.to_string_lossy().to_string();
        match crate::db::has_path(conn, &path_str) {
            Ok(true) => {
                skipped += 1;
                continue;
            }
            Ok(false) => {}
            Err(_) => {
                failed += 1;
                continue;
            }
        }
        record_if_unsupported(conn, &path, None);
        match crate::db::index_file(conn, &path) {
            Ok(info) => {
                let text = crate::db::text_of(conn, &path_str).unwrap_or_default();
                let _ = crate::db::enqueue_analysis_task(conn, &path_str, &info.kind, &text);
                added += 1;
            }
            Err(_) => {
                failed += 1;
            }
        }
    }

    Ok(SyncResult {
        added,
        skipped,
        failed,
    })
}

pub fn sync_ablage_dir(app: &tauri::AppHandle) -> Result<SyncResult, String> {
    let dir = ablage_dir(app)?;
    let conn = crate::db::open(&crate::db::db_path(app)?)?;
    let result = sync_dir(&conn, &dir)?;
    crate::logging::append(
        app,
        "INFO",
        &format!(
            "Ordner-Sync: {} neu, {} bereits vorhanden, {} fehlgeschlagen",
            result.added, result.skipped, result.failed
        ),
    );
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sync_indexes_all_non_hidden_files_and_records_unsupported_formats() {
        let root = std::env::temp_dir().join(format!("lokdok-sync-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let ablage = root.join("ablage");
        fs::create_dir_all(&ablage).unwrap();

        fs::write(ablage.join("rechnung.txt"), "Stromrechnung 2026").unwrap();
        fs::write(ablage.join(".hidden.txt"), "versteckt").unwrap();
        fs::write(ablage.join("brief.docx"), b"PK\x03\x04\x14\x00\x06\x00dummy").unwrap();
        fs::write(ablage.join("unbekannt.xyz"), [0xDE, 0xAD, 0xBE, 0xEF]).unwrap();

        let conn = crate::db::open(&root.join("index.db")).unwrap();
        let first = sync_dir(&conn, &ablage).unwrap();
        assert_eq!(first.added, 3);
        assert_eq!(first.skipped, 0);
        assert_eq!(first.failed, 0);

        // Every indexed file gets baseline tags and an "analyze" AI task
        let docs = crate::db::list(&conn).unwrap();
        assert_eq!(docs.len(), 3);
        let docx_doc = docs.iter().find(|d| d.name == "brief.docx").unwrap();
        assert_eq!(docx_doc.kind, "sonstiges");
        assert_eq!(docx_doc.doc_type, "Unbekanntes Format");
        assert_eq!(docx_doc.tags, "Unbekanntes Format, DOCX");

        let pending = crate::db::pending_tasks(&conn).unwrap();
        assert_eq!(pending.len(), 3);
        assert!(pending.iter().all(|t| t.task == "analyze"));

        // Unsupported formats are logged in unsupported_formats table with magic header
        let unsupported = crate::db::list_unsupported_formats(&conn).unwrap();
        assert_eq!(unsupported.len(), 2);
        let docx_proto = unsupported.iter().find(|u| u.extension == ".docx").unwrap();
        assert_eq!(docx_proto.count, 1);
        assert!(docx_proto.magic_hex.starts_with("50 4B 03 04"));
        assert!(docx_proto.guessed_mime.contains("DOCX"));

        let xyz_proto = unsupported.iter().find(|u| u.extension == ".xyz").unwrap();
        assert_eq!(xyz_proto.magic_hex, "DE AD BE EF");

        // Second sync skips already-indexed files and does not double-record
        let second = sync_dir(&conn, &ablage).unwrap();
        assert_eq!(second.added, 0);
        assert_eq!(second.skipped, 3);
        let unsupported_after = crate::db::list_unsupported_formats(&conn).unwrap();
        assert_eq!(
            unsupported_after
                .iter()
                .find(|u| u.extension == ".docx")
                .unwrap()
                .count,
            1
        );

        let _ = fs::remove_dir_all(&root);
    }
}
