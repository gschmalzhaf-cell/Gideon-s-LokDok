use serde::Serialize;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;
use tauri::Emitter;

pub const CURRENT_VERSION: &str = env!("CARGO_PKG_VERSION");

const RELEASES_PAGE_URL: &str = "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases";
const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/gschmalzhaf-cell/Gideon-s-LokDok/releases/latest";
const ALLOWED_DOWNLOAD_PREFIX: &str =
    "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/";
const ALLOWED_RELEASE_PREFIX: &str =
    "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/";

#[derive(Debug, Clone, Serialize)]
pub struct UpdateInfo {
    pub current_version: String,
    pub latest_version: String,
    pub update_available: bool,
    pub release_title: String,
    pub release_notes: String,
    pub release_url: String,
    pub installer_name: Option<String>,
    pub installer_url: Option<String>,
    pub installer_size: Option<u64>,
    pub published_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub percent: Option<u8>,
}

pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64)> {
    let trimmed = raw.trim().trim_start_matches(['v', 'V']);
    let core = trimmed
        .split(['-', '+'])
        .next()
        .unwrap_or("")
        .trim();
    if core.is_empty() {
        return None;
    }
    let parts: Vec<&str> = core.split('.').collect();
    if parts.len() < 2 || parts.len() > 3 {
        return None;
    }
    let major = parts[0].parse::<u64>().ok()?;
    let minor = parts[1].parse::<u64>().ok()?;
    let patch = if parts.len() == 3 {
        parts[2].parse::<u64>().ok()?
    } else {
        0
    };
    Some((major, minor, patch))
}

pub fn is_newer_version(current: &str, latest: &str) -> bool {
    match (parse_semver(current), parse_semver(latest)) {
        (Some(cur), Some(lat)) => lat > cur,
        _ => false,
    }
}

pub fn validate_download_url(url: &str) -> Result<(), String> {
    if !url.starts_with(ALLOWED_DOWNLOAD_PREFIX) || url.contains("..") || url.chars().any(char::is_whitespace) {
        return Err("Ungültige Download-URL: nur offizielle GitHub-Releases von Gideon's LokDok sind erlaubt.".to_string());
    }
    Ok(())
}

pub fn validate_release_url(url: &str) -> Result<(), String> {
    let allowed = url == RELEASES_PAGE_URL || url.starts_with(ALLOWED_RELEASE_PREFIX);
    if !allowed || url.contains("..") || url.chars().any(char::is_whitespace) {
        return Err("Ungültige Release-URL.".to_string());
    }
    Ok(())
}

