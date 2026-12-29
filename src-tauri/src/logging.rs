use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

pub const LOG_FILE_NAME: &str = "lokdok.log";
const LEGACY_LOG_FILE_NAME: &str = "loklok.log";
const REDACTED: &str = "[REDACTED]";

static LOG_DIR: OnceLock<PathBuf> = OnceLock::new();

pub fn init_dir(dir: PathBuf) {
    let _ = LOG_DIR.set(dir);
}

fn remember_app_dir(app: &tauri::AppHandle) -> Option<PathBuf> {
    let dir = app.path().app_data_dir().ok()?;
    let _ = LOG_DIR.set(dir.clone());
    Some(dir)
}

fn sanitize_line(message: &str) -> String {
    let single_line = message
        .replace('\r', " ")
        .replace('\n', " ");
    redact_secrets(single_line.trim())
}

pub fn append_to_dir(dir: &Path, level: &str, message: &str) {
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let file = dir.join(LOG_FILE_NAME);
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let clean = sanitize_line(message);
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(file) {
        let _ = writeln!(f, "[{timestamp}] [{level}] {clean}");
    }
}

pub fn append(app: &tauri::AppHandle, level: &str, message: &str) {
    let Some(dir) = remember_app_dir(app) else {
        return;
    };
    append_to_dir(&dir, level, message);
}

pub fn append_global(level: &str, message: &str) {
    if let Some(dir) = LOG_DIR.get() {
        append_to_dir(dir, level, message);
    }
}

pub fn read_recent_from_dir(dir: &Path, max_lines: usize) -> Vec<String> {
    if max_lines == 0 {
        return Vec::new();
    }
    let mut all_lines = Vec::new();
    // Read legacy log first so chronological order is preserved across upgrades.
    for file_name in [LEGACY_LOG_FILE_NAME, LOG_FILE_NAME] {
        let path = dir.join(file_name);
        if let Ok(content) = fs::read_to_string(&path) {
            for line in content.lines() {
                let trimmed = line.trim();
                if !trimmed.is_empty() {
                    all_lines.push(redact_secrets(trimmed));
                }
            }
        }
    }
    let start = all_lines.len().saturating_sub(max_lines);
    all_lines.split_off(start)
}

pub fn read_recent(app: &tauri::AppHandle, max_lines: usize) -> Vec<String> {
    let Some(dir) = remember_app_dir(app) else {
        return Vec::new();
    };
    read_recent_from_dir(&dir, max_lines)
}

