use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;
use tauri::{Emitter, Manager};

#[cfg(target_os = "windows")]
const TESSERACT_LATEST_API: &str =
    "https://api.github.com/repos/tesseract-ocr/tesseract/releases/latest";
#[cfg(any(target_os = "windows", test))]
const ALLOWED_TESSERACT_DOWNLOAD_PREFIX: &str =
    "https://github.com/tesseract-ocr/tesseract/releases/download/";
const TESSDATA_FAST_BASE: &str =
    "https://raw.githubusercontent.com/tesseract-ocr/tessdata_fast/main";
const REQUIRED_LANGS: [&str; 2] = ["deu", "eng"];

static MANAGED_ROOT: OnceLock<PathBuf> = OnceLock::new();

#[derive(Debug, Clone)]
pub struct OcrRuntime {
    pub binary: Option<PathBuf>,
    pub source: String,
    pub tessdata_dir: Option<PathBuf>,
    pub version: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrStatus {
    pub available: bool,
    pub binary_found: bool,
    pub languages_ready: bool,
    pub version: String,
    pub source: String,
    pub binary_path: String,
    pub tessdata_dir: String,
    pub missing_languages: Vec<String>,
    pub auto_install_supported: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct OcrSetupProgress {
    pub stage: String,
    pub message: String,
    pub percent: Option<u8>,
}

pub fn init_managed_root(app_data_dir: PathBuf) {
    let _ = MANAGED_ROOT.set(app_data_dir.join("tesseract"));
}

pub fn managed_root(app: Option<&tauri::AppHandle>) -> Option<PathBuf> {
    if let Some(app) = app {
        if let Ok(dir) = app.path().app_data_dir() {
            return Some(dir.join("tesseract"));
        }
    }
    MANAGED_ROOT.get().cloned()
}

fn configure_command(cmd: &mut Command) {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(not(target_os = "windows"))]
    let _ = cmd;
}

fn binary_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "tesseract.exe"
    } else {
        "tesseract"
    }
}

fn probe_binary_version(binary: &Path) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.arg("--version");
    configure_command(&mut cmd);
    let out = cmd.output().ok()?;
    if !out.status.success() {
        return None;
    }
    let first_line = String::from_utf8_lossy(&out.stdout)
        .lines()
        .next()
        .unwrap_or("tesseract")
        .trim()
        .to_string();
    Some(first_line)
}

fn has_traineddata(dir: &Path, lang: &str) -> bool {
    let file = dir.join(format!("{lang}.traineddata"));
    fs::metadata(&file)
        .map(|m| m.is_file() && m.len() > 10_000)
        .unwrap_or(false)
}

fn has_all_required_traineddata(dir: &Path) -> bool {
    REQUIRED_LANGS.iter().all(|lang| has_traineddata(dir, lang))
}

#[allow(unused_mut)]
fn windows_fallback_candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    #[cfg(target_os = "windows")]
    {
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let base = PathBuf::from(local);
            out.push(base.join("Programs").join("Tesseract-OCR").join("tesseract.exe"));
            out.push(base.join("Tesseract-OCR").join("tesseract.exe"));
        }
        out.push(PathBuf::from(r"C:\Program Files\Tesseract-OCR\tesseract.exe"));
        out.push(PathBuf::from(r"C:\Program Files (x86)\Tesseract-OCR\tesseract.exe"));
    }
    out
}

