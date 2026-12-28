use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::Manager;

const SETTINGS_FILE: &str = "settings.json";

#[derive(Debug, Serialize, Deserialize)]
struct Settings {
    ablage_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DocumentInfo {
    pub name: String,
    pub size: u64,
    pub modified: u64,
}

fn settings_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_config_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join(SETTINGS_FILE))
}

fn load_settings(app: &tauri::AppHandle) -> Result<Settings, String> {
    let path = settings_path(app)?;
    if !path.exists() {
        return Ok(Settings { ablage_dir: None });
    }
    let raw = fs::read_to_string(&path).map_err(|e| e.to_string())?;
    serde_json::from_str(&raw).map_err(|e| e.to_string())
}

fn save_settings(app: &tauri::AppHandle, settings: &Settings) -> Result<(), String> {
    let path = settings_path(app)?;
    let raw = serde_json::to_string_pretty(settings).map_err(|e| e.to_string())?;
    fs::write(&path, raw).map_err(|e| e.to_string())
}

fn ablage_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let settings = load_settings(app)?;
    let dir = settings
        .ablage_dir
        .ok_or_else(|| "Kein Ablageordner gewählt.".to_string())?;
    Ok(PathBuf::from(dir))
}

fn document_info(path: &Path) -> Result<DocumentInfo, String> {
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    let modified = metadata
        .modified()
        .map_err(|e| e.to_string())?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    Ok(DocumentInfo {
        name: path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default(),
        size: metadata.len(),
        modified,
    })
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

pub fn import_file(app: &tauri::AppHandle, source: &str) -> Result<DocumentInfo, String> {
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
    document_info(&dest)
}

pub fn list_documents(app: &tauri::AppHandle) -> Result<Vec<DocumentInfo>, String> {
    let dir = ablage_dir(app)?;
    let mut docs = Vec::new();
    for entry in fs::read_dir(&dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path();
        if path.is_file() {
            docs.push(document_info(&path)?);
        }
    }
    docs.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(docs)
}
