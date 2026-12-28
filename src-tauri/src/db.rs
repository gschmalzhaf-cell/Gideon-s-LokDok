use rusqlite::{params, Connection, Row};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::Manager;

use crate::ocr;

const INFO_COLS: &str = "name, size, modified, kind, ocr_status, tags, summary";
pub const MAX_RETRIES: i64 = 3;

#[derive(Debug, Clone, Serialize)]
pub struct DocumentInfo {
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub kind: String,
    pub ocr_status: String,
    pub tags: String,
    pub summary: String,
}

#[derive(Debug, Clone)]
pub struct AiTask {
    pub id: i64,
    pub document_path: String,
    pub task: String,
    pub payload: String,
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
    Ok(conn)
}

fn row_to_info(row: &Row) -> rusqlite::Result<DocumentInfo> {
    Ok(DocumentInfo {
        name: row.get(0)?,
        size: row.get::<_, i64>(1)? as u64,
        modified: row.get::<_, i64>(2)? as u64,
        kind: row.get(3)?,
        ocr_status: row.get(4)?,
        tags: row.get(5)?,
        summary: row.get(6)?,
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

pub fn text_of(conn: &Connection, path: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT text FROM documents WHERE path = ?1",
        params![path],
        |r| r.get(0),
    )
    .map_err(|e| e.to_string())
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
    conn.execute(
        "UPDATE ai_queue SET retries = ?2, status = ?3, error = ?4, updated_at = ?5 \
         WHERE id = ?1",
        params![id, retries, status, error, now_secs()],
    )
    .map_err(|e| e.to_string())?;
    Ok(())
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
}
