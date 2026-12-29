use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::ocr;

pub const MAX_TEXT_PREVIEW_BYTES: u64 = 2 * 1024 * 1024; // 2 MB
pub const MAX_BINARY_PREVIEW_BYTES: u64 = 25 * 1024 * 1024; // 25 MB

const BASE64_TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

#[derive(Debug, Clone, Serialize)]
pub struct DocumentPreview {
    pub name: String,
    pub kind: String,
    pub mime_type: String,
    pub size: u64,
    pub text_content: Option<String>,
    pub data_base64: Option<String>,
    pub too_large: bool,
    pub extracted_text: String,
    pub file_path: String,
}

pub fn encode_base64(input: &[u8]) -> String {
    if input.is_empty() {
        return String::new();
    }
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(BASE64_TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(BASE64_TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(BASE64_TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(BASE64_TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn mime_type_for_path(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .as_deref()
    {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("tif") | Some("tiff") => "image/tiff",
        Some("bmp") => "image/bmp",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("pdf") => "application/pdf",
        Some("txt") => "text/plain",
        Some("md") | Some("markdown") => "text/markdown",
        _ => "application/octet-stream",
    }
}

fn strip_windows_verbatim_prefix(path: &Path) -> PathBuf {
    #[cfg(target_os = "windows")]
    {
        let raw = path.to_string_lossy();
        if let Some(stripped) = raw.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{stripped}"));
        }
        if let Some(stripped) = raw.strip_prefix(r"\\?\") {
            return PathBuf::from(stripped);
        }
    }
    path.to_path_buf()
}

pub fn validate_path_in_dir(ablage_dir: &Path, candidate: &Path) -> Result<PathBuf, String> {
    if !ablage_dir.is_dir() {
        return Err(format!(
            "Ablageordner existiert nicht: {}",
            ablage_dir.display()
        ));
    }
    let canon_dir = fs::canonicalize(ablage_dir)
        .map_err(|e| format!("Ablageordner konnte nicht aufgelöst werden: {e}"))?;
    if !candidate.exists() {
        return Err(format!(
            "Datei im Ablageordner nicht gefunden: {}",
            candidate
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| candidate.display().to_string())
        ));
    }
    let canon_file = fs::canonicalize(candidate)
        .map_err(|e| format!("Dateipfad konnte nicht aufgelöst werden: {e}"))?;
    if !canon_file.starts_with(&canon_dir) {
        return Err("Zugriff verweigert: Datei liegt außerhalb des Ablageordners.".to_string());
    }
    if !canon_file.is_file() {
        return Err("Ausgewählter Pfad ist keine reguläre Datei.".to_string());
    }
    Ok(canon_file)
}

pub fn resolve_document_path(ablage_dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.contains('\0')
        || name == "."
        || name == ".."
    {
        return Err("Ungültiger Dateiname.".to_string());
    }
    let candidate = ablage_dir.join(name);
    validate_path_in_dir(ablage_dir, &candidate)
}

fn load_preview_with_limits(
    ablage_dir: &Path,
    name: &str,
    extracted_text: String,
    max_text_bytes: u64,
    max_binary_bytes: u64,
) -> Result<DocumentPreview, String> {
    let canon_path = resolve_document_path(ablage_dir, name)?;
    let metadata = fs::metadata(&canon_path)
        .map_err(|e| format!("Dateimetadaten konnten nicht gelesen werden: {e}"))?;
    let size = metadata.len();
    let kind = ocr::kind_of(&canon_path).to_string();
    let mime_type = mime_type_for_path(&canon_path).to_string();
    let display_path = strip_windows_verbatim_prefix(&canon_path)
        .to_string_lossy()
        .to_string();

    let (text_content, data_base64, too_large) = match kind.as_str() {
        "text" => {
            if size > max_text_bytes {
                (None, None, true)
            } else {
                let bytes = fs::read(&canon_path)
                    .map_err(|e| format!("Textdatei konnte nicht gelesen werden: {e}"))?;
                let content = String::from_utf8_lossy(&bytes).into_owned();
                (Some(content), None, false)
            }
        }
        "bild" | "pdf" => {
            if size > max_binary_bytes {
                (None, None, true)
            } else {
                let bytes = fs::read(&canon_path)
                    .map_err(|e| format!("Datei konnte nicht gelesen werden: {e}"))?;
                let encoded = encode_base64(&bytes);
                (None, Some(encoded), false)
            }
        }
        _ => (None, None, false),
    };

    Ok(DocumentPreview {
        name: name.to_string(),
        kind,
        mime_type,
        size,
        text_content,
        data_base64,
        too_large,
        extracted_text,
        file_path: display_path,
    })
}

pub fn load_preview(
    ablage_dir: &Path,
    name: &str,
    extracted_text: String,
) -> Result<DocumentPreview, String> {
    load_preview_with_limits(
        ablage_dir,
        name,
        extracted_text,
        MAX_TEXT_PREVIEW_BYTES,
        MAX_BINARY_PREVIEW_BYTES,
    )
}

pub fn open_document_external(path: &Path) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("Datei existiert nicht: {}", path.display()));
    }
    let clean_path = strip_windows_verbatim_prefix(path);

    #[cfg(target_os = "windows")]
    {
        Command::new("rundll32")
            .arg("url.dll,FileProtocolHandler")
            .arg(&clean_path)
            .spawn()
            .map_err(|e| format!("Datei konnte nicht im Standardprogramm geöffnet werden: {e}"))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    {
        Command::new("open")
            .arg(&clean_path)
            .spawn()
            .map_err(|e| format!("Datei konnte nicht im Standardprogramm geöffnet werden: {e}"))?;
        return Ok(());
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        Command::new("xdg-open")
            .arg(&clean_path)
            .spawn()
            .map_err(|e| format!("Datei konnte nicht im Standardprogramm geöffnet werden: {e}"))?;
        Ok(())
    }
}

pub fn open_document_external_in_dir(ablage_dir: &Path, name: &str) -> Result<PathBuf, String> {
    let validated = resolve_document_path(ablage_dir, name)?;
    open_document_external(&validated)?;
    Ok(strip_windows_verbatim_prefix(&validated))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lokdok-viewer-test-{label}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn base64_encoding_matches_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foob"), "Zm9vYg==");
        assert_eq!(encode_base64(b"fooba"), "Zm9vYmE=");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode_base64(&[0x00, 0xff, 0x80, 0x7f]), "AP+Afw==");
    }

    #[test]
    fn mime_detection_covers_supported_extensions() {
        assert_eq!(mime_type_for_path(Path::new("scan.png")), "image/png");
        assert_eq!(mime_type_for_path(Path::new("SCAN.PNG")), "image/png");
        assert_eq!(mime_type_for_path(Path::new("foto.jpg")), "image/jpeg");
        assert_eq!(mime_type_for_path(Path::new("foto.JPEG")), "image/jpeg");
        assert_eq!(mime_type_for_path(Path::new("fax.tif")), "image/tiff");
        assert_eq!(mime_type_for_path(Path::new("fax.TIFF")), "image/tiff");
        assert_eq!(mime_type_for_path(Path::new("bild.bmp")), "image/bmp");
        assert_eq!(
            mime_type_for_path(Path::new("vertrag.pdf")),
            "application/pdf"
        );
        assert_eq!(mime_type_for_path(Path::new("notiz.txt")), "text/plain");
        assert_eq!(mime_type_for_path(Path::new("doku.MD")), "text/markdown");
        assert_eq!(
            mime_type_for_path(Path::new("archiv.bin")),
            "application/octet-stream"
        );
        assert_eq!(
            mime_type_for_path(Path::new("ohne_endung")),
            "application/octet-stream"
        );
    }

    #[test]
    fn text_preview_loads_utf8_and_enforces_size_guard() {
        let dir = temp_dir("text-preview");
        let note = dir.join("notiz.txt");
        fs::write(&note, "Hallo Welt – Ümlaute €").unwrap();

        let preview = load_preview(&dir, "notiz.txt", "Hallo Welt – Ümlaute €".into()).unwrap();
        assert_eq!(preview.name, "notiz.txt");
        assert_eq!(preview.kind, "text");
        assert_eq!(preview.mime_type, "text/plain");
        assert!(!preview.too_large);
        assert_eq!(
            preview.text_content.as_deref(),
            Some("Hallo Welt – Ümlaute €")
        );
        assert!(preview.data_base64.is_none());
        assert_eq!(preview.extracted_text, "Hallo Welt – Ümlaute €");

        // Size guard for text > limit
        let big = dir.join("gross.md");
        fs::write(&big, vec![b'A'; 128]).unwrap();
        let guarded = load_preview_with_limits(&dir, "gross.md", String::new(), 64, 1024).unwrap();
        assert_eq!(guarded.kind, "text");
        assert_eq!(guarded.mime_type, "text/markdown");
        assert!(guarded.too_large);
        assert!(guarded.text_content.is_none());
        assert_eq!(guarded.size, 128);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn binary_preview_encodes_image_and_pdf_and_enforces_size_guard() {
        let dir = temp_dir("binary-preview");
        let png_bytes: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
        fs::write(dir.join("beleg.png"), png_bytes).unwrap();
        fs::write(dir.join("rechnung.pdf"), b"%PDF-1.4\n").unwrap();

        let img_preview = load_preview(&dir, "beleg.png", "Erkannter OCR Text".into()).unwrap();
        assert_eq!(img_preview.kind, "bild");
        assert_eq!(img_preview.mime_type, "image/png");
        assert!(!img_preview.too_large);
        assert!(img_preview.text_content.is_none());
        assert_eq!(
            img_preview.data_base64.as_deref(),
            Some(encode_base64(&png_bytes).as_str())
        );
        assert_eq!(img_preview.extracted_text, "Erkannter OCR Text");

        let pdf_preview = load_preview(&dir, "rechnung.pdf", String::new()).unwrap();
        assert_eq!(pdf_preview.kind, "pdf");
        assert_eq!(pdf_preview.mime_type, "application/pdf");
        assert!(!pdf_preview.too_large);
        assert_eq!(
            pdf_preview.data_base64.as_deref(),
            Some(encode_base64(b"%PDF-1.4\n").as_str())
        );

        let large_pdf =
            load_preview_with_limits(&dir, "rechnung.pdf", String::new(), 1024, 4).unwrap();
        assert!(large_pdf.too_large);
        assert!(large_pdf.data_base64.is_none());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_path_traversal_and_outside_symlinks() {
        let base = temp_dir("security");
        let ablage = base.join("ablage");
        fs::create_dir_all(&ablage).unwrap();
        let outside = base.join("geheim.txt");
        fs::write(&outside, "secret").unwrap();

        assert!(resolve_document_path(&ablage, "").is_err());
        assert!(resolve_document_path(&ablage, ".").is_err());
        assert!(resolve_document_path(&ablage, "..").is_err());
        assert!(resolve_document_path(&ablage, "../geheim.txt").is_err());
        assert!(resolve_document_path(&ablage, r"..\geheim.txt").is_err());
        assert!(resolve_document_path(&ablage, "sub/file.txt").is_err());
        assert!(validate_path_in_dir(&ablage, &outside).is_err());

        #[cfg(unix)]
        {
            let link = ablage.join("escape.txt");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            let err = resolve_document_path(&ablage, "escape.txt").unwrap_err();
            assert!(err.contains("außerhalb"));
        }

        let _ = fs::remove_dir_all(&base);
    }
}
