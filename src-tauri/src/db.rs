use rusqlite::{params, Connection, Row};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

use crate::ocr;

const INFO_COLS: &str = "name, size, modified, kind, ocr_status, tags, summary, \
    LENGTH(TRIM(text, ' ' || char(9) || char(10) || char(13) || char(12))), \
    SUBSTR(TRIM(text, ' ' || char(9) || char(10) || char(13) || char(12)), 1, 200), \
    doc_type, topic, sender_company, recipient, order_ref, invoice_ref, \
    amount_display, amount_cents, currency, iban, doc_date";
const FTS_EXPECTED_COLS: [&str; 10] = [
    "name",
    "text",
    "tags",
    "summary",
    "doc_type",
    "topic",
    "sender_company",
    "recipient",
    "order_ref",
    "invoice_ref",
];
pub const MAX_RETRIES: i64 = 3;
const PREVIEW_MAX_CHARS: usize = 180;

#[derive(Debug, Clone, Serialize)]
pub struct DocumentInfo {
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub kind: String,
    pub ocr_status: String,
    pub tags: String,
    pub summary: String,
    pub text_len: usize,
    pub text_preview: String,
    pub doc_type: String,
    pub topic: String,
    pub sender_company: String,
    pub recipient: String,
    pub order_ref: String,
    pub invoice_ref: String,
    pub amount_display: String,
    pub amount_cents: Option<i64>,
    pub currency: String,
    pub iban: String,
    pub doc_date: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DocumentAnalysis {
    pub doc_type: String,
    pub topic: String,
    pub sender_company: String,
    pub recipient: String,
    pub order_ref: String,
    pub invoice_ref: String,
    pub amount_display: String,
    pub amount_cents: Option<i64>,
    pub currency: String,
    pub iban: String,
    pub doc_date: String,
    pub tags: String,
    pub summary: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct DocumentMetadataUpdate {
    pub doc_type: String,
    pub topic: String,
    pub sender_company: String,
    pub recipient: String,
    pub order_ref: String,
    pub invoice_ref: String,
    pub amount_display: String,
    pub amount_cents: Option<i64>,
    pub currency: String,
    pub iban: String,
    pub doc_date: String,
    pub tags: Option<String>,
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UnsupportedFormatInfo {
    pub id: i64,
    pub extension: String,
    pub sample_file_name: String,
    pub size: u64,
    pub magic_hex: String,
    pub guessed_mime: String,
    pub count: i64,
    pub first_seen_at: i64,
    pub last_seen_at: i64,
}

#[derive(Debug, Clone, Serialize)]
pub struct StakeholderDocSummary {
    pub name: String,
    pub doc_type: String,
    pub topic: String,
    pub doc_date: String,
    pub amount_display: String,
    pub order_ref: String,
    pub invoice_ref: String,
    pub summary: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct StakeholderProfile {
    pub id: String,
    pub name: String,
    pub roles: Vec<String>,
    pub document_count: usize,
    pub total_amount_cents: i64,
    pub currency: String,
    pub ibans: Vec<String>,
    pub order_refs: Vec<String>,
    pub invoice_refs: Vec<String>,
    pub doc_types: Vec<String>,
    pub topics: Vec<String>,
    pub summary: String,
    pub documents: Vec<StakeholderDocSummary>,
}

#[derive(Debug, Clone)]
pub struct AiTask {
    pub id: i64,
    pub document_path: String,
    pub task: String,
    pub payload: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct AiTaskInfo {
    pub id: i64,
    pub document_name: String,
    pub task: String,
    pub status: String,
    pub retries: i64,
    pub error: Option<String>,
    pub updated_at: i64,
}

#[derive(Debug, Serialize)]
pub struct QueueCounts {
    pub pending: usize,
    pub done: usize,
    pub failed: usize,
}

#[derive(Debug, Serialize)]
pub struct AiStatus {
    pub has_key: bool,
    pub pending: usize,
    pub done: usize,
    pub failed: usize,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn db_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("lokdok.db"))
}

fn table_columns(conn: &Connection, table: &str) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?;
    let mut cols = Vec::new();
    for name in rows {
        cols.push(name.map_err(|e| e.to_string())?);
    }
    Ok(cols)
}

fn ensure_column(conn: &Connection, table: &str, column: &str) -> Result<(), String> {
    let cols = table_columns(conn, table)?;
    if !cols.iter().any(|c| c == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"),
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ensure_int_column(conn: &Connection, table: &str, column: &str) -> Result<(), String> {
    let cols = table_columns(conn, table)?;
    if !cols.iter().any(|c| c == column) {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} INTEGER"),
            [],
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

fn ensure_fts5_schema(conn: &Connection) -> Result<(), String> {
    let existing_cols = table_columns(conn, "documents_fts")?;
    let matches = existing_cols.len() == FTS_EXPECTED_COLS.len()
        && existing_cols
            .iter()
            .zip(FTS_EXPECTED_COLS.iter())
            .all(|(a, b)| a == b);
    if !matches {
        conn.execute_batch(
            "DROP TABLE IF EXISTS documents_fts;
             CREATE VIRTUAL TABLE documents_fts USING fts5(
                 name, text, tags, summary, doc_type, topic,
                 sender_company, recipient, order_ref, invoice_ref
             );
             INSERT INTO documents_fts (
                 rowid, name, text, tags, summary, doc_type, topic,
                 sender_company, recipient, order_ref, invoice_ref
             )
             SELECT id, name, text, tags, summary, doc_type, topic,
                    sender_company, recipient, order_ref, invoice_ref
             FROM documents;",
        )
        .map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub fn sync_fts_row(conn: &Connection, doc_id: i64) -> Result<(), String> {
    conn.execute("DELETE FROM documents_fts WHERE rowid = ?1", params![doc_id])
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO documents_fts (
             rowid, name, text, tags, summary, doc_type, topic,
             sender_company, recipient, order_ref, invoice_ref
         )
         SELECT id, name, text, tags, summary, doc_type, topic,
                sender_company, recipient, order_ref, invoice_ref
         FROM documents WHERE id = ?1",
        params![doc_id],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn open(path: &Path) -> Result<Connection, String> {
    let conn = Connection::open(path).map_err(|e| e.to_string())?;
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS documents (
            id INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            path TEXT NOT NULL UNIQUE,
            size INTEGER NOT NULL,
            modified INTEGER NOT NULL,
            kind TEXT NOT NULL,
            ocr_status TEXT NOT NULL,
            text TEXT NOT NULL DEFAULT '',
            tags TEXT NOT NULL DEFAULT '',
            summary TEXT NOT NULL DEFAULT '',
            doc_type TEXT NOT NULL DEFAULT '',
            topic TEXT NOT NULL DEFAULT '',
            sender_company TEXT NOT NULL DEFAULT '',
            recipient TEXT NOT NULL DEFAULT '',
            order_ref TEXT NOT NULL DEFAULT '',
            invoice_ref TEXT NOT NULL DEFAULT '',
            amount_display TEXT NOT NULL DEFAULT '',
            amount_cents INTEGER,
            currency TEXT NOT NULL DEFAULT '',
            iban TEXT NOT NULL DEFAULT '',
            doc_date TEXT NOT NULL DEFAULT ''
        );
        CREATE TABLE IF NOT EXISTS ai_queue (
            id INTEGER PRIMARY KEY,
            document_path TEXT NOT NULL,
            task TEXT NOT NULL,
            payload TEXT NOT NULL,
            status TEXT NOT NULL,
            result TEXT,
            error TEXT,
            retries INTEGER NOT NULL DEFAULT 0,
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE TABLE IF NOT EXISTS unsupported_formats (
            id INTEGER PRIMARY KEY,
            extension TEXT NOT NULL UNIQUE,
            sample_file_name TEXT NOT NULL,
            size INTEGER NOT NULL,
            magic_hex TEXT NOT NULL,
            guessed_mime TEXT NOT NULL,
            count INTEGER NOT NULL DEFAULT 1,
            first_seen_at INTEGER NOT NULL,
            last_seen_at INTEGER NOT NULL
        );",
    )
    .map_err(|e| e.to_string())?;

    for col in [
        "tags",
        "summary",
        "doc_type",
        "topic",
        "sender_company",
        "recipient",
        "order_ref",
        "invoice_ref",
        "amount_display",
        "currency",
        "iban",
        "doc_date",
    ] {
        ensure_column(&conn, "documents", col)?;
    }
    ensure_int_column(&conn, "documents", "amount_cents")?;
    ensure_fts5_schema(&conn)?;

    // Repair legacy rows where Tesseract exited 0 with blank/form-feed-only output.
    conn.execute(
        "UPDATE documents SET ocr_status = 'kein_text' \
         WHERE kind = 'bild' AND ocr_status = 'erledigt' \
           AND TRIM(text, ' ' || char(9) || char(10) || char(13) || char(12)) = ''",
        [],
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

fn format_text_preview(raw_preview: &str, raw_len: usize) -> (usize, String) {
    let collapsed = raw_preview
        .replace('\u{000c}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    if collapsed.is_empty() {
        return (0, String::new());
    }
    let char_count = collapsed.chars().count();
    let preview = if char_count > PREVIEW_MAX_CHARS {
        let mut s: String = collapsed.chars().take(PREVIEW_MAX_CHARS).collect();
        s.push('…');
        s
    } else if raw_len > 200 {
        format!("{collapsed}…")
    } else {
        collapsed
    };
    (raw_len.max(char_count), preview)
}

fn row_to_info(row: &Row) -> rusqlite::Result<DocumentInfo> {
    let raw_len = row.get::<_, i64>(7)?.max(0) as usize;
    let raw_preview: String = row.get(8)?;
    let (text_len, text_preview) = format_text_preview(&raw_preview, raw_len);
    Ok(DocumentInfo {
        name: row.get(0)?,
        size: row.get::<_, i64>(1)? as u64,
        modified: row.get::<_, i64>(2)? as u64,
        kind: row.get(3)?,
        ocr_status: row.get(4)?,
        tags: row.get(5)?,
        summary: row.get(6)?,
        text_len,
        text_preview,
        doc_type: row.get(9)?,
        topic: row.get(10)?,
        sender_company: row.get(11)?,
        recipient: row.get(12)?,
        order_ref: row.get(13)?,
        invoice_ref: row.get(14)?,
        amount_display: row.get(15)?,
        amount_cents: row.get(16)?,
        currency: row.get(17)?,
        iban: row.get(18)?,
        doc_date: row.get(19)?,
    })
}

pub fn baseline_classification(path: &Path, kind: &str) -> (String, String) {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.trim().to_ascii_uppercase())
        .filter(|s| !s.is_empty());
    match kind {
        "bild" => ("Bild / Foto".to_string(), "Bild".to_string()),
        "pdf" => ("PDF-Dokument".to_string(), "PDF".to_string()),
        "text" => ("Textdokument".to_string(), "Text".to_string()),
        _ => {
            let tags = match ext {
                Some(e) => format!("Unbekanntes Format, {e}"),
                None => "Unbekanntes Format".to_string(),
            };
            ("Unbekanntes Format".to_string(), tags)
        }
    }
}

fn normalize_tags(raw: &str) -> String {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out.join(", ")
}

pub fn parse_amount_cents(raw: &str) -> Option<(i64, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    let currency = if upper.contains("EUR") || trimmed.contains('€') {
        "EUR".to_string()
    } else if upper.contains("CHF") {
        "CHF".to_string()
    } else if upper.contains("USD") || trimmed.contains('$') {
        "USD".to_string()
    } else if upper.contains("GBP") || trimmed.contains('£') {
        "GBP".to_string()
    } else {
        String::new()
    };

    // Find first numeric token (optional leading '-')
    let chars: Vec<char> = trimmed.chars().collect();
    let mut idx = 0;
    let mut negative = false;
    while idx < chars.len() {
        if chars[idx] == '-' && idx + 1 < chars.len() && chars[idx + 1].is_ascii_digit() {
            negative = true;
            idx += 1;
            break;
        }
        if chars[idx].is_ascii_digit() {
            break;
        }
        idx += 1;
    }
    if idx >= chars.len() {
        return None;
    }
    let start = idx;
    while idx < chars.len()
        && (chars[idx].is_ascii_digit() || chars[idx] == '.' || chars[idx] == ',')
    {
        idx += 1;
    }
    let token: String = chars[start..idx]
        .iter()
        .collect::<String>()
        .trim_end_matches(['.', ','])
        .to_string();
    if token.is_empty() {
        return None;
    }

    let last_comma = token.rfind(',');
    let last_dot = token.rfind('.');
    let (int_part_raw, frac_part_raw) = match (last_comma, last_dot) {
        (Some(c), Some(d)) => {
            if c > d {
                // German style: 1.234,50
                (token[..c].replace('.', ""), Some(&token[c + 1..]))
            } else {
                // English style: 1,234.50
                (token[..d].replace(',', ""), Some(&token[d + 1..]))
            }
        }
        (Some(c), None) => {
            let after = &token[c + 1..];
            if token.matches(',').count() == 1 && (after.len() == 1 || after.len() == 2) {
                (token[..c].to_string(), Some(after))
            } else {
                (token.replace(',', ""), None)
            }
        }
        (None, Some(d)) => {
            let after = &token[d + 1..];
            if token.matches('.').count() == 1 && (after.len() == 1 || after.len() == 2) {
                (token[..d].to_string(), Some(after))
            } else {
                (token.replace('.', ""), None)
            }
        }
        (None, None) => (token.clone(), None),
    };

    let int_digits: String = int_part_raw
        .chars()
        .filter(|c| c.is_ascii_digit())
        .collect();
    if int_digits.is_empty() {
        return None;
    }
    let euros: i64 = int_digits.parse().ok()?;
    let cents_frac: i64 = match frac_part_raw {
        Some(f) => {
            let digits: String = f.chars().filter(|c| c.is_ascii_digit()).collect();
            match digits.len() {
                0 => 0,
                1 => digits.parse::<i64>().ok()? * 10,
                _ => digits[..2].parse::<i64>().ok()?,
            }
        }
        None => 0,
    };
    let total = euros.checked_mul(100)?.checked_add(cents_frac)?;
    Some((if negative { -total } else { total }, currency))
}

pub fn format_amount_cents(cents: i64, currency: &str) -> String {
    let negative = cents < 0;
    let abs = cents.unsigned_abs();
    let euros = abs / 100;
    let rem = abs % 100;
    let euros_str = euros.to_string();
    let mut grouped = String::with_capacity(euros_str.len() + euros_str.len() / 3);
    for (idx, ch) in euros_str.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    let grouped_euros: String = grouped.chars().rev().collect();
    let sign = if negative { "-" } else { "" };
    let cur = currency.trim();
    if cur.is_empty() {
        format!("{sign}{grouped_euros},{rem:02}")
    } else {
        format!("{sign}{grouped_euros},{rem:02} {cur}")
    }
}

fn resolve_amount_fields(
    amount_display: &str,
    amount_cents: Option<i64>,
    currency: &str,
) -> (String, Option<i64>, String) {
    let trimmed_display = amount_display.trim().to_string();
    let mut resolved_currency = currency.trim().to_ascii_uppercase();
    let mut resolved_cents = amount_cents;

    if let Some((parsed_cents, parsed_cur)) = parse_amount_cents(&trimmed_display) {
        if resolved_cents.is_none() {
            resolved_cents = Some(parsed_cents);
        }
        if resolved_currency.is_empty() && !parsed_cur.is_empty() {
            resolved_currency = parsed_cur;
        }
    }

    let resolved_display = if trimmed_display.is_empty() {
        if let Some(c) = resolved_cents {
            format_amount_cents(c, &resolved_currency)
        } else {
            String::new()
        }
    } else {
        trimmed_display
    };

    (resolved_display, resolved_cents, resolved_currency)
}

pub fn index_file(conn: &Connection, path: &Path) -> Result<DocumentInfo, String> {
    let metadata = fs::metadata(path).map_err(|e| e.to_string())?;
    let modified = metadata
        .modified()
        .map_err(|e| e.to_string())?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_secs();
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_default();
    let kind = ocr::kind_of(path).to_string();
    let (text, status) = ocr::extract_text(path, &kind);
    let (baseline_doc_type, baseline_tags) = baseline_classification(path, &kind);
    let path_str = path.to_string_lossy().to_string();
    conn.execute(
        "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text, tags, doc_type)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT(path) DO UPDATE SET
             name = excluded.name,
             size = excluded.size,
             modified = excluded.modified,
             kind = excluded.kind,
             ocr_status = excluded.ocr_status,
             text = excluded.text,
             tags = CASE WHEN TRIM(documents.tags) = '' THEN excluded.tags ELSE documents.tags END,
             doc_type = CASE WHEN TRIM(documents.doc_type) = '' THEN excluded.doc_type ELSE documents.doc_type END",
        params![
            name,
            path_str,
            metadata.len() as i64,
            modified as i64,
            kind,
            status,
            text,
            baseline_tags,
            baseline_doc_type
        ],
    )
    .map_err(|e| e.to_string())?;
    let id: i64 = conn
        .query_row(
            "SELECT id FROM documents WHERE path = ?1",
            params![path_str],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    sync_fts_row(conn, id)?;
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE id = ?1"),
        params![id],
        row_to_info,
    )
    .map_err(|e| e.to_string())
}

fn normalize_path_key(path: &str) -> String {
    let trimmed = path.trim();
    let without_prefix = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix("//?/"))
        .unwrap_or(trimmed);
    let mut normalized = String::with_capacity(without_prefix.len());
    let mut prev_slash = false;
    for ch in without_prefix.chars() {
        let c = if ch == '\\' { '/' } else { ch };
        if c == '/' {
            if !prev_slash {
                normalized.push('/');
                prev_slash = true;
            }
        } else {
            prev_slash = false;
            for lower in c.to_lowercase() {
                normalized.push(lower);
            }
        }
    }
    if normalized.len() > 1 && normalized.ends_with('/') {
        normalized.pop();
    }
    normalized
}

fn resolve_doc_id_by_path(conn: &Connection, path: &str) -> Result<i64, String> {
    if let Ok(id) = conn.query_row(
        "SELECT id FROM documents WHERE path = ?1",
        params![path],
        |r| r.get::<_, i64>(0),
    ) {
        return Ok(id);
    }
    let target = normalize_path_key(path);
    let mut stmt = conn
        .prepare("SELECT id, path FROM documents")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (id, stored_path) = row.map_err(|e| e.to_string())?;
        if normalize_path_key(&stored_path) == target {
            return Ok(id);
        }
    }
    Err("Dokument nicht im Index gefunden.".to_string())
}

pub fn get_document_by_path(conn: &Connection, path: &str) -> Result<DocumentInfo, String> {
    let id = resolve_doc_id_by_path(conn, path)?;
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE id = ?1"),
        params![id],
        row_to_info,
    )
    .map_err(|e| e.to_string())
}

pub fn text_of(conn: &Connection, path: &str) -> Result<String, String> {
    if let Ok(text) = conn.query_row(
        "SELECT text FROM documents WHERE path = ?1",
        params![path],
        |r| r.get::<_, String>(0),
    ) {
        return Ok(text);
    }
    let target = normalize_path_key(path);
    let mut stmt = conn
        .prepare("SELECT path, text FROM documents")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .map_err(|e| e.to_string())?;
    for row in rows {
        let (stored_path, text) = row.map_err(|e| e.to_string())?;
        if normalize_path_key(&stored_path) == target {
            return Ok(text);
        }
    }
    Err("Dokument nicht im Index gefunden.".to_string())
}

pub fn text_by_path_or_name(conn: &Connection, path: &str, name: &str) -> Result<String, String> {
    if !path.trim().is_empty() {
        if let Ok(text) = text_of(conn, path) {
            return Ok(text);
        }
    }
    if !name.trim().is_empty() {
        if let Ok(text) = conn.query_row(
            "SELECT text FROM documents WHERE name = ?1 ORDER BY modified DESC LIMIT 1",
            params![name],
            |r| r.get::<_, String>(0),
        ) {
            return Ok(text);
        }
        if let Ok(text) = conn.query_row(
            "SELECT text FROM documents WHERE LOWER(name) = LOWER(?1) ORDER BY modified DESC LIMIT 1",
            params![name],
            |r| r.get::<_, String>(0),
        ) {
            return Ok(text);
        }
    }
    Err(format!("Dokument '{name}' wurde nicht im Index gefunden."))
}

pub fn list(conn: &Connection) -> Result<Vec<DocumentInfo>, String> {
    let mut stmt = conn
        .prepare(&format!("SELECT {INFO_COLS} FROM documents ORDER BY name"))
        .map_err(|e| e.to_string())?;
    let rows = stmt.query_map([], row_to_info).map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn search(conn: &Connection, query: &str) -> Result<Vec<DocumentInfo>, String> {
    let terms: Vec<String> = query
        .split_whitespace()
        .map(|t| format!("\"{}\"", t.replace('"', "")))
        .filter(|t| t.len() > 2)
        .collect();
    if terms.is_empty() {
        return list(conn);
    }
    let match_query = terms.join(" AND ");
    let sql = format!(
        "SELECT {INFO_COLS} FROM documents WHERE id IN \
         (SELECT rowid FROM documents_fts WHERE documents_fts MATCH ?1) ORDER BY name"
    );
    let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![match_query], row_to_info)
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn apply_analysis(
    conn: &Connection,
    document_path: &str,
    analysis: &DocumentAnalysis,
) -> Result<DocumentInfo, String> {
    let id = resolve_doc_id_by_path(conn, document_path)?;
    let (existing_tags, existing_doc_type, existing_summary): (String, String, String) = conn
        .query_row(
            "SELECT tags, doc_type, summary FROM documents WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .map_err(|e| e.to_string())?;

    let cleaned_tags = normalize_tags(&analysis.tags);
    let final_tags = if cleaned_tags.is_empty() {
        existing_tags
    } else {
        cleaned_tags
    };
    let final_doc_type = if analysis.doc_type.trim().is_empty() {
        existing_doc_type
    } else {
        analysis.doc_type.trim().to_string()
    };
    let final_summary = if analysis.summary.trim().is_empty() {
        existing_summary
    } else {
        analysis.summary.trim().to_string()
    };
    let (amount_display, amount_cents, currency) = resolve_amount_fields(
        &analysis.amount_display,
        analysis.amount_cents,
        &analysis.currency,
    );
    let iban = analysis.iban.trim().to_ascii_uppercase();

    conn.execute(
        "UPDATE documents SET
             doc_type = ?2,
             topic = ?3,
             sender_company = ?4,
             recipient = ?5,
             order_ref = ?6,
             invoice_ref = ?7,
             amount_display = ?8,
             amount_cents = ?9,
             currency = ?10,
             iban = ?11,
             doc_date = ?12,
             tags = ?13,
             summary = ?14
         WHERE id = ?1",
        params![
            id,
            final_doc_type,
            analysis.topic.trim(),
            analysis.sender_company.trim(),
            analysis.recipient.trim(),
            analysis.order_ref.trim(),
            analysis.invoice_ref.trim(),
            amount_display,
            amount_cents,
            currency,
            iban,
            analysis.doc_date.trim(),
            final_tags,
            final_summary
        ],
    )
    .map_err(|e| e.to_string())?;
    sync_fts_row(conn, id)?;
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE id = ?1"),
        params![id],
        row_to_info,
    )
    .map_err(|e| e.to_string())
}

pub fn update_metadata(
    conn: &Connection,
    path: &str,
    update: &DocumentMetadataUpdate,
) -> Result<DocumentInfo, String> {
    let id = resolve_doc_id_by_path(conn, path)?;
    let (existing_tags, existing_summary): (String, String) = conn
        .query_row(
            "SELECT tags, summary FROM documents WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .map_err(|e| e.to_string())?;

    let final_tags = match &update.tags {
        Some(t) => normalize_tags(t),
        None => existing_tags,
    };
    let final_summary = match &update.summary {
        Some(s) => s.trim().to_string(),
        None => existing_summary,
    };
    let (amount_display, amount_cents, currency) = resolve_amount_fields(
        &update.amount_display,
        update.amount_cents,
        &update.currency,
    );
    let iban = update.iban.trim().to_ascii_uppercase();

    conn.execute(
        "UPDATE documents SET
             doc_type = ?2,
             topic = ?3,
             sender_company = ?4,
             recipient = ?5,
             order_ref = ?6,
             invoice_ref = ?7,
             amount_display = ?8,
             amount_cents = ?9,
             currency = ?10,
             iban = ?11,
             doc_date = ?12,
             tags = ?13,
             summary = ?14
         WHERE id = ?1",
        params![
            id,
            update.doc_type.trim(),
            update.topic.trim(),
            update.sender_company.trim(),
            update.recipient.trim(),
            update.order_ref.trim(),
            update.invoice_ref.trim(),
            amount_display,
            amount_cents,
            currency,
            iban,
            update.doc_date.trim(),
            final_tags,
            final_summary
        ],
    )
    .map_err(|e| e.to_string())?;
    sync_fts_row(conn, id)?;
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE id = ?1"),
        params![id],
        row_to_info,
    )
    .map_err(|e| e.to_string())
}

#[allow(dead_code)]
pub fn enqueue_ai_tasks(
    conn: &Connection,
    document_path: &str,
    text: &str,
) -> Result<usize, String> {
    if text.trim().is_empty() {
        return Ok(0);
    }
    let mut inserted = 0;
    for task in ["tags", "summary"] {
        let existing: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM ai_queue WHERE document_path = ?1 AND task = ?2 \
                 AND status IN ('ausstehend', 'laeuft')",
                params![document_path, task],
                |r| r.get(0),
            )
            .map_err(|e| e.to_string())?;
        if existing > 0 {
            continue;
        }
        conn.execute(
            "INSERT INTO ai_queue (document_path, task, payload, status, created_at, updated_at) \
             VALUES (?1, ?2, ?3, 'ausstehend', ?4, ?4)",
            params![document_path, task, text, now_secs()],
        )
        .map_err(|e| e.to_string())?;
        inserted += 1;
    }
    Ok(inserted)
}

pub fn enqueue_analysis_task(
    conn: &Connection,
    document_path: &str,
    _kind: &str,
    text: &str,
) -> Result<usize, String> {
    let existing: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ai_queue WHERE document_path = ?1 AND task = 'analyze' \
             AND status IN ('ausstehend', 'laeuft')",
            params![document_path],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    if existing > 0 {
        conn.execute(
            "UPDATE ai_queue SET payload = ?2, updated_at = ?3 \
             WHERE document_path = ?1 AND task = 'analyze' AND status = 'ausstehend'",
            params![document_path, text, now_secs()],
        )
        .map_err(|e| e.to_string())?;
        return Ok(0);
    }
    conn.execute(
        "INSERT INTO ai_queue (document_path, task, payload, status, created_at, updated_at) \
         VALUES (?1, 'analyze', ?2, 'ausstehend', ?3, ?3)",
        params![document_path, text, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    Ok(1)
}

pub fn enqueue_reanalyze_all(conn: &Connection) -> Result<usize, String> {
    let mut stmt = conn
        .prepare("SELECT path, kind, text FROM documents ORDER BY id")
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(|e| e.to_string())?;
    let mut docs = Vec::new();
    for row in rows {
        docs.push(row.map_err(|e| e.to_string())?);
    }
    drop(stmt);

    let mut total = 0;
    for (path, kind, text) in docs {
        total += enqueue_analysis_task(conn, &path, &kind, &text)?;
    }
    Ok(total)
}

pub fn pending_tasks(conn: &Connection) -> Result<Vec<AiTask>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, document_path, task, payload FROM ai_queue \
             WHERE status = 'ausstehend' ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(AiTask {
                id: r.get(0)?,
                document_path: r.get(1)?,
                task: r.get(2)?,
                payload: r.get(3)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

pub fn mark_running(conn: &Connection, id: i64) -> Result<(), String> {
    conn.execute(
        "UPDATE ai_queue SET status = 'laeuft', updated_at = ?2 WHERE id = ?1",
        params![id, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn finish_success(
    conn: &Connection,
    id: i64,
    document_path: &str,
    task: &str,
    result: &str,
) -> Result<(), String> {
    match task {
        "analyze" => {
            let analysis: DocumentAnalysis = serde_json::from_str(result)
                .map_err(|e| format!("Ungültiges Analyse-JSON: {e}"))?;
            apply_analysis(conn, document_path, &analysis)?;
            conn.execute(
                "UPDATE ai_queue SET status = 'erledigt', result = ?2, error = NULL, updated_at = ?3 \
                 WHERE id = ?1",
                params![id, result, now_secs()],
            )
            .map_err(|e| e.to_string())?;
        }
        "tags" => {
            let cleaned = normalize_tags(result);
            conn.execute(
                "UPDATE ai_queue SET status = 'erledigt', result = ?2, error = NULL, updated_at = ?3 \
                 WHERE id = ?1",
                params![id, cleaned, now_secs()],
            )
            .map_err(|e| e.to_string())?;
            if let Ok(doc_id) = resolve_doc_id_by_path(conn, document_path) {
                conn.execute(
                    "UPDATE documents SET tags = ?2 WHERE id = ?1",
                    params![doc_id, cleaned],
                )
                .map_err(|e| e.to_string())?;
                sync_fts_row(conn, doc_id)?;
            }
        }
        "summary" => {
            let trimmed = result.trim();
            conn.execute(
                "UPDATE ai_queue SET status = 'erledigt', result = ?2, error = NULL, updated_at = ?3 \
                 WHERE id = ?1",
                params![id, trimmed, now_secs()],
            )
            .map_err(|e| e.to_string())?;
            if let Ok(doc_id) = resolve_doc_id_by_path(conn, document_path) {
                conn.execute(
                    "UPDATE documents SET summary = ?2 WHERE id = ?1",
                    params![doc_id, trimmed],
                )
                .map_err(|e| e.to_string())?;
                sync_fts_row(conn, doc_id)?;
            }
        }
        _ => return Err(format!("Unbekannte KI-Aufgabe: {task}")),
    }
    Ok(())
}

pub fn finish_failure(conn: &Connection, id: i64, error: &str) -> Result<(), String> {
    let retries: i64 = conn
        .query_row(
            "SELECT retries FROM ai_queue WHERE id = ?1",
            params![id],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    let retries = retries + 1;
    let status = if retries >= MAX_RETRIES {
        "fehlgeschlagen"
    } else {
        "ausstehend"
    };
    let safe_error = crate::logging::redact_secrets(error);
    conn.execute(
        "UPDATE ai_queue SET retries = ?2, status = ?3, error = ?4, updated_at = ?5 \
         WHERE id = ?1",
        params![id, retries, status, safe_error, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

fn basename_from_path(path: &str) -> String {
    path.trim_end_matches(['/', '\\'])
        .rsplit(['/', '\\'])
        .next()
        .filter(|s| !s.is_empty())
        .unwrap_or(path)
        .to_string()
}

pub fn recent_ai_tasks(conn: &Connection, limit: usize) -> Result<Vec<AiTaskInfo>, String> {
    if limit == 0 {
        return Ok(Vec::new());
    }
    let mut stmt = conn
        .prepare(
            "SELECT q.id, COALESCE(d.name, ''), q.document_path, q.task, q.status, q.retries, q.error, q.updated_at \
             FROM ai_queue q \
             LEFT JOIN documents d ON d.path = q.document_path \
             ORDER BY q.updated_at DESC, q.id DESC \
             LIMIT ?1",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map(params![limit as i64], |r| {
            let doc_name: String = r.get(1)?;
            let doc_path: String = r.get(2)?;
            let error: Option<String> = r.get(6)?;
            Ok(AiTaskInfo {
                id: r.get(0)?,
                document_name: if doc_name.trim().is_empty() {
                    basename_from_path(&doc_path)
                } else {
                    doc_name
                },
                task: r.get(3)?,
                status: r.get(4)?,
                retries: r.get(5)?,
                error: error.map(|e| crate::logging::redact_secrets(&e)),
                updated_at: r.get(7)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn count_status(conn: &Connection, status: &str) -> Result<usize, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM ai_queue WHERE status = ?1",
            params![status],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(count as usize)
}

pub fn queue_counts(conn: &Connection) -> Result<QueueCounts, String> {
    Ok(QueueCounts {
        pending: count_status(conn, "ausstehend")?,
        done: count_status(conn, "erledigt")?,
        failed: count_status(conn, "fehlgeschlagen")?,
    })
}

pub fn has_path(conn: &Connection, path: &str) -> Result<bool, String> {
    let count: i64 = conn
        .query_row(
            "SELECT COUNT(*) FROM documents WHERE path = ?1",
            params![path],
            |r| r.get(0),
        )
        .map_err(|e| e.to_string())?;
    Ok(count > 0)
}

pub fn update_tags(conn: &Connection, path: &str, tags: &str) -> Result<DocumentInfo, String> {
    let cleaned = normalize_tags(tags);
    let id = resolve_doc_id_by_path(conn, path)?;
    conn.execute(
        "UPDATE documents SET tags = ?2 WHERE id = ?1",
        params![id, cleaned],
    )
    .map_err(|e| e.to_string())?;
    sync_fts_row(conn, id)?;
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE id = ?1"),
        params![id],
        row_to_info,
    )
    .map_err(|e| e.to_string())
}

pub fn delete_by_path(conn: &Connection, path: &str) -> Result<bool, String> {
    let id: Option<i64> = conn
        .query_row(
            "SELECT id FROM documents WHERE path = ?1",
            params![path],
            |r| r.get(0),
        )
        .ok();
    let Some(id) = id else {
        return Ok(false);
    };
    conn.execute("DELETE FROM documents_fts WHERE rowid = ?1", params![id])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM ai_queue WHERE document_path = ?1", params![path])
        .map_err(|e| e.to_string())?;
    conn.execute("DELETE FROM documents WHERE id = ?1", params![id])
        .map_err(|e| e.to_string())?;
    Ok(true)
}

pub fn retry_failed_tasks(conn: &Connection) -> Result<usize, String> {
    let updated = conn
        .execute(
            "UPDATE ai_queue SET status = 'ausstehend', retries = 0, error = NULL, updated_at = ?1 \
             WHERE status = 'fehlgeschlagen'",
            params![now_secs()],
        )
        .map_err(|e| e.to_string())?;
    Ok(updated)
}

pub fn update_extracted_text(
    conn: &Connection,
    path: &str,
    text: &str,
    ocr_status: &str,
) -> Result<(), String> {
    let id = resolve_doc_id_by_path(conn, path)?;
    conn.execute(
        "UPDATE documents SET text = ?2, ocr_status = ?3 WHERE id = ?1",
        params![id, text, ocr_status],
    )
    .map_err(|e| e.to_string())?;
    sync_fts_row(conn, id)?;
    conn.execute(
        "UPDATE ai_queue SET payload = ?2, updated_at = ?3 \
         WHERE document_path = ?1 AND status IN ('ausstehend', 'laeuft')",
        params![path, text, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn failed_ocr_paths(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT path FROM documents \
             WHERE (kind = 'bild' AND ocr_status LIKE 'fehler:%') \
                OR (kind = 'pdf' AND (ocr_status IN ('uebersprungen', 'kein_text') \
                                      OR ocr_status LIKE 'fehler:%' \
                                      OR TRIM(text) = '')) \
             ORDER BY id",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn normalize_extension(ext: &str) -> String {
    let cleaned = ext.trim().trim_start_matches('.').to_ascii_lowercase();
    if cleaned.is_empty() {
        "(ohne Endung)".to_string()
    } else {
        format!(".{cleaned}")
    }
}

pub fn record_unsupported_format(
    conn: &Connection,
    extension: &str,
    sample_file_name: &str,
    size: u64,
    magic_hex: &str,
    guessed_mime: &str,
) -> Result<(), String> {
    let norm_ext = normalize_extension(extension);
    let now = now_secs();
    conn.execute(
        "INSERT INTO unsupported_formats (
             extension, sample_file_name, size, magic_hex, guessed_mime, count, first_seen_at, last_seen_at
         )
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, ?6)
         ON CONFLICT(extension) DO UPDATE SET
             sample_file_name = excluded.sample_file_name,
             size = excluded.size,
             magic_hex = CASE WHEN excluded.magic_hex != '' THEN excluded.magic_hex ELSE unsupported_formats.magic_hex END,
             guessed_mime = CASE WHEN excluded.guessed_mime != '' THEN excluded.guessed_mime ELSE unsupported_formats.guessed_mime END,
             count = unsupported_formats.count + 1,
             last_seen_at = excluded.last_seen_at",
        params![
            norm_ext,
            sample_file_name.trim(),
            size as i64,
            magic_hex.trim(),
            guessed_mime.trim(),
            now
        ],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn list_unsupported_formats(conn: &Connection) -> Result<Vec<UnsupportedFormatInfo>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, extension, sample_file_name, size, magic_hex, guessed_mime, count, first_seen_at, last_seen_at \
             FROM unsupported_formats \
             ORDER BY count DESC, last_seen_at DESC, extension ASC",
        )
        .map_err(|e| e.to_string())?;
    let rows = stmt
        .query_map([], |r| {
            Ok(UnsupportedFormatInfo {
                id: r.get(0)?,
                extension: r.get(1)?,
                sample_file_name: r.get(2)?,
                size: r.get::<_, i64>(3)?.max(0) as u64,
                magic_hex: r.get(4)?,
                guessed_mime: r.get(5)?,
                count: r.get(6)?,
                first_seen_at: r.get(7)?,
                last_seen_at: r.get(8)?,
            })
        })
        .map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|e| e.to_string())?);
    }
    Ok(out)
}

fn normalize_entity_key(name: &str) -> String {
    name.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn slugify_entity_id(key: &str) -> String {
    let mut slug = String::with_capacity(key.len());
    let mut last_dash = false;
    for ch in key.chars() {
        if ch.is_alphanumeric() {
            slug.push(ch);
            last_dash = false;
        } else if !last_dash && !slug.is_empty() {
            slug.push('-');
            last_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        key.to_string()
    } else {
        slug
    }
}

fn push_unique_ci(vec: &mut Vec<String>, value: &str, ignore_spaces: bool) {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return;
    }
    let norm = |s: &str| -> String {
        if ignore_spaces {
            s.chars()
                .filter(|c| !c.is_whitespace())
                .flat_map(|c| c.to_lowercase())
                .collect()
        } else {
            s.to_lowercase()
        }
    };
    let needle = norm(trimmed);
    if !vec.iter().any(|existing| norm(existing) == needle) {
        vec.push(trimmed.to_string());
    }
}

struct StakeholderAcc {
    id: String,
    name: String,
    roles: Vec<String>,
    seen_doc_ids: HashSet<i64>,
    total_amount_cents: i64,
    currency: String,
    ibans: Vec<String>,
    order_refs: Vec<String>,
    invoice_refs: Vec<String>,
    doc_types: Vec<String>,
    topics: Vec<String>,
    documents: Vec<StakeholderDocSummary>,
}

fn build_stakeholder_summary(acc: &StakeholderAcc) -> String {
    let doc_count = acc.documents.len();
    let count_label = if doc_count == 1 {
        "1 Dokument".to_string()
    } else {
        format!("{doc_count} Dokumente")
    };
    let mut parts = vec![format!("{count_label} ({})", acc.roles.join(" & "))];
    if !acc.doc_types.is_empty() {
        let shown: Vec<&str> = acc.doc_types.iter().take(3).map(|s| s.as_str()).collect();
        parts.push(format!("Arten: {}", shown.join(", ")));
    }
    if !acc.topics.is_empty() {
        let shown: Vec<&str> = acc.topics.iter().take(3).map(|s| s.as_str()).collect();
        parts.push(format!("Themen: {}", shown.join(", ")));
    }
    if acc.total_amount_cents != 0 {
        let cur = if acc.currency.is_empty() {
            "EUR"
        } else {
            acc.currency.as_str()
        };
        parts.push(format!(
            "Gesamtbetrag: {}",
            format_amount_cents(acc.total_amount_cents, cur)
        ));
    }
    if !acc.order_refs.is_empty() {
        let shown: Vec<&str> = acc.order_refs.iter().take(3).map(|s| s.as_str()).collect();
        parts.push(format!("Referenzen: {}", shown.join(", ")));
    }
    if !acc.ibans.is_empty() {
        parts.push(format!("IBAN: {}", acc.ibans[0]));
    }
    parts.join(" · ")
}

pub fn list_stakeholders(conn: &Connection) -> Result<Vec<StakeholderProfile>, String> {
    let mut stmt = conn
        .prepare(
            "SELECT id, name, doc_type, topic, sender_company, recipient, order_ref, \
                    invoice_ref, amount_display, amount_cents, currency, iban, doc_date, summary \
             FROM documents \
             ORDER BY doc_date DESC, modified DESC, name ASC",
        )
        .map_err(|e| e.to_string())?;

    struct DocRow {
        id: i64,
        name: String,
        doc_type: String,
        topic: String,
        sender_company: String,
        recipient: String,
        order_ref: String,
        invoice_ref: String,
        amount_display: String,
        amount_cents: Option<i64>,
        currency: String,
        iban: String,
        doc_date: String,
        summary: String,
    }

    let rows = stmt
        .query_map([], |r| {
            Ok(DocRow {
                id: r.get(0)?,
                name: r.get(1)?,
                doc_type: r.get(2)?,
                topic: r.get(3)?,
                sender_company: r.get(4)?,
                recipient: r.get(5)?,
                order_ref: r.get(6)?,
                invoice_ref: r.get(7)?,
                amount_display: r.get(8)?,
                amount_cents: r.get(9)?,
                currency: r.get(10)?,
                iban: r.get(11)?,
                doc_date: r.get(12)?,
                summary: r.get(13)?,
            })
        })
        .map_err(|e| e.to_string())?;

    let mut map: HashMap<String, StakeholderAcc> = HashMap::new();

    for row in rows {
        let doc = row.map_err(|e| e.to_string())?;
        let candidates = [
            (doc.sender_company.trim(), "Absender / Firma"),
            (doc.recipient.trim(), "Adressat"),
        ];
        for (raw_entity, role) in candidates {
            if raw_entity.is_empty() {
                continue;
            }
            let key = normalize_entity_key(raw_entity);
            if key.is_empty() {
                continue;
            }
            let acc = map.entry(key.clone()).or_insert_with(|| StakeholderAcc {
                id: slugify_entity_id(&key),
                name: raw_entity
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" "),
                roles: Vec::new(),
                seen_doc_ids: HashSet::new(),
                total_amount_cents: 0,
                currency: String::new(),
                ibans: Vec::new(),
                order_refs: Vec::new(),
                invoice_refs: Vec::new(),
                doc_types: Vec::new(),
                topics: Vec::new(),
                documents: Vec::new(),
            });
            push_unique_ci(&mut acc.roles, role, false);

            if acc.seen_doc_ids.insert(doc.id) {
                if let Some(cents) = doc.amount_cents {
                    acc.total_amount_cents = acc.total_amount_cents.saturating_add(cents);
                }
                if acc.currency.is_empty() && !doc.currency.trim().is_empty() {
                    acc.currency = doc.currency.trim().to_ascii_uppercase();
                }
                push_unique_ci(&mut acc.ibans, &doc.iban, true);
                push_unique_ci(&mut acc.order_refs, &doc.order_ref, false);
                push_unique_ci(&mut acc.invoice_refs, &doc.invoice_ref, false);
                push_unique_ci(&mut acc.doc_types, &doc.doc_type, false);
                push_unique_ci(&mut acc.topics, &doc.topic, false);
                acc.documents.push(StakeholderDocSummary {
                    name: doc.name.clone(),
                    doc_type: doc.doc_type.clone(),
                    topic: doc.topic.clone(),
                    doc_date: doc.doc_date.clone(),
                    amount_display: doc.amount_display.clone(),
                    order_ref: doc.order_ref.clone(),
                    invoice_ref: doc.invoice_ref.clone(),
                    summary: doc.summary.clone(),
                });
            }
        }
    }

    let mut profiles: Vec<StakeholderProfile> = map
        .into_values()
        .map(|acc| {
            let summary = build_stakeholder_summary(&acc);
            let currency = if acc.currency.is_empty() && acc.total_amount_cents != 0 {
                "EUR".to_string()
            } else {
                acc.currency
            };
            StakeholderProfile {
                id: acc.id,
                name: acc.name,
                roles: acc.roles,
                document_count: acc.documents.len(),
                total_amount_cents: acc.total_amount_cents,
                currency,
                ibans: acc.ibans,
                order_refs: acc.order_refs,
                invoice_refs: acc.invoice_refs,
                doc_types: acc.doc_types,
                topics: acc.topics,
                summary,
                documents: acc.documents,
            }
        })
        .collect();

    profiles.sort_by(|a, b| {
        b.document_count
            .cmp(&a.document_count)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    Ok(profiles)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("lokdok-db-test-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn index_and_search_text_document() {
        let dir = temp_dir("search");
        let conn = open(&dir.join("test.db")).unwrap();
        let doc = dir.join("notiz.txt");
        fs::write(&doc, "Rechnung von Müller über 1200 Euro").unwrap();
        index_file(&conn, &doc).unwrap();

        let results = search(&conn, "Rechnung").unwrap();
        assert_eq!(results.len(), 1);
        assert_eq!(results[0].name, "notiz.txt");
        assert_eq!(results[0].kind, "text");

        assert_eq!(search(&conn, "ExistiertNicht").unwrap().len(), 0);
        assert_eq!(list(&conn).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn reindex_updates_text() {
        let dir = temp_dir("reindex");
        let conn = open(&dir.join("test.db")).unwrap();
        let doc = dir.join("notiz.txt");
        fs::write(&doc, "Alpha").unwrap();
        index_file(&conn, &doc).unwrap();
        assert_eq!(search(&conn, "Alpha").unwrap().len(), 1);

        fs::write(&doc, "Beta").unwrap();
        index_file(&conn, &doc).unwrap();
        assert_eq!(search(&conn, "Alpha").unwrap().len(), 0);
        assert_eq!(search(&conn, "Beta").unwrap().len(), 1);
        assert_eq!(list(&conn).unwrap().len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn search_multiple_terms() {
        let dir = temp_dir("multi");
        let conn = open(&dir.join("test.db")).unwrap();
        let doc = dir.join("vertrag.txt");
        fs::write(&doc, "Mietvertrag für Wohnung und Garage").unwrap();
        index_file(&conn, &doc).unwrap();
        assert_eq!(search(&conn, "Mietvertrag Garage").unwrap().len(), 1);
        assert_eq!(
            search(&conn, "Mietvertrag Garage fehlend").unwrap().len(),
            0
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn ai_queue_lifecycle() {
        let dir = temp_dir("queue");
        let conn = open(&dir.join("test.db")).unwrap();
        let doc = dir.join("vertrag.txt");
        fs::write(&doc, "Wichtiger Vertragsinhalt").unwrap();
        index_file(&conn, &doc).unwrap();
        let path = doc.to_string_lossy().to_string();

        assert_eq!(
            enqueue_ai_tasks(&conn, &path, "Wichtiger Vertragsinhalt").unwrap(),
            2
        );
        assert_eq!(
            enqueue_ai_tasks(&conn, &path, "Wichtiger Vertragsinhalt").unwrap(),
            0
        );
        let tasks = pending_tasks(&conn).unwrap();
        assert_eq!(tasks.len(), 2);

        let tags_task = tasks.iter().find(|t| t.task == "tags").unwrap().clone();
        mark_running(&conn, tags_task.id).unwrap();
        finish_success(&conn, tags_task.id, &path, "tags", "vertrag, rechts").unwrap();
        let counts = queue_counts(&conn).unwrap();
        assert_eq!(counts.pending, 1);
        assert_eq!(counts.done, 1);
        let docs = list(&conn).unwrap();
        assert_eq!(docs[0].tags, "vertrag, rechts");

        for _ in 0..MAX_RETRIES {
            let pending = pending_tasks(&conn).unwrap();
            let summary_task = pending
                .iter()
                .find(|t| t.task == "summary")
                .unwrap()
                .clone();
            finish_failure(&conn, summary_task.id, "Netzwerkfehler").unwrap();
        }
        let counts = queue_counts(&conn).unwrap();
        assert_eq!(counts.pending, 0);
        assert_eq!(counts.failed, 1);

        let retried = retry_failed_tasks(&conn).unwrap();
        assert_eq!(retried, 1);
        let counts = queue_counts(&conn).unwrap();
        assert_eq!(counts.pending, 1);
        assert_eq!(counts.failed, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn update_tags_and_delete_from_index() {
        let dir = temp_dir("tags-delete");
        let conn = open(&dir.join("test.db")).unwrap();
        let doc = dir.join("beleg.txt");
        fs::write(&doc, "Quittung Bäckerei 12 Euro").unwrap();
        index_file(&conn, &doc).unwrap();
        let path = doc.to_string_lossy().to_string();

        assert!(has_path(&conn, &path).unwrap());
        let updated = update_tags(&conn, &path, "  Steuer , Quittung, , 2026 ").unwrap();
        assert_eq!(updated.tags, "Steuer, Quittung, 2026");

        assert!(delete_by_path(&conn, &path).unwrap());
        assert!(!has_path(&conn, &path).unwrap());
        assert_eq!(list(&conn).unwrap().len(), 0);
        assert_eq!(search(&conn, "Quittung").unwrap().len(), 0);
        // Original file on disk must remain untouched
        assert!(doc.exists());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn document_info_includes_text_len_and_preview() {
        let dir = temp_dir("preview");
        let conn = open(&dir.join("test.db")).unwrap();

        let short_doc = dir.join("kurz.txt");
        fs::write(&short_doc, "  Hallo\n\tWelt  ").unwrap();
        let short_info = index_file(&conn, &short_doc).unwrap();
        assert_eq!(short_info.text_len, "Hallo\n\tWelt".len());
        assert_eq!(short_info.text_preview, "Hallo Welt");

        let long_doc = dir.join("lang.txt");
        let long_text = "Wort ".repeat(80);
        fs::write(&long_doc, &long_text).unwrap();
        let long_info = index_file(&conn, &long_doc).unwrap();
        assert!(long_info.text_len >= 399);
        assert!(long_info.text_preview.ends_with('…'));
        assert!(long_info.text_preview.chars().count() <= PREVIEW_MAX_CHARS + 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn text_by_path_or_name_handles_windows_paths_and_fallback() {
        let dir = temp_dir("path-resilient");
        let conn = open(&dir.join("test.db")).unwrap();
        conn.execute(
            "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
             VALUES ('Scan_01.PNG', 'C:\\Users\\Gideon\\Dokumente\\Scan_01.PNG', 1200, 100, 'bild', 'erledigt', 'Erkannter OCR Text')",
            [],
        )
        .unwrap();

        // Different case and slash style
        let found_norm = text_by_path_or_name(
            &conn,
            "c:/users/gideon/dokumente/scan_01.png",
            "Scan_01.PNG",
        )
        .unwrap();
        assert_eq!(found_norm, "Erkannter OCR Text");

        // Verbatim prefix
        let found_verbatim = text_by_path_or_name(
            &conn,
            r"\\?\C:\Users\Gideon\Dokumente\Scan_01.PNG",
            "Scan_01.PNG",
        )
        .unwrap();
        assert_eq!(found_verbatim, "Erkannter OCR Text");

        // Fallback by filename when folder path changed
        let found_by_name = text_by_path_or_name(
            &conn,
            r"D:\NeuerOrdner\scan_01.png",
            "scan_01.png",
        )
        .unwrap();
        assert_eq!(found_by_name, "Erkannter OCR Text");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn recent_ai_tasks_returns_errors_and_windows_basenames() {
        let dir = temp_dir("recent-ai");
        let conn = open(&dir.join("test.db")).unwrap();
        let win_path = r"C:\Users\Gideon\Ablage\rechnung.png";
        enqueue_ai_tasks(&conn, win_path, "Rechnung 42 EUR").unwrap();
        let pending = pending_tasks(&conn).unwrap();
        finish_failure(
            &conn,
            pending[0].id,
            "Mistral API Fehler 401 Unauthorized Bearer secret999",
        )
        .unwrap();

        let recent = recent_ai_tasks(&conn, 10).unwrap();
        assert_eq!(recent.len(), 2);
        let failed_entry = recent.iter().find(|t| t.id == pending[0].id).unwrap();
        assert_eq!(failed_entry.document_name, "rechnung.png");
        assert_eq!(failed_entry.retries, 1);
        let err = failed_entry.error.as_deref().unwrap();
        assert!(err.contains("401"));
        assert!(!err.contains("secret999"));
        assert!(err.contains("[REDACTED]"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn open_repairs_legacy_empty_ocr_image_rows() {
        let dir = temp_dir("repair-empty-ocr");
        let db_file = dir.join("test.db");
        {
            let conn = open(&db_file).unwrap();
            conn.execute(
                "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
                 VALUES ('leer.png', '/tmp/leer.png', 500, 10, 'bild', 'erledigt', ' \n\x0c ')",
                [],
            )
            .unwrap();
        }
        let conn = open(&db_file).unwrap();
        let docs = list(&conn).unwrap();
        assert_eq!(docs.len(), 1);
        assert_eq!(docs[0].ocr_status, "kein_text");
        assert_eq!(docs[0].text_len, 0);
        assert!(docs[0].text_preview.is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn baseline_tagging_applies_to_all_formats_and_preserves_custom_tags() {
        let dir = temp_dir("baseline-tags");
        let conn = open(&dir.join("test.db")).unwrap();

        let txt = dir.join("notiz.txt");
        fs::write(&txt, "Kurze Notiz").unwrap();
        let txt_info = index_file(&conn, &txt).unwrap();
        assert_eq!(txt_info.doc_type, "Textdokument");
        assert_eq!(txt_info.tags, "Text");

        let pdf = dir.join("beleg.pdf");
        let pdf_bytes = crate::pdf::export_text_pdfa("Beleg", "Belegtext 123").unwrap();
        fs::write(&pdf, pdf_bytes).unwrap();
        let pdf_info = index_file(&conn, &pdf).unwrap();
        assert_eq!(pdf_info.doc_type, "PDF-Dokument");
        assert_eq!(pdf_info.tags, "PDF");
        assert_eq!(pdf_info.ocr_status, "erledigt");

        let img = dir.join("foto.png");
        fs::write(&img, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap();
        let img_info = index_file(&conn, &img).unwrap();
        assert_eq!(img_info.doc_type, "Bild / Foto");
        assert_eq!(img_info.tags, "Bild");

        let docx = dir.join("brief.docx");
        fs::write(&docx, b"PK\x03\x04dummy").unwrap();
        let docx_info = index_file(&conn, &docx).unwrap();
        assert_eq!(docx_info.kind, "sonstiges");
        assert_eq!(docx_info.doc_type, "Unbekanntes Format");
        assert_eq!(docx_info.tags, "Unbekanntes Format, DOCX");

        let no_ext = dir.join("README");
        fs::write(&no_ext, b"inhalt").unwrap();
        let no_ext_info = index_file(&conn, &no_ext).unwrap();
        assert_eq!(no_ext_info.doc_type, "Unbekanntes Format");
        assert_eq!(no_ext_info.tags, "Unbekanntes Format");

        // Re-indexing must preserve custom user/AI tags and doc_type
        let txt_path = txt.to_string_lossy().to_string();
        update_tags(&conn, &txt_path, "Steuer, Wichtig").unwrap();
        let reindexed = index_file(&conn, &txt).unwrap();
        assert_eq!(reindexed.tags, "Steuer, Wichtig");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn migrates_legacy_two_column_fts5_and_searches_structured_metadata() {
        let dir = temp_dir("fts5-migration");
        let db_file = dir.join("legacy.db");

        // Create legacy v0.5.0 schema with 2-column documents_fts
        {
            let conn = Connection::open(&db_file).unwrap();
            conn.execute_batch(
                "CREATE TABLE documents (
                    id INTEGER PRIMARY KEY,
                    name TEXT NOT NULL,
                    path TEXT NOT NULL UNIQUE,
                    size INTEGER NOT NULL,
                    modified INTEGER NOT NULL,
                    kind TEXT NOT NULL,
                    ocr_status TEXT NOT NULL,
                    text TEXT NOT NULL DEFAULT '',
                    tags TEXT NOT NULL DEFAULT '',
                    summary TEXT NOT NULL DEFAULT ''
                );
                CREATE VIRTUAL TABLE documents_fts USING fts5(name, text);
                INSERT INTO documents (id, name, path, size, modified, kind, ocr_status, text, tags, summary)
                VALUES (1, 'alt.txt', '/tmp/alt.txt', 100, 10, 'text', 'erledigt', 'Altbestand Inhalt', 'AltTag', 'Alte Zusammenfassung');
                INSERT INTO documents_fts (rowid, name, text) VALUES (1, 'alt.txt', 'Altbestand Inhalt');",
            )
            .unwrap();
        }

        // Opening via db::open must migrate columns + 10-column FTS5 and repopulate
        let conn = open(&db_file).unwrap();
        let fts_cols = table_columns(&conn, "documents_fts").unwrap();
        assert_eq!(fts_cols.len(), 10);
        assert!(fts_cols.contains(&"sender_company".to_string()));
        assert!(fts_cols.contains(&"order_ref".to_string()));
        assert!(fts_cols.contains(&"invoice_ref".to_string()));

        // Legacy row must be searchable by tags right after migration
        assert_eq!(search(&conn, "AltTag").unwrap().len(), 1);

        // Apply structured analysis and search by sender_company, order_ref, invoice_ref, doc_type
        apply_analysis(
            &conn,
            "/tmp/alt.txt",
            &DocumentAnalysis {
                doc_type: "Rechnung".to_string(),
                topic: "Wartung Heizungsanlage".to_string(),
                sender_company: "Mustermann Haustechnik GmbH".to_string(),
                recipient: "Gideon Schmalzhaf".to_string(),
                order_ref: "AUF-2026-7788".to_string(),
                invoice_ref: "RE-2026-9911".to_string(),
                amount_display: "984,20 EUR".to_string(),
                amount_cents: Some(98420),
                currency: "EUR".to_string(),
                iban: "DE89 3704 0044 0532 0130 00".to_string(),
                doc_date: "2026-03-14".to_string(),
                tags: "Rechnung, Heizung, Wartung".to_string(),
                summary: "Jahreswartung der Heizungsanlage.".to_string(),
            },
        )
        .unwrap();

        assert_eq!(search(&conn, "Mustermann").unwrap().len(), 1);
        assert_eq!(search(&conn, "AUF-2026-7788").unwrap().len(), 1);
        assert_eq!(search(&conn, "RE-2026-9911").unwrap().len(), 1);
        assert_eq!(search(&conn, "Rechnung").unwrap().len(), 1);
        assert_eq!(search(&conn, "Heizungsanlage").unwrap().len(), 1);
        assert_eq!(search(&conn, "Gideon").unwrap().len(), 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn analyze_queue_finish_success_and_manual_metadata_update() {
        let dir = temp_dir("analyze-meta");
        let conn = open(&dir.join("test.db")).unwrap();

        let img = dir.join("scan.png");
        fs::write(&img, [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap();
        index_file(&conn, &img).unwrap();
        let img_path = img.to_string_lossy().to_string();

        // Empty-text image MUST still be enqueued for "analyze" (Vision)
        assert_eq!(enqueue_analysis_task(&conn, &img_path, "bild", "").unwrap(), 1);
        // Deduplicates pending task
        assert_eq!(enqueue_analysis_task(&conn, &img_path, "bild", "").unwrap(), 0);

        let pending = pending_tasks(&conn).unwrap();
        assert_eq!(pending.len(), 1);
        assert_eq!(pending[0].task, "analyze");

        let json_payload = serde_json::to_string(&DocumentAnalysis {
            doc_type: "Angebot".to_string(),
            topic: "Dachsanierung".to_string(),
            sender_company: "Dachbau Nord GmbH".to_string(),
            recipient: "Familie Schmidt".to_string(),
            order_ref: "ANG-4401".to_string(),
            invoice_ref: String::new(),
            amount_display: "12.450,50 EUR".to_string(),
            amount_cents: None, // should auto-parse!
            currency: String::new(),
            iban: "de12 5001 0517 0648 4898 90".to_string(),
            doc_date: "2026-04-02".to_string(),
            tags: "Angebot, Dach, Angebot".to_string(), // duplicates should normalize
            summary: "Kostenvoranschlag für Dachsanierung.".to_string(),
        })
        .unwrap();

        mark_running(&conn, pending[0].id).unwrap();
        finish_success(&conn, pending[0].id, &img_path, "analyze", &json_payload).unwrap();

        let doc = get_document_by_path(&conn, &img_path).unwrap();
        assert_eq!(doc.doc_type, "Angebot");
        assert_eq!(doc.sender_company, "Dachbau Nord GmbH");
        assert_eq!(doc.amount_cents, Some(1245050));
        assert_eq!(doc.currency, "EUR");
        assert_eq!(doc.iban, "DE12 5001 0517 0648 4898 90");
        assert_eq!(doc.tags, "Angebot, Dach");

        // Manual Inspector metadata update without tags/summary preserves existing tags & summary
        let updated = update_metadata(
            &conn,
            &img_path,
            &DocumentMetadataUpdate {
                doc_type: "Auftrag".to_string(),
                topic: "Dachsanierung Ost".to_string(),
                sender_company: "Dachbau Nord GmbH".to_string(),
                recipient: "Familie Schmidt".to_string(),
                order_ref: "AUF-4401".to_string(),
                invoice_ref: "RE-8801".to_string(),
                amount_display: "12.900,00 EUR".to_string(),
                amount_cents: None,
                currency: String::new(),
                iban: "DE12 5001 0517 0648 4898 90".to_string(),
                doc_date: "2026-04-10".to_string(),
                tags: None,
                summary: None,
            },
        )
        .unwrap();
        assert_eq!(updated.doc_type, "Auftrag");
        assert_eq!(updated.order_ref, "AUF-4401");
        assert_eq!(updated.amount_cents, Some(1290000));
        assert_eq!(updated.tags, "Angebot, Dach");
        assert_eq!(updated.summary, "Kostenvoranschlag für Dachsanierung.");
        assert_eq!(search(&conn, "AUF-4401").unwrap().len(), 1);

        // enqueue_reanalyze_all should enqueue since the previous task is now 'erledigt'
        assert_eq!(enqueue_reanalyze_all(&conn).unwrap(), 1);
        assert_eq!(enqueue_reanalyze_all(&conn).unwrap(), 0);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn records_and_lists_unsupported_formats() {
        let dir = temp_dir("unsupported");
        let conn = open(&dir.join("test.db")).unwrap();

        record_unsupported_format(
            &conn,
            "DOCX",
            "vertrag1.docx",
            4096,
            "50 4B 03 04",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document (ZIP/DOCX)",
        )
        .unwrap();
        record_unsupported_format(
            &conn,
            ".docx",
            "vertrag2.docx",
            8192,
            "50 4B 03 04",
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document (ZIP/DOCX)",
        )
        .unwrap();
        record_unsupported_format(
            &conn,
            "heic",
            "foto.heic",
            2048,
            "00 00 00 18 66 74 79 70",
            "image/heic (HEIC/HEIF)",
        )
        .unwrap();

        let list = list_unsupported_formats(&conn).unwrap();
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].extension, ".docx");
        assert_eq!(list[0].count, 2);
        assert_eq!(list[0].sample_file_name, "vertrag2.docx");
        assert_eq!(list[0].size, 8192);
        assert_eq!(list[1].extension, ".heic");
        assert_eq!(list[1].count, 1);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn aggregates_stakeholder_profiles_across_roles_and_amounts() {
        let dir = temp_dir("stakeholders");
        let conn = open(&dir.join("test.db")).unwrap();

        let d1 = dir.join("re1.txt");
        let d2 = dir.join("re2.txt");
        let d3 = dir.join("brief.txt");
        fs::write(&d1, "Rechnung 1").unwrap();
        fs::write(&d2, "Rechnung 2").unwrap();
        fs::write(&d3, "Brief").unwrap();
        index_file(&conn, &d1).unwrap();
        index_file(&conn, &d2).unwrap();
        index_file(&conn, &d3).unwrap();

        apply_analysis(
            &conn,
            &d1.to_string_lossy(),
            &DocumentAnalysis {
                doc_type: "Rechnung".to_string(),
                topic: "Strom".to_string(),
                sender_company: "Stadtwerke Muster GmbH".to_string(),
                recipient: "Gideon Schmalzhaf".to_string(),
                order_ref: "KD-1001".to_string(),
                invoice_ref: "RE-2026-01".to_string(),
                amount_display: "120,50 EUR".to_string(),
                amount_cents: Some(12050),
                currency: "EUR".to_string(),
                iban: "DE89 3704 0044 0532 0130 00".to_string(),
                doc_date: "2026-01-15".to_string(),
                tags: "Rechnung, Strom".to_string(),
                summary: "Abschlag Januar".to_string(),
            },
        )
        .unwrap();

        // Different casing and spacing for same company + IBAN without spaces
        apply_analysis(
            &conn,
            &d2.to_string_lossy(),
            &DocumentAnalysis {
                doc_type: "Rechnung".to_string(),
                topic: "Gas".to_string(),
                sender_company: "stadtwerke   muster gmbh".to_string(),
                recipient: "gideon schmalzhaf".to_string(),
                order_ref: "KD-1001".to_string(),
                invoice_ref: "RE-2026-02".to_string(),
                amount_display: "250,00 EUR".to_string(),
                amount_cents: Some(25000),
                currency: "EUR".to_string(),
                iban: "DE89370400440532013000".to_string(),
                doc_date: "2026-02-15".to_string(),
                tags: "Rechnung, Gas".to_string(),
                summary: "Abschlag Februar".to_string(),
            },
        )
        .unwrap();

        // Third doc where Gideon is sender and Stadtwerke is recipient -> merges both roles!
        apply_analysis(
            &conn,
            &d3.to_string_lossy(),
            &DocumentAnalysis {
                doc_type: "Brief".to_string(),
                topic: "Zählerstand".to_string(),
                sender_company: "Gideon Schmalzhaf".to_string(),
                recipient: "Stadtwerke Muster GmbH".to_string(),
                order_ref: "KD-1001".to_string(),
                invoice_ref: String::new(),
                amount_display: String::new(),
                amount_cents: None,
                currency: String::new(),
                iban: String::new(),
                doc_date: "2026-03-01".to_string(),
                tags: "Brief".to_string(),
                summary: "Meldung Zählerstand".to_string(),
            },
        )
        .unwrap();

        let stakeholders = list_stakeholders(&conn).unwrap();
        assert_eq!(stakeholders.len(), 2);

        // Both have 3 docs -> alphabetical tiebreak: Gideon Schmalzhaf before Stadtwerke Muster GmbH
        assert_eq!(stakeholders[0].name, "Gideon Schmalzhaf");
        assert_eq!(stakeholders[0].document_count, 3);
        assert_eq!(stakeholders[0].total_amount_cents, 37050);
        assert_eq!(stakeholders[0].currency, "EUR");
        assert!(stakeholders[0].roles.contains(&"Absender / Firma".to_string()));
        assert!(stakeholders[0].roles.contains(&"Adressat".to_string()));
        assert_eq!(stakeholders[0].ibans.len(), 1);
        assert_eq!(stakeholders[0].order_refs, vec!["KD-1001"]);
        assert_eq!(stakeholders[0].invoice_refs.len(), 2);
        assert!(stakeholders[0].summary.contains("370,50 EUR"));

        assert_eq!(stakeholders[1].name, "Stadtwerke Muster GmbH");
        assert_eq!(stakeholders[1].document_count, 3);
        assert_eq!(stakeholders[1].total_amount_cents, 37050);
        assert_eq!(stakeholders[1].roles.len(), 2);
        assert_eq!(stakeholders[1].documents[0].name, "brief.txt"); // newest doc_date first

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn updates_extracted_text_and_selects_pdfs_needing_ocr() {
        let dir = temp_dir("pdf-ocr-db");
        let conn = open(&dir.join("test.db")).unwrap();

        let p_legacy = dir.join("alt_scan.pdf").to_string_lossy().to_string();
        let p_empty = dir.join("leer_scan.pdf").to_string_lossy().to_string();
        let p_ok = dir.join("fertig.pdf").to_string_lossy().to_string();
        let p_img_err = dir.join("bild_err.png").to_string_lossy().to_string();

        conn.execute(
            "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
             VALUES ('alt_scan.pdf', ?1, 100, 1, 'pdf', 'uebersprungen', '')",
            params![p_legacy],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
             VALUES ('leer_scan.pdf', ?1, 100, 2, 'pdf', 'kein_text', '')",
            params![p_empty],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
             VALUES ('fertig.pdf', ?1, 100, 3, 'pdf', 'erledigt', 'Bereits erkannt')",
            params![p_ok],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text) \
             VALUES ('bild_err.png', ?1, 100, 4, 'bild', 'fehler: Tesseract fehlt', '')",
            params![p_img_err],
        )
        .unwrap();

        let paths = failed_ocr_paths(&conn).unwrap();
        assert_eq!(paths.len(), 3);
        assert!(paths.contains(&p_legacy));
        assert!(paths.contains(&p_empty));
        assert!(paths.contains(&p_img_err));
        assert!(!paths.contains(&p_ok));

        // Enqueue analyze with empty text, then persist OCR result -> FTS5 & queue payload update!
        enqueue_analysis_task(&conn, &p_legacy, "pdf", "").unwrap();
        update_extracted_text(
            &conn,
            &p_legacy,
            "Stadtwerke Rechnung RE-2026-777 Betrag 450,00 EUR",
            "erledigt",
        )
        .unwrap();

        let hits = search(&conn, "RE-2026-777").unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].name, "alt_scan.pdf");
        assert_eq!(hits[0].ocr_status, "erledigt");

        let pending = pending_tasks(&conn).unwrap();
        assert_eq!(pending.len(), 1);
        assert!(pending[0].payload.contains("RE-2026-777"));

        let remaining = failed_ocr_paths(&conn).unwrap();
        assert!(!remaining.contains(&p_legacy));

        let _ = fs::remove_dir_all(&dir);
    }
}