pub fn sanitize_installer_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
        || !trimmed.to_ascii_lowercase().ends_with(".exe")
    {
        return Err("Ungültiger Installer-Dateiname.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn parse_github_release(
    value: &serde_json::Value,
    current_version: &str,
) -> Result<UpdateInfo, String> {
    let tag_name = value["tag_name"]
        .as_str()
        .ok_or_else(|| "GitHub-Antwort enthält kein Release-Tag.".to_string())?;
    let latest_clean = tag_name.trim().trim_start_matches(['v', 'V']).to_string();
    let release_title = value["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(tag_name)
        .to_string();
    let release_notes = value["body"].as_str().unwrap_or("").trim().to_string();
    let release_url = value["html_url"]
        .as_str()
        .filter(|s| validate_release_url(s).is_ok())
        .unwrap_or(RELEASES_PAGE_URL)
        .to_string();
    let published_at = value["published_at"].as_str().map(|s| s.to_string());

    let mut installer_name: Option<String> = None;
    let mut installer_url: Option<String> = None;
    let mut installer_size: Option<u64> = None;

    if let Some(assets) = value["assets"].as_array() {
        // Prefer NSIS setup.exe, fall back to any .exe asset from the official release
        let chosen = assets
            .iter()
            .find(|a| {
                a["name"]
                    .as_str()
                    .map(|n| {
                        let lower = n.to_ascii_lowercase();
                        lower.ends_with("setup.exe")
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
            });

        if let Some(asset) = chosen {
            if let (Some(name), Some(dl_url)) = (
                asset["name"].as_str(),
                asset["browser_download_url"].as_str(),
            ) {
                if sanitize_installer_name(name).is_ok() && validate_download_url(dl_url).is_ok() {
                    installer_name = Some(name.to_string());
                    installer_url = Some(dl_url.to_string());
                    installer_size = asset["size"].as_u64();
                }
            }
        }
    }

    Ok(UpdateInfo {
        current_version: current_version.to_string(),
        latest_version: latest_clean.clone(),
        update_available: is_newer_version(current_version, &latest_clean),
        release_title,
        release_notes,
        release_url,
        installer_name,
        installer_url,
        installer_size,
        published_at,
    })
}

fn http_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, String> {
    reqwest::blocking::Client::builder()
        .timeout(Duration::from_secs(timeout_secs))
        .user_agent(format!("Gideons-LokDok/{CURRENT_VERSION}"))
        .build()
        .map_err(|e| format!("HTTP-Client konnte nicht erstellt werden: {e}"))
}

pub fn check_for_update() -> Result<UpdateInfo, String> {
    let client = http_client(15)?;
    let response = client
        .get(LATEST_RELEASE_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|e| format!("Keine Verbindung zu GitHub möglich (offline oder Netzwerkfehler): {e}"))?;

    let status = response.status();
    if status.as_u16() == 404 {
        return Ok(UpdateInfo {
            current_version: CURRENT_VERSION.to_string(),
            latest_version: CURRENT_VERSION.to_string(),
            update_available: false,
            release_title: format!("v{CURRENT_VERSION}"),
            release_notes: String::new(),
            release_url: RELEASES_PAGE_URL.to_string(),
            installer_name: None,
            installer_url: None,
            installer_size: None,
            published_at: None,
        });
    }
    if status.as_u16() == 403 {
        return Err(
            "GitHub API-Anfragelimit erreicht. Bitte versuche es in einigen Minuten erneut."
                .to_string(),
        );
    }
    if !status.is_success() {
        return Err(format!("GitHub-Abfrage fehlgeschlagen (HTTP {status})."));
    }

    let value: serde_json::Value = response
        .json()
        .map_err(|e| format!("Release-Antwort konnte nicht gelesen werden: {e}"))?;
    parse_github_release(&value, CURRENT_VERSION)
}

fn update_temp_dir() -> Result<PathBuf, String> {
    let dir = std::env::temp_dir().join("lokdok-updates");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

pub fn download_and_install(
    app: &tauri::AppHandle,
    url: &str,
    file_name: &str,
) -> Result<String, String> {
    validate_download_url(url)?;
    let safe_name = sanitize_installer_name(file_name)?;
    crate::logging::append(app, "INFO", &format!("Update-Download gestartet: {safe_name}"));

    let client = http_client(300)?;
    let mut response = client
        .get(url)
        .send()
        .map_err(|e| format!("Download fehlgeschlagen (Netzwerkfehler): {e}"))?;

    if !response.status().is_success() {
        return Err(format!(
            "Download fehlgeschlagen (HTTP {}).",
            response.status()
        ));
    }

    let total = response.content_length();
    let dir = update_temp_dir()?;
    let final_path = dir.join(&safe_name);
    let part_path = dir.join(format!("{safe_name}.part"));

    let mut file = File::create(&part_path)
        .map_err(|e| format!("Temporäre Datei konnte nicht angelegt werden: {e}"))?;

    let mut downloaded: u64 = 0;
    let mut last_emitted_bytes: u64 = 0;
    let mut header_bytes = [0u8; 2];
    let mut header_filled = 0usize;
    let mut buffer = [0u8; 16 * 1024];

    let _ = app.emit(
        "update-download-progress",
        UpdateProgress {
            downloaded: 0,
            total,
            percent: total.map(|_| 0),
        },
    );

    loop {
        let n = response
            .read(&mut buffer)
            .map_err(|e| format!("Fehler beim Lesen des Downloads: {e}"))?;
        if n == 0 {
            break;
        }
        if header_filled < 2 {
            let take = (2 - header_filled).min(n);
            header_bytes[header_filled..header_filled + take].copy_from_slice(&buffer[..take]);
            header_filled += take;
        }
        file.write_all(&buffer[..n])
            .map_err(|e| format!("Fehler beim Speichern des Downloads: {e}"))?;
        downloaded += n as u64;

        if downloaded - last_emitted_bytes >= 65_536 || total.map(|t| downloaded >= t).unwrap_or(false)
        {
            last_emitted_bytes = downloaded;
            let percent = total.and_then(|t| {
                if t > 0 {
                    Some(((downloaded.saturating_mul(100)) / t).min(100) as u8)
                } else {
                    None
                }
            });
            let _ = app.emit(
                "update-download-progress",
                UpdateProgress {
                    downloaded,
                    total,
                    percent,
                },
            );
        }
    }

    file.flush().map_err(|e| e.to_string())?;
    drop(file);

    if header_filled < 2 || &header_bytes != b"MZ" {
        let _ = fs::remove_file(&part_path);
        return Err(
            "Heruntergeladene Datei ist kein gültiger Windows-Installer (.exe).".to_string(),
        );
    }

    if final_path.exists() {
        let _ = fs::remove_file(&final_path);
    }
    fs::rename(&part_path, &final_path)
        .map_err(|e| format!("Installer konnte nicht bereitgestellt werden: {e}"))?;

    let _ = app.emit(
        "update-download-progress",
        UpdateProgress {
            downloaded,
            total: total.or(Some(downloaded)),
            percent: Some(100),
        },
    );

    crate::logging::append(
        app,
        "INFO",
        &format!("Update heruntergeladen: {}", final_path.display()),
    );

    #[cfg(target_os = "windows")]
    {
        Command::new(&final_path)
            .spawn()
            .map_err(|e| format!("Installer konnte nicht gestartet werden: {e}"))?;
        crate::logging::append(app, "INFO", "Windows-Installer gestartet, beende Anwendung.");
        app.exit(0);
        return Ok("Installer wurde gestartet.".to_string());
    }

    #[cfg(not(target_os = "windows"))]
    {
        Ok(format!(
            "Installer heruntergeladen unter: {}",
            final_path.display()
        ))
    }
}

pub fn open_release_page(url: &str) -> Result<(), String> {
    validate_release_url(url)?;
    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .spawn()
            .map_err(|e| format!("Browser konnte nicht geöffnet werden: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Browser konnte nicht geöffnet werden: {e}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("Browser konnte nicht geöffnet werden: {e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn semver_parsing_and_comparison() {
        assert_eq!(parse_semver("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse_semver("0.10.3-beta.1"), Some((0, 10, 3)));
        assert_eq!(parse_semver("1.2"), Some((1, 2, 0)));
        assert_eq!(parse_semver("invalid"), None);

        assert!(is_newer_version("0.2.0", "v0.3.0"));
        assert!(is_newer_version("0.2.0", "v0.10.0"));
        assert!(is_newer_version("0.3.0", "1.0.0"));
        assert!(!is_newer_version("0.3.0", "v0.3.0"));
        assert!(!is_newer_version("0.3.0", "v0.2.9"));
    }

    #[test]
    fn parses_github_release_with_nsis_asset() {
        let payload = json!({
            "tag_name": "v0.4.0",
            "name": "Gideon's LokDok v0.4.0",
            "body": "Neue Features und Bugfixes",
            "html_url": "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/tag/v0.4.0",
            "published_at": "2026-12-28T22:00:00Z",
            "assets": [
                {
                    "name": "LokDok_0.4.0_x64-setup.exe",
                    "size": 5246140,
                    "browser_download_url": "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/v0.4.0/LokDok_0.4.0_x64-setup.exe"
                }
            ]
        });

        let info = parse_github_release(&payload, "0.3.0").unwrap();
        assert!(info.update_available);
        assert_eq!(info.latest_version, "0.4.0");
        assert_eq!(
            info.installer_name.as_deref(),
            Some("LokDok_0.4.0_x64-setup.exe")
        );
        assert_eq!(info.installer_size, Some(5246140));
    }

    #[test]
    fn url_and_filename_validation_rejects_untrusted_inputs() {
        assert!(validate_download_url(
            "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/v0.3.0/LokDok_0.3.0_x64-setup.exe"
        )
        .is_ok());
        assert!(validate_download_url("https://evil.example.com/setup.exe").is_err());
        assert!(validate_download_url(
            "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/download/../evil.exe"
        )
        .is_err());

        assert!(validate_release_url(
            "https://github.com/gschmalzhaf-cell/Gideon-s-LokDok/releases/tag/v0.3.0"
        )
        .is_ok());
        assert!(validate_release_url("https://evil.example.com/releases").is_err());

        assert!(sanitize_installer_name("LokDok_0.3.0_x64-setup.exe").is_ok());
        assert!(sanitize_installer_name("../evil.exe").is_err());
        assert!(sanitize_installer_name("script.bat").is_err());
    }
}
