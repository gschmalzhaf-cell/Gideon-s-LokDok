use rusqlite::{params, Connection, Row};
use serde::Serialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::Manager;

use crate::ocr;

const INFO_COLS: &str = "name, size, modified, kind, ocr_status";

#[derive(Debug, Clone, Serialize)]
pub struct DocumentInfo {
    pub name: String,
    pub size: u64,
    pub modified: u64,
    pub kind: String,
    pub ocr_status: String,
}

pub fn db_path(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_data_dir().map_err(|e| e.to_string())?;
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir.join("lokdok.db"))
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
            text TEXT NOT NULL DEFAULT ''
        );
        CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(name, text);",
    )
    .map_err(|e| e.to_string())?;
    Ok(conn)
}

fn row_to_info(row: &Row) -> rusqlite::Result<DocumentInfo> {
    Ok(DocumentInfo {
        name: row.get(0)?,
        size: row.get::<_, i64>(1)? as u64,
        modified: row.get::<_, i64>(2)? as u64,
        kind: row.get(3)?,
        ocr_status: row.get(4)?,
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
}
