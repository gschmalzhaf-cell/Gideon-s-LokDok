use std::fs;
use std::path::Path;
use std::process::Command;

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
    match kind {
        "text" => match fs::read_to_string(path) {
            Ok(content) => (content, "erledigt".to_string()),
            Err(e) => (String::new(), format!("fehler: {e}")),
        },
        "bild" => ocr_image(path),
        _ => (String::new(), "uebersprungen".to_string()),
    }
}

fn ocr_image(path: &Path) -> (String, String) {
    let output = Command::new("tesseract")
        .arg(path)
        .arg("stdout")
        .arg("-l")
        .arg("deu+eng")
        .output();
    match output {
        Ok(out) if out.status.success() => (
            String::from_utf8_lossy(&out.stdout).to_string(),
            "erledigt".to_string(),
        ),
        Ok(out) => (
            String::new(),
            format!("fehler: {}", String::from_utf8_lossy(&out.stderr).trim()),
        ),
        Err(e) => (
            String::new(),
            format!("fehler: tesseract nicht verfügbar ({e})"),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