pub fn resolve_runtime(app: Option<&tauri::AppHandle>) -> OcrRuntime {
    let managed = managed_root(app);
    let managed_tessdata = managed.as_ref().map(|d| d.join("tessdata"));

    // 1. Prefer LokDok's own managed Tesseract installation
    if let Some(root) = &managed {
        let managed_bin = root.join(binary_filename());
        if managed_bin.is_file() {
            if let Some(version) = probe_binary_version(&managed_bin) {
                let tessdata = managed_tessdata
                    .as_ref()
                    .filter(|d| d.is_dir())
                    .cloned();
                return OcrRuntime {
                    binary: Some(managed_bin),
                    source: "lokdok".to_string(),
                    tessdata_dir: tessdata,
                    version,
                };
            }
        }
    }

    // 2. Check common Windows installation directories
    for candidate in windows_fallback_candidates() {
        if candidate.is_file() {
            if let Some(version) = probe_binary_version(&candidate) {
                let sibling_tessdata = candidate.parent().map(|p| p.join("tessdata"));
                let tessdata = pick_tessdata_dir(managed_tessdata.as_deref(), sibling_tessdata.as_deref());
                return OcrRuntime {
                    binary: Some(candidate),
                    source: "system".to_string(),
                    tessdata_dir: tessdata,
                    version,
                };
            }
        }
    }

    // 3. Fall back to `tesseract` on PATH
    let path_bin = PathBuf::from(binary_filename());
    if let Some(version) = probe_binary_version(&path_bin) {
        let tessdata = pick_tessdata_dir(managed_tessdata.as_deref(), None);
        return OcrRuntime {
            binary: Some(path_bin),
            source: "system".to_string(),
            tessdata_dir: tessdata,
            version,
        };
    }

    OcrRuntime {
        binary: None,
        source: "missing".to_string(),
        tessdata_dir: managed_tessdata.filter(|d| d.is_dir()),
        version: String::new(),
    }
}

fn pick_tessdata_dir(managed: Option<&Path>, sibling: Option<&Path>) -> Option<PathBuf> {
    if let Some(dir) = managed {
        if has_all_required_traineddata(dir) {
            return Some(dir.to_path_buf());
        }
    }
    if let Some(dir) = sibling {
        if has_all_required_traineddata(dir) {
            return Some(dir.to_path_buf());
        }
    }
    if let Some(dir) = managed {
        if dir.is_dir() && REQUIRED_LANGS.iter().any(|l| has_traineddata(dir, l)) {
            return Some(dir.to_path_buf());
        }
    }
    None
}

pub fn parse_list_langs(output: &str) -> Vec<String> {
    output
        .lines()
        .map(|l| l.trim())
        .filter(|l| !l.is_empty() && !l.starts_with("List of available languages"))
        .map(|l| l.to_string())
        .collect()
}

pub fn find_missing_languages(available: &[String]) -> Vec<String> {
    REQUIRED_LANGS
        .iter()
        .filter(|req| !available.iter().any(|a| a.eq_ignore_ascii_case(req)))
        .map(|s| (*s).to_string())
        .collect()
}

fn installed_languages(runtime: &OcrRuntime) -> Vec<String> {
    if let Some(dir) = &runtime.tessdata_dir {
        if has_all_required_traineddata(dir) {
            return REQUIRED_LANGS.iter().map(|s| (*s).to_string()).collect();
        }
    }
    let Some(binary) = &runtime.binary else {
        return Vec::new();
    };
    let mut cmd = Command::new(binary);
    if let Some(dir) = &runtime.tessdata_dir {
        cmd.arg("--tessdata-dir").arg(dir);
    }
    cmd.arg("--list-langs");
    configure_command(&mut cmd);
    let Ok(out) = cmd.output() else {
        return Vec::new();
    };
    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    parse_list_langs(&combined)
}

pub fn get_status(app: Option<&tauri::AppHandle>) -> OcrStatus {
    let runtime = resolve_runtime(app);
    let binary_found = runtime.binary.is_some();
    let langs = if binary_found {
        installed_languages(&runtime)
    } else {
        Vec::new()
    };
    let missing_languages = find_missing_languages(&langs);
    let languages_ready = binary_found && missing_languages.is_empty();
    let auto_install_supported = cfg!(target_os = "windows") || binary_found;

    OcrStatus {
        available: binary_found && languages_ready,
        binary_found,
        languages_ready,
        version: runtime.version,
        source: runtime.source,
        binary_path: runtime
            .binary
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        tessdata_dir: runtime
            .tessdata_dir
            .map(|p| p.display().to_string())
            .unwrap_or_default(),
        missing_languages,
        auto_install_supported,
    }
}