fn is_word_byte(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn is_token_delimiter(b: u8) -> bool {
    b.is_ascii_whitespace()
        || matches!(b, b'"' | b'\'' | b',' | b'}' | b']' | b')' | b';' | b'&')
}

fn redact_bearer_tokens(input: &str) -> String {
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        if i + 7 <= len
            && (i == 0 || !is_word_byte(bytes[i - 1]))
            && bytes[i..i + 6].eq_ignore_ascii_case(b"bearer")
            && bytes[i + 6].is_ascii_whitespace()
        {
            out.push_str(&input[i..i + 6]);
            i += 6;
            while i < len && bytes[i].is_ascii_whitespace() {
                out.push(bytes[i] as char);
                i += 1;
            }
            let tok_start = i;
            if input[tok_start..].starts_with(REDACTED) {
                i += REDACTED.len();
                out.push_str(REDACTED);
                continue;
            }
            while i < len && !is_token_delimiter(bytes[i]) {
                i += 1;
            }
            if i > tok_start {
                out.push_str(REDACTED);
            }
            continue;
        }
        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

fn redact_key_value_secrets(input: &str) -> String {
    const KEYS: [&[u8]; 6] = [
        b"mistral_api_key",
        b"x-api-key",
        b"api_key",
        b"api-key",
        b"apikey",
        b"authorization",
    ];
    let bytes = input.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len);
    let mut i = 0;

    while i < len {
        let mut matched_key_len = None;
        if i == 0 || !is_word_byte(bytes[i - 1]) {
            for key in KEYS {
                let klen = key.len();
                if i + klen <= len
                    && bytes[i..i + klen].eq_ignore_ascii_case(key)
                    && (i + klen == len || !is_word_byte(bytes[i + klen]))
                {
                    matched_key_len = Some(klen);
                    break;
                }
            }
        }

        if let Some(klen) = matched_key_len {
            let mut j = i + klen;
            // Optional closing quote around JSON key name
            if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                j += 1;
            }
            while j < len && bytes[j] == b' ' {
                j += 1;
            }
            if j < len && (bytes[j] == b':' || bytes[j] == b'=') {
                j += 1;
                while j < len && bytes[j] == b' ' {
                    j += 1;
                }
                let quote = if j < len && (bytes[j] == b'"' || bytes[j] == b'\'') {
                    let q = bytes[j];
                    j += 1;
                    Some(q)
                } else {
                    None
                };
                // Preserve "Bearer " prefix if already present
                if j + 7 <= len
                    && bytes[j..j + 6].eq_ignore_ascii_case(b"bearer")
                    && bytes[j + 6] == b' '
                {
                    j += 7;
                    while j < len && bytes[j] == b' ' {
                        j += 1;
                    }
                }
                let val_start = j;
                if let Some(q) = quote {
                    while j < len && bytes[j] != q {
                        j += 1;
                    }
                } else if input[val_start..].starts_with(REDACTED) {
                    j += REDACTED.len();
                } else {
                    while j < len && !is_token_delimiter(bytes[j]) {
                        j += 1;
                    }
                }
                let val = &input[val_start..j];
                let should_skip = val.is_empty()
                    || val.eq_ignore_ascii_case("null")
                    || val.eq_ignore_ascii_case("none")
                    || val.eq_ignore_ascii_case("true")
                    || val.eq_ignore_ascii_case("false")
                    || val == REDACTED;
                out.push_str(&input[i..val_start]);
                if should_skip {
                    out.push_str(val);
                } else {
                    out.push_str(REDACTED);
                }
                i = j;
                continue;
            }
        }

        let ch = input[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

pub fn redact_secrets(input: &str) -> String {
    let step1 = redact_bearer_tokens(input);
    redact_key_value_secrets(&step1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lokdok-log-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn redacts_bearer_and_api_key_patterns() {
        let auth = redact_secrets("Authorization: Bearer sk-secret-12345 failed");
        assert_eq!(auth, "Authorization: Bearer [REDACTED] failed");
        assert_eq!(redact_secrets(&auth), auth);

        assert_eq!(
            redact_secrets("{\"mistral_api_key\": \"abcXYZ987\", \"ok\": true}"),
            "{\"mistral_api_key\": \"[REDACTED]\", \"ok\": true}"
        );
        assert_eq!(
            redact_secrets("url?api_key=my_secret_token&model=small"),
            "url?api_key=[REDACTED]&model=small"
        );
        assert_eq!(
            redact_secrets("Ümlaute bleiben erhalten: Büro & Rechnung"),
            "Ümlaute bleiben erhalten: Büro & Rechnung"
        );
    }

    #[test]
    fn reads_legacy_and_unified_logs_with_limit_and_redaction() {
        let dir = temp_dir("read-recent");
        fs::write(
            dir.join(LEGACY_LOG_FILE_NAME),
            "[1] [INFO] Alt 1\n[2] [ERROR] Header Bearer supersecret999\n",
        )
        .unwrap();
        append_to_dir(&dir, "INFO", "Neu 1 mit api_key=geheim123");
        append_to_dir(&dir, "WARN", "Neu 2\nZeilenumbruch");

        assert!(dir.join(LOG_FILE_NAME).is_file());

        let all = read_recent_from_dir(&dir, 10);
        assert_eq!(all.len(), 4);
        assert!(all[0].contains("Alt 1"));
        assert!(all[1].contains("Bearer [REDACTED]"));
        assert!(!all[1].contains("supersecret999"));
        assert!(all[2].contains("api_key=[REDACTED]"));
        assert!(!all[2].contains("geheim123"));
        assert!(all[3].contains("Neu 2 Zeilenumbruch"));

        let last_two = read_recent_from_dir(&dir, 2);
        assert_eq!(last_two.len(), 2);
        assert!(last_two[0].contains("Neu 1"));
        assert!(last_two[1].contains("Neu 2"));

        let _ = fs::remove_dir_all(&dir);
    }
}
