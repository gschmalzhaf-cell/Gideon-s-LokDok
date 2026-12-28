use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use tauri::Manager;

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    ablage_dir: Option<String>,
    #[serde(default)]
    mistral_api_key: Option<String>,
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

pub fn ablage_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let settings = load_settings(app)?;
    let dir = settings
        .ablage_dir
        .ok_or_else(|| "Kein Ablageordner gewählt.".to_string())?;
    Ok(PathBuf::from(dir))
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
    let info = crate::db::index_file(&conn, &dest)?;
    let path_str = dest.to_string_lossy().to_string();
    if let Ok(text) = crate::db::text_of(&conn, &path_str) {
        let _ = crate::db::enqueue_ai_tasks(&conn, &path_str, &text);
    }
    Ok(info)
}