pub fn kind_of(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") | Some("jpg") | Some("jpeg") | Some("tif") | Some("tiff") | Some("bmp") => {
            "bild"
        }
        Some("txt") | Some("md") => "text",
        Some("pdf") => "pdf",
        _ => "sonstiges",
    }
}

pub fn extract_text(path: &Path, kind: &str) -> (String, String) {
    let runtime = resolve_runtime(None);
    extract_text_with_runtime(path, kind, &runtime)
}

pub fn extract_text_with_runtime(
    path: &Path,
    kind: &str,
    runtime: &OcrRuntime,
) -> (String, String) {
    match kind {
        "text" => match fs::read_to_string(path) {
            Ok(content) => (content, "erledigt".to_string()),
            Err(e) => (String::new(), format!("fehler: {e}")),
        },
        "bild" => ocr_image(path, runtime),
        _ => (String::new(), "uebersprungen".to_string()),
    }
}

pub fn classify_ocr_output(stdout: &[u8]) -> (String, String) {
    let cleaned = String::from_utf8_lossy(stdout)
        .replace('\u{000c}', "")
        .trim()
        .to_string();
    if cleaned.is_empty() {
        (String::new(), "kein_text".to_string())
    } else {
        (cleaned, "erledigt".to_string())
    }
}

fn ocr_image(path: &Path, runtime: &OcrRuntime) -> (String, String) {
    let file_name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    let Some(binary) = &runtime.binary else {
        let msg = "fehler: Tesseract OCR nicht installiert (kann in den Einstellungen automatisch eingerichtet werden)".to_string();
        crate::logging::append_global("WARN", &format!("OCR übersprungen für {file_name}: {msg}"));
        return (String::new(), msg);
    };
    let mut cmd = Command::new(binary);
    if let Some(tessdata) = &runtime.tessdata_dir {
        cmd.arg("--tessdata-dir").arg(tessdata);
    }
    cmd.arg(path).arg("stdout").arg("-l").arg("deu+eng");
    configure_command(&mut cmd);

    match cmd.output() {
        Ok(out) if out.status.success() => {
            let (text, status) = classify_ocr_output(&out.stdout);
            if status == "kein_text" {
                let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
                let detail = if stderr.is_empty() {
                    format!("OCR ohne Text: {file_name} (Tesseract exit 0, aber kein lesbarer Text erkannt)")
                } else {
                    format!("OCR ohne Text: {file_name} (stderr: {stderr})")
                };
                crate::logging::append_global("WARN", &detail);
            }
            (text, status)
        }
        Ok(out) => {
            let stderr = String::from_utf8_lossy(&out.stderr).trim().to_string();
            let err_msg = if stderr.is_empty() {
                format!("Tesseract beendet mit Status {}", out.status)
            } else {
                stderr
            };
            crate::logging::append_global(
                "ERROR",
                &format!("OCR fehlgeschlagen für {file_name}: {err_msg}"),
            );
            (String::new(), format!("fehler: {err_msg}"))
        }
        Err(e) => {
            crate::logging::append_global(
                "ERROR",
                &format!("OCR-Prozessfehler für {file_name}: {e}"),
            );
            (
                String::new(),
                format!("fehler: tesseract nicht verfügbar ({e})"),
            )
        }
    }
}

#[cfg(any(target_os = "windows", test))]
pub fn validate_tesseract_download_url(url: &str) -> Result<(), String> {
    if !url.starts_with(ALLOWED_TESSERACT_DOWNLOAD_PREFIX)
        || url.contains("..")
        || url.chars().any(char::is_whitespace)
    {
        return Err("Ungültige Download-URL für Tesseract OCR.".to_string());
    }
    Ok(())
}

