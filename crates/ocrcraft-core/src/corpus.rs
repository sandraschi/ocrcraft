use std::path::Path;

use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpusDocument {
    pub id: String,
    pub title: String,
    pub source_path: String,
    pub ocr_text: String,
    pub engine: String,
    pub tags: Vec<String>,
    pub created_at: String,
}

pub struct CorpusStore {
    conn: Connection,
}

impl std::fmt::Debug for CorpusStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CorpusStore")
            .field("count", &self.len())
            .finish()
    }
}

impl CorpusStore {
    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()
            .map_err(|e| CoreError::Storage(format!("sqlite open_in_memory failed: {e}")))?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open(path: &Path) -> Result<Self, CoreError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| CoreError::Storage(format!("create corpus dir failed: {e}")))?;
            }
        }
        let conn = Connection::open(path)
            .map_err(|e| CoreError::Storage(format!("sqlite open failed: {e}")))?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), CoreError> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS documents (
                    rowid INTEGER PRIMARY KEY AUTOINCREMENT,
                    id TEXT UNIQUE NOT NULL,
                    title TEXT NOT NULL,
                    source_path TEXT NOT NULL,
                    ocr_text TEXT NOT NULL,
                    engine TEXT NOT NULL,
                    tags TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE VIRTUAL TABLE IF NOT EXISTS documents_fts USING fts5(
                    title,
                    ocr_text,
                    source_path,
                    tags,
                    content='documents',
                    content_rowid='rowid'
                );
                CREATE TRIGGER IF NOT EXISTS documents_ai AFTER INSERT ON documents BEGIN
                    INSERT INTO documents_fts(rowid, title, ocr_text, source_path, tags)
                    VALUES (new.rowid, new.title, new.ocr_text, new.source_path, new.tags);
                END;
                CREATE TRIGGER IF NOT EXISTS documents_ad AFTER DELETE ON documents BEGIN
                    INSERT INTO documents_fts(documents_fts, rowid, title, ocr_text, source_path, tags)
                    VALUES ('delete', old.rowid, old.title, old.ocr_text, old.source_path, old.tags);
                END;",
            )
            .map_err(|e| CoreError::Storage(format!("sqlite schema init failed: {e}")))?;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.conn
            .query_row("SELECT COUNT(*) FROM documents", [], |row| {
                row.get::<_, i64>(0)
            })
            .map(|n| usize::try_from(n).unwrap_or(0))
            .unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn register(
        &self,
        title: String,
        source_path: String,
        ocr_text: String,
        engine: String,
        tags: Vec<String>,
    ) -> Result<CorpusDocument, CoreError> {
        let next_num = self.len().saturating_add(1);
        let id = format!("doc_{next_num:06}");
        let created_at = Utc::now().to_rfc3339();
        let tags_joined = tags.join(",");

        self.conn
            .execute(
                "INSERT INTO documents (id, title, source_path, ocr_text, engine, tags, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    id,
                    title,
                    source_path,
                    ocr_text,
                    engine,
                    tags_joined,
                    created_at
                ],
            )
            .map_err(|e| CoreError::Storage(format!("corpus insert failed: {e}")))?;

        Ok(CorpusDocument {
            id,
            title,
            source_path,
            ocr_text,
            engine,
            tags,
            created_at,
        })
    }

    pub fn list(&self) -> Result<Vec<CorpusDocument>, CoreError> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, title, source_path, ocr_text, engine, tags, created_at
                 FROM documents ORDER BY rowid DESC",
            )
            .map_err(|e| CoreError::Storage(format!("corpus list prepare failed: {e}")))?;
        let rows = stmt
            .query_map([], map_doc_row)
            .map_err(|e| CoreError::Storage(format!("corpus list query failed: {e}")))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(
                item.map_err(|e| CoreError::Storage(format!("corpus row decode failed: {e}")))?,
            );
        }
        Ok(out)
    }

    pub fn search(&self, query: &str) -> Result<Vec<CorpusDocument>, CoreError> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return self.list();
        }
        // Sanitize for FTS5 prefix matching; fall back to LIKE on punctuation-heavy queries
        let tokens: Vec<String> = trimmed
            .split_whitespace()
            .map(|w| {
                let clean: String = w.chars().filter(|c| c.is_alphanumeric()).collect();
                if clean.is_empty() {
                    String::new()
                } else {
                    format!("{clean}*")
                }
            })
            .filter(|s| !s.is_empty())
            .collect();

        if !tokens.is_empty() {
            let fts_query = tokens.join(" AND ");
            let mut stmt = self
                .conn
                .prepare(
                    "SELECT d.id, d.title, d.source_path, d.ocr_text, d.engine, d.tags, d.created_at
                     FROM documents d
                     JOIN documents_fts f ON d.rowid = f.rowid
                     WHERE documents_fts MATCH ?1
                     ORDER BY bm25(documents_fts)",
                )
                .map_err(|e| CoreError::Storage(format!("fts5 prepare failed: {e}")))?;
            let rows = stmt
                .query_map(params![fts_query], map_doc_row)
                .map_err(|e| CoreError::Storage(format!("fts5 query failed: {e}")))?;
            let mut out = Vec::new();
            for item in rows {
                out.push(
                    item.map_err(|e| CoreError::Storage(format!("fts5 row decode failed: {e}")))?,
                );
            }
            return Ok(out);
        }

        let like = format!("%{trimmed}%");
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, title, source_path, ocr_text, engine, tags, created_at
                 FROM documents
                 WHERE title LIKE ?1 OR ocr_text LIKE ?1 OR tags LIKE ?1
                 ORDER BY rowid DESC",
            )
            .map_err(|e| CoreError::Storage(format!("like prepare failed: {e}")))?;
        let rows = stmt
            .query_map(params![like], map_doc_row)
            .map_err(|e| CoreError::Storage(format!("like query failed: {e}")))?;
        let mut out = Vec::new();
        for item in rows {
            out.push(item.map_err(|e| CoreError::Storage(format!("like row decode failed: {e}")))?);
        }
        Ok(out)
    }
}

fn map_doc_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CorpusDocument> {
    let tags_raw: String = row.get(5)?;
    let tags = tags_raw
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect();
    Ok(CorpusDocument {
        id: row.get(0)?,
        title: row.get(1)?,
        source_path: row.get(2)?,
        ocr_text: row.get(3)?,
        engine: row.get(4)?,
        tags,
        created_at: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sqlite_fts5_register_and_search_roundtrip() {
        let store = CorpusStore::open_in_memory();
        assert!(store.is_ok());
        if let Ok(store) = store {
            assert!(store.is_empty());
            let reg = store.register(
                "Vienna Tax Receipt".to_string(),
                "receipt.png".to_string(),
                "Finanzamt Wien EUR 120.50".to_string(),
                "winrt".to_string(),
                vec!["tax".to_string(), "vienna".to_string()],
            );
            assert!(reg.is_ok());
            assert_eq!(store.len(), 1);
            assert_eq!(store.search("finanz").map_or(0, |v| v.len()), 1);
            assert_eq!(store.search("tax").map_or(0, |v| v.len()), 1);
            assert_eq!(store.search("missing").map_or(99, |v| v.len()), 0);
        }
    }
}
