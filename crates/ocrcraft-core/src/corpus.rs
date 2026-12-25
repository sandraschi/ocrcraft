use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};

use crate::CoreError;

static DOC_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn next_unique_doc_id() -> String {
    let nanos = Utc::now().timestamp_nanos_opt().unwrap_or(0) as u64;
    let pid = std::process::id();
    let seq = DOC_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("doc_{nanos:016x}_{pid:x}_{seq:06x}")
}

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
        let _ = conn.busy_timeout(Duration::from_secs(15));
        let _ = conn.execute_batch("PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;");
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
        let id = next_unique_doc_id();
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

    pub fn delete_by_id(&self, id: &str) -> Result<bool, CoreError> {
        let trimmed = id.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidParameter(
                "document id must not be empty".to_string(),
            ));
        }
        let rows = self
            .conn
            .execute("DELETE FROM documents WHERE id = ?1", params![trimmed])
            .map_err(|e| CoreError::Storage(format!("corpus delete failed: {e}")))?;
        Ok(rows > 0)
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
            if let Ok(doc) = reg {
                assert_eq!(store.delete_by_id(&doc.id).ok(), Some(true));
                assert_eq!(store.len(), 0);
                assert_eq!(store.search("finanz").map_or(99, |v| v.len()), 0);
            }
        }
    }

    #[test]
    fn fifty_parallel_corpus_registrations_all_succeed() -> Result<(), CoreError> {
        let dir = std::env::temp_dir().join(format!("ocrcraft_t3_par_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).map_err(|e| CoreError::Storage(format!("mkdir: {e}")))?;
        let db_path = dir.join("corpus.db");
        // Initialize schema once before fanning out 50 concurrent connections
        let _ = CorpusStore::open(&db_path)?;

        let mut handles = Vec::new();
        for i in 0..50usize {
            let p = db_path.clone();
            handles.push(std::thread::spawn(move || -> Result<String, CoreError> {
                let store = CorpusStore::open(&p)?;
                let doc = store.register(
                    format!("Parallel Doc {i}"),
                    format!("scan_{i}.png"),
                    format!("Concurrent OCR content {i}"),
                    "demo".to_string(),
                    vec!["parallel".to_string()],
                )?;
                Ok(doc.id)
            }));
        }

        let mut ids = std::collections::HashSet::new();
        for h in handles {
            let res = h
                .join()
                .map_err(|_| CoreError::Storage("worker thread panicked".to_string()))??;
            assert!(
                ids.insert(res),
                "every registered document id must be unique"
            );
        }
        assert_eq!(ids.len(), 50);

        let verify = CorpusStore::open(&db_path)?;
        assert_eq!(verify.len(), 50);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