#[cfg(any(target_os = "windows", test))]
pub fn parse_tesseract_windows_asset(value: &serde_json::Value) -> Result<(String, String), String> {
    let assets = value["assets"]
        .as_array()
        .ok_or_else(|| "Offizielles Tesseract-Release enthält keine Dateien.".to_string())?;
    let chosen = assets
        .iter()
        .find(|a| {
            a["name"]
                .as_str()
                .map(|n| {
                    let lower = n.to_ascii_lowercase();
                    lower.contains("w64") && lower.ends_with(".exe")
                })
                .unwrap_or(false)
        })
        .or_else(|| {
            assets.iter().find(|a| {
                a["name"]
                    .as_str()
                    .map(|n| n.to_ascii_lowercase().ends_with(".exe"))
                    .unwrap_or(false)
            })
        })
        .ok_or_else(|| "Kein offizieller Windows-Installer für Tesseract gefunden.".to_string())?;

    let name = chosen["name"]
        .as_str()
        .ok_or_else(|| "Ungültiger Asset-Name.".to_string())?
        .to_string();
    let url = chosen["browser_download_url"]
        .as_str()
        .ok_or_else(|| "Ungültige Asset-URL.".to_string())?
        .to_string();
    validate_tesseract_download_url(&url)?;
    Ok((name, url))
}

fn emit_progress(app: &tauri::AppHandle, stage: &str, message: &str, percent: Option<u8>) {
    let _ = app.emit(
        "ocr-setup-progress",
        OcrSetupProgress {
            stage: stage.to_string(),
            message: message.to_string(),
            percent,
        },
    );
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("Gideons-LokDok/{}", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|e| format!("HTTP-Client konnte nicht erstellt werden: {e}"))
}

