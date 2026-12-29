use rusqlite::{params, Connection, Row};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

use crate::ocr;

const INFO_COLS: &str = "name, size, modified, kind, ocr_status, tags, summary, \
    LENGTH(TRIM(text, ' ' || char(9) || char(10) || char(13) || char(12))), \
    SUBSTR(TRIM(text, ' ' || char(9) || char(10) || char(13) || char(12)), 1, 200)";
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

fn ensure_column(conn: &Connection, table: &str, column: &str) -> Result<(), String> {
    let mut stmt = conn
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|e| e.to_string())?;
    let columns = stmt
        .query_map([], |r| r.get::<_, String>(1))
        .map_err(|e| e.to_string())?;
    let mut exists = false;
    for name in columns {
        if name.map_err(|e| e.to_string())? == column {
            exists = true;
        }
    }
    if !exists {
        conn.execute(
            &format!("ALTER TABLE {table} ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"),
            [],
        )
        .map_err(|e| e.to_string())?;
    }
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
            summary TEXT NOT NULL DEFAULT ''
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(name, text);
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
        );",
    )
    .map_err(|e| e.to_string())?;
    ensure_column(&conn, "documents", "tags")?;
    ensure_column(&conn, "documents", "summary")?;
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
    })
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
    let path_str = path.to_string_lossy().to_string();
    conn.execute(
        "INSERT INTO documents (name, path, size, modified, kind, ocr_status, text)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)
         ON CONFLICT(path) DO UPDATE SET
             name = excluded.name,
             size = excluded.size,
             modified = excluded.modified,
             kind = excluded.kind,
             ocr_status = excluded.ocr_status,
             text = excluded.text",
        params![
            name,
            path_str,
            metadata.len() as i64,
            modified as i64,
            kind,
            status,
            text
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
    conn.execute("DELETE FROM documents_fts WHERE rowid = ?1", params![id])
        .map_err(|e| e.to_string())?;
    conn.execute(
        "INSERT INTO documents_fts (rowid, name, text) VALUES (?1, ?2, ?3)",
        params![id, name, text],
    )
    .map_err(|e| e.to_string())?;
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
    conn.execute(
        "UPDATE ai_queue SET status = 'erledigt', result = ?2, error = NULL, updated_at = ?3 \
         WHERE id = ?1",
        params![id, result, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    let column = match task {
        "tags" => "tags",
        "summary" => "summary",
        _ => return Err(format!("Unbekannte KI-Aufgabe: {task}")),
    };
    conn.execute(
        &format!("UPDATE documents SET {column} = ?2 WHERE path = ?1"),
        params![document_path, result],
    )
    .map_err(|e| e.to_string())?;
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
    let cleaned = tags
        .split(',')
        .map(|t| t.trim())
        .filter(|t| !t.is_empty())
        .collect::<Vec<_>>()
        .join(", ");
    let updated = conn
        .execute(
            "UPDATE documents SET tags = ?2 WHERE path = ?1",
            params![path, cleaned],
        )
        .map_err(|e| e.to_string())?;
    if updated == 0 {
        return Err("Dokument nicht im Index gefunden.".to_string());
    }
    conn.query_row(
        &format!("SELECT {INFO_COLS} FROM documents WHERE path = ?1"),
        params![path],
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

pub fn failed_ocr_paths(conn: &Connection) -> Result<Vec<String>, String> {
    let mut stmt = conn
        .prepare("SELECT path FROM documents WHERE kind = 'bild' AND ocr_status LIKE 'fehler:%'")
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
}