fn download_file_with_progress(
    client: &reqwest::blocking::Client,
    url: &str,
    dest: &Path,
    expect_pe: bool,
    min_bytes: u64,
    on_progress: impl Fn(u64, Option<u64>),
) -> Result<(), String> {
    let mut response = client
        .get(url)
        .send()
        .map_err(|e| format!("Download fehlgeschlagen (offline oder Netzwerkfehler): {e}"))?;
    if !response.status().is_success() {
        return Err(format!("Download fehlgeschlagen (HTTP {}).", response.status()));
    }
    let total = response.content_length();
    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let part = dest.with_extension("part");
    let mut file = File::create(&part).map_err(|e| e.to_string())?;
    let mut buf = [0u8; 16 * 1024];
    let mut downloaded: u64 = 0;
    let mut last_reported: u64 = 0;
    let mut head = [0u8; 8];
    let mut head_len = 0usize;

    loop {
        let n = response.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if head_len < head.len() {
            let take = (head.len() - head_len).min(n);
            head[head_len..head_len + take].copy_from_slice(&buf[..take]);
            head_len += take;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        downloaded += n as u64;
        if downloaded - last_reported >= 65_536 || total.map(|t| downloaded >= t).unwrap_or(false) {
            last_reported = downloaded;
            on_progress(downloaded, total);
        }
    }
    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if downloaded < min_bytes {
        let _ = fs::remove_file(&part);
        return Err("Heruntergeladene Datei ist unvollständig.".to_string());
    }
    if expect_pe && (head_len < 2 || &head[..2] != b"MZ") {
        let _ = fs::remove_file(&part);
        return Err("Heruntergeladene Datei ist kein gültiger Windows-Installer.".to_string());
    }
    if !expect_pe && head_len >= 1 && head[0] == b'<' {
        let _ = fs::remove_file(&part);
        return Err("Ungültige Sprachdatei erhalten.".to_string());
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest).map_err(|e| e.to_string())?;
    Ok(())
}

#[cfg(target_os = "windows")]
fn install_windows_tesseract_binary(
    app: &tauri::AppHandle,
    install_dir: &Path,
) -> Result<(), String> {
    use std::os::windows::process::CommandExt;

    emit_progress(
        app,
        "downloading_tesseract",
        "Suche aktuelles offizielles Tesseract-OCR-Paket…",
        Some(5),
    );
    let client = http_client(300)?;
    let response = client
        .get(TESSERACT_LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| {
            format!("Keine Verbindung zu GitHub für den Tesseract-Download möglich: {e}")
        })?;
    if !response.status().is_success() {
        return Err(format!(
            "Tesseract-Release konnte nicht abgefragt werden (HTTP {}).",
            response.status()
        ));
    }
    let release_json: serde_json::Value = response.json().map_err(|e| e.to_string())?;
    let (asset_name, download_url) = parse_tesseract_windows_asset(&release_json)?;

    let temp_dir = std::env::temp_dir().join("lokdok-ocr");
    fs::create_dir_all(&temp_dir).map_err(|e| e.to_string())?;
    let setup_path = temp_dir.join(&asset_name);

    crate::logging::append(
        app,
        "INFO",
        &format!("Tesseract-Download gestartet: {asset_name}"),
    );

    download_file_with_progress(
        &client,
        &download_url,
        &setup_path,
        true,
        1_000_000,
        |dl, total| {
            let pct = total
                .filter(|t| *t > 0)
                .map(|t| (8 + ((dl.saturating_mul(52)) / t).min(52)) as u8)
                .unwrap_or(30);
            emit_progress(
                app,
                "downloading_tesseract",
                "Lade Tesseract OCR für Windows herunter…",
                Some(pct),
            );
        },
    )?;

    emit_progress(
        app,
        "installing_tesseract",
        "Installiere Tesseract OCR lokal in LokDok (ohne Admin-Rechte)…",
        Some(64),
    );
    fs::create_dir_all(install_dir).map_err(|e| e.to_string())?;

    // NSIS requires /D= as the final unquoted argument; RunAsInvoker prevents UAC prompts for per-user install.
    let mut cmd = Command::new(&setup_path);
    cmd.env("__COMPAT_LAYER", "RunAsInvoker")
        .arg("/S")
        .arg("/CurrentUser")
        .raw_arg(format!("/D={}", install_dir.display()));
    configure_command(&mut cmd);

    let status = cmd
        .status()
        .map_err(|e| format!("Tesseract-Installer konnte nicht ausgeführt werden: {e}"))?;
    let _ = fs::remove_file(&setup_path);

    if !status.success() {
        return Err(format!(
            "Tesseract-Installation wurde mit Status {} beendet.",
            status
        ));
    }
    Ok(())
}

pub fn setup_tesseract(app: &tauri::AppHandle) -> Result<OcrStatus, String> {
    let initial = get_status(Some(app));
    if initial.available {
        emit_progress(app, "done", "Tesseract OCR (deu + eng) ist bereits bereit.", Some(100));
        return Ok(initial);
    }

    let root = managed_root(Some(app))
        .ok_or_else(|| "App-Datenverzeichnis konnte nicht ermittelt werden.".to_string())?;
    let tessdata_dir = root.join("tessdata");
    fs::create_dir_all(&tessdata_dir).map_err(|e| e.to_string())?;

    if !initial.binary_found {
        #[cfg(target_os = "windows")]
        {
            install_windows_tesseract_binary(app, &root)?;
        }
        #[cfg(not(target_os = "windows"))]
        {
            return Err(
                "Automatische Tesseract-Installation ist für Windows integriert. Bitte installiere unter Linux/macOS tesseract-ocr (inkl. deu+eng) über deinen Paketmanager."
                    .to_string(),
            );
        }
    }

    // Download German and English fast LSTM language models directly into LokDok's tessdata folder
    let client = http_client(180)?;
    let total_langs = REQUIRED_LANGS.len();
    for (idx, lang) in REQUIRED_LANGS.iter().enumerate() {
        if has_traineddata(&tessdata_dir, lang) {
            continue;
        }
        let label = if *lang == "deu" { "Deutsch (deu)" } else { "Englisch (eng)" };
        let base_pct = 70 + (idx as u8 * 13);
        emit_progress(
            app,
            "downloading_languages",
            &format!("Lade Sprachpaket {label} herunter…"),
            Some(base_pct),
        );
        let url = format!("{TESSDATA_FAST_BASE}/{lang}.traineddata");
        let target = tessdata_dir.join(format!("{lang}.traineddata"));
        download_file_with_progress(&client, &url, &target, false, 100_000, |dl, total| {
            let step = total
                .filter(|t| *t > 0)
                .map(|t| ((dl.saturating_mul(12)) / t).min(12) as u8)
                .unwrap_or(6);
            emit_progress(
                app,
                "downloading_languages",
                &format!("Lade Sprachpaket {label} herunter ({}/{})…", idx + 1, total_langs),
                Some((base_pct + step).min(95)),
            );
        })?;
    }

    emit_progress(app, "verifying", "Überprüfe OCR-Installation…", Some(97));
    let final_status = get_status(Some(app));
    if !final_status.available {
        let msg = if !final_status.binary_found {
            "Tesseract wurde heruntergeladen, die ausführbare Datei konnte jedoch nicht gefunden werden."
                .to_string()
        } else {
            format!(
                "Sprachpakete fehlen noch: {}",
                final_status.missing_languages.join(", ")
            )
        };
        emit_progress(app, "error", &msg, None);
        return Err(msg);
    }

    crate::logging::append(
        app,
        "INFO",
        &format!(
            "Tesseract OCR eingerichtet: {} ({})",
            final_status.version, final_status.source
        ),
    );
    emit_progress(
        app,
        "done",
        "Tesseract OCR (Deutsch & Englisch) ist einsatzbereit.",
        Some(100),
    );
    Ok(final_status)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kind_classification() {
        assert_eq!(kind_of(Path::new("scan.png")), "bild");
        assert_eq!(kind_of(Path::new("foto.JPG")), "bild");
        assert_eq!(kind_of(Path::new("notiz.txt")), "text");
        assert_eq!(kind_of(Path::new("readme.MD")), "text");
        assert_eq!(kind_of(Path::new("vertrag.pdf")), "pdf");
        assert_eq!(kind_of(Path::new("daten.csv")), "sonstiges");
    }

    #[test]
    fn text_file_extraction() {
        let dir = std::env::temp_dir().join(format!("lokdok-ocr-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("notiz.txt");
        fs::write(&file, "Hallo Welt").unwrap();
        let (text, status) = extract_text(&file, "text");
        assert_eq!(text, "Hallo Welt");
        assert_eq!(status, "erledigt");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn parses_official_tesseract_release_asset() {
        let payload = json!({
            "tag_name": "5.5.6",
            "assets": [
                {
                    "name": "tesseract-ocr-w64-setup-5.5.6.20261219.exe",
                    "browser_download_url": "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe"
                },
                {
                    "name": "tesseract-ocr-w64-setup-5.5.6.20261219.spdx.json",
                    "browser_download_url": "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.spdx.json"
                }
            ]
        });
        let (name, url) = parse_tesseract_windows_asset(&payload).unwrap();
        assert_eq!(name, "tesseract-ocr-w64-setup-5.5.6.20261219.exe");
        assert!(url.starts_with(ALLOWED_TESSERACT_DOWNLOAD_PREFIX));
    }

    #[test]
    fn parses_list_langs_and_detects_missing() {
        let raw = "List of available languages in \"C:\\tessdata\" (2):\r\neng\r\nosd\r\n";
        let langs = parse_list_langs(raw);
        assert_eq!(langs, vec!["eng", "osd"]);
        assert_eq!(find_missing_languages(&langs), vec!["deu"]);

        let both = vec!["deu".to_string(), "eng".to_string()];
        assert!(find_missing_languages(&both).is_empty());
    }

    #[test]
    fn rejects_untrusted_tesseract_download_url() {
        assert!(validate_tesseract_download_url("https://evil.example.com/tesseract.exe").is_err());
        assert!(validate_tesseract_download_url(
            "https://github.com/tesseract-ocr/tesseract/releases/download/5.5.6/tesseract-ocr-w64-setup-5.5.6.20261219.exe"
        )
        .is_ok());
    }

    #[test]
    fn classifies_empty_and_non_empty_ocr_output() {
        let (empty_text, empty_status) = classify_ocr_output(b"   \r\n\x0c\t  ");
        assert!(empty_text.is_empty());
        assert_eq!(empty_status, "kein_text");

        let (text, status) = classify_ocr_output("  Rechnung Nr. 42\nSumme: 99 €\x0c\n".as_bytes());
        assert_eq!(text, "Rechnung Nr. 42\nSumme: 99 €");
        assert_eq!(status, "erledigt");
    }
}
