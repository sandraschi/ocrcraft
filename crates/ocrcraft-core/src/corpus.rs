use std::collections::BTreeSet;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use chrono::Utc;
use rusqlite::{params, params_from_iter, Connection};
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CorpusSort {
    #[default]
    Newest,
    Oldest,
    TitleAsc,
    TitleDesc,
    /// Best full-text match first; the same as `Newest` without a search text.
    Relevance,
}

/// Which documents to show, in what order, and which slice of them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CorpusQuery {
    pub text: String,
    pub tag: Option<String>,
    pub engine: Option<String>,
    /// UTC timestamp prefix such as `2026-12-25T00:00:00`; older documents are left out.
    pub created_from: Option<String>,
    pub sort: CorpusSort,
    /// `None` returns everything.
    pub limit: Option<usize>,
    pub offset: usize,
}

#[derive(Debug, Clone, Default)]
pub struct CorpusPage {
    pub documents: Vec<CorpusDocument>,
    /// Matching documents across all pages.
    pub total: usize,
}

/// Values in use anywhere in the depot, for filter controls.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CorpusFacets {
    pub tags: Vec<String>,
    pub engines: Vec<String>,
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

    /// Filter, sort and page in SQLite, so only one page of documents is loaded.
    pub fn query_page(&self, query: &CorpusQuery) -> Result<CorpusPage, CoreError> {
        let err = |e: rusqlite::Error| CoreError::Storage(format!("corpus query failed: {e}"));
        let mut conditions: Vec<&str> = Vec::new();
        let mut values: Vec<String> = Vec::new();
        let mut from = "documents d";
        let mut ranked = false;

        let text = query.text.trim();
        if !text.is_empty() {
            // Split like the FTS5 tokenizer ("E-Mail" is two words) and quote each word,
            // so AND, OR and NOT are searched as words.
            let words: Vec<String> = text
                .split(|c: char| !c.is_alphanumeric())
                .filter(|w| !w.is_empty())
                .map(|w| format!("\"{w}\"*"))
                .collect();
            if words.is_empty() {
                conditions
                    .push("instr(d.title || char(10) || d.ocr_text || char(10) || d.tags, ?) > 0");
                values.push(text.to_string());
            } else {
                from = "documents d JOIN documents_fts ON d.rowid = documents_fts.rowid";
                conditions.push("documents_fts MATCH ?");
                values.push(words.join(" AND "));
                ranked = true;
            }
        }
        if let Some(tag) = &query.tag {
            conditions.push("instr(',' || replace(d.tags, ', ', ',') || ',', ',' || ? || ',') > 0");
            values.push(tag.clone());
        }
        if let Some(engine) = &query.engine {
            conditions.push("d.engine = ?");
            values.push(engine.clone());
        }
        if let Some(from_time) = &query.created_from {
            conditions.push("d.created_at >= ?");
            values.push(from_time.clone());
        }
        let filter = if conditions.is_empty() {
            String::new()
        } else {
            format!(" WHERE {}", conditions.join(" AND "))
        };
        let order = match query.sort {
            CorpusSort::Relevance if ranked => "bm25(documents_fts), d.rowid DESC",
            CorpusSort::Newest | CorpusSort::Relevance => "d.created_at DESC, d.rowid DESC",
            CorpusSort::Oldest => "d.created_at, d.rowid",
            CorpusSort::TitleAsc => "d.title COLLATE NOCASE, d.rowid",
            CorpusSort::TitleDesc => "d.title COLLATE NOCASE DESC, d.rowid DESC",
        };

        let total: i64 = self
            .conn
            .query_row(
                &format!("SELECT COUNT(*) FROM {from}{filter}"),
                params_from_iter(&values),
                |row| row.get(0),
            )
            .map_err(err)?;
        // SQLite reads a negative LIMIT as "no limit".
        let limit = query
            .limit
            .map_or(-1, |n| i64::try_from(n).unwrap_or(i64::MAX));
        let mut stmt = self
            .conn
            .prepare(&format!(
                "SELECT d.id, d.title, d.source_path, d.ocr_text, d.engine, d.tags, d.created_at
                 FROM {from}{filter} ORDER BY {order} LIMIT {limit} OFFSET {}",
                query.offset
            ))
            .map_err(err)?;
        let documents = stmt
            .query_map(params_from_iter(&values), map_doc_row)
            .and_then(Iterator::collect)
            .map_err(err)?;
        Ok(CorpusPage {
            documents,
            total: usize::try_from(total).unwrap_or(0),
        })
    }

    pub fn facets(&self) -> Result<CorpusFacets, CoreError> {
        let column = |sql: &str| -> Result<Vec<String>, CoreError> {
            self.conn
                .prepare(sql)
                .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
                .map_err(|e| CoreError::Storage(format!("corpus facets failed: {e}")))
        };
        let tags: BTreeSet<String> = column("SELECT DISTINCT tags FROM documents")?
            .iter()
            .flat_map(|joined| split_tags(joined))
            .collect();
        Ok(CorpusFacets {
            tags: tags.into_iter().collect(),
            engines: column("SELECT DISTINCT engine FROM documents ORDER BY engine")?,
        })
    }

    pub fn search(&self, query: &str) -> Result<Vec<CorpusDocument>, CoreError> {
        self.query_page(&CorpusQuery {
            text: query.to_string(),
            sort: CorpusSort::Relevance,
            ..CorpusQuery::default()
        })
        .map(|page| page.documents)
    }
}

fn split_tags(joined: &str) -> Vec<String> {
    joined
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(String::from)
        .collect()
}

fn map_doc_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<CorpusDocument> {
    let tags = split_tags(&row.get::<_, String>(5)?);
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

    /// Five documents, oldest first: created 1 to 5 December 2026.
    fn sample_store() -> Result<CorpusStore, CoreError> {
        let store = CorpusStore::open_in_memory()?;
        for (day, title, text, engine, tags) in [
            (1, "delta", "Rechnung Strom", "winrt", vec!["invoice"]),
            (
                2,
                "Alpha",
                "Rechnung Gas",
                "ollama",
                vec!["invoice", "2026"],
            ),
            (3, "charlie", "E-Mail Ausdruck", "winrt", vec!["letter"]),
            (4, "Bravo", "Mietvertrag", "winrt", vec!["contract"]),
            (5, "echo", "100% AND more", "winrt", vec!["in"]),
        ] {
            let doc = store.register(
                title.to_string(),
                String::new(),
                text.to_string(),
                engine.to_string(),
                tags.into_iter().map(String::from).collect(),
            )?;
            store
                .conn
                .execute(
                    "UPDATE documents SET created_at = ?1 WHERE id = ?2",
                    params![format!("2026-12-{day:02}T10:00:00.5+00:00"), doc.id],
                )
                .map_err(|e| CoreError::Storage(e.to_string()))?;
        }
        Ok(store)
    }

    fn titles(store: &CorpusStore, query: &CorpusQuery) -> Result<(Vec<String>, usize), CoreError> {
        let page = store.query_page(query)?;
        Ok((
            page.documents.into_iter().map(|d| d.title).collect(),
            page.total,
        ))
    }

    #[test]
    fn query_page_sorts_by_date_and_title() -> Result<(), CoreError> {
        let store = sample_store()?;
        for (sort, want) in [
            (
                CorpusSort::Newest,
                ["echo", "Bravo", "charlie", "Alpha", "delta"],
            ),
            (
                CorpusSort::Oldest,
                ["delta", "Alpha", "charlie", "Bravo", "echo"],
            ),
            (
                CorpusSort::TitleAsc,
                ["Alpha", "Bravo", "charlie", "delta", "echo"],
            ),
            (
                CorpusSort::TitleDesc,
                ["echo", "delta", "charlie", "Bravo", "Alpha"],
            ),
        ] {
            let (got, total) = titles(
                &store,
                &CorpusQuery {
                    sort,
                    ..CorpusQuery::default()
                },
            )?;
            assert_eq!(got, want, "{sort:?}");
            assert_eq!(total, 5);
        }
        Ok(())
    }

    #[test]
    fn query_page_pages_and_reports_the_full_total() -> Result<(), CoreError> {
        let store = sample_store()?;
        let mut query = CorpusQuery {
            limit: Some(2),
            ..CorpusQuery::default()
        };
        let mut seen = Vec::new();
        for (offset, len) in [(0, 2), (2, 2), (4, 1), (6, 0)] {
            query.offset = offset;
            let (got, total) = titles(&store, &query)?;
            assert_eq!((got.len(), total), (len, 5));
            seen.extend(got);
        }
        assert_eq!(seen, ["echo", "Bravo", "charlie", "Alpha", "delta"]);
        Ok(())
    }

    #[test]
    fn query_page_combines_text_tag_engine_and_date_filters() -> Result<(), CoreError> {
        let store = sample_store()?;
        let by_tag = CorpusQuery {
            tag: Some("invoice".to_string()),
            ..CorpusQuery::default()
        };
        assert_eq!(titles(&store, &by_tag)?.0, ["Alpha", "delta"]);

        // Whole tags only: "in" must not match "invoice".
        let short_tag = CorpusQuery {
            tag: Some("in".to_string()),
            ..CorpusQuery::default()
        };
        assert_eq!(titles(&store, &short_tag)?.0, ["echo"]);

        let combined = CorpusQuery {
            text: "rechn".to_string(),
            engine: Some("winrt".to_string()),
            ..by_tag
        };
        assert_eq!(
            titles(&store, &combined)?,
            (vec!["delta".to_string()], 1usize)
        );

        let recent = CorpusQuery {
            created_from: Some("2026-12-04T00:00:00".to_string()),
            ..CorpusQuery::default()
        };
        assert_eq!(titles(&store, &recent)?.0, ["echo", "Bravo"]);
        Ok(())
    }

    #[test]
    fn search_handles_hyphens_operators_and_punctuation() -> Result<(), CoreError> {
        let store = sample_store()?;
        for (text, want) in [("E-Mail", "charlie"), ("AND", "echo"), ("%", "echo")] {
            let got: Vec<String> = store.search(text)?.into_iter().map(|d| d.title).collect();
            assert_eq!(got, [want], "search {text}");
        }
        Ok(())
    }

    #[test]
    fn facets_list_every_tag_and_engine_once() -> Result<(), CoreError> {
        let facets = sample_store()?.facets()?;
        assert_eq!(facets.tags, ["2026", "contract", "in", "invoice", "letter"]);
        assert_eq!(facets.engines, ["ollama", "winrt"]);
        Ok(())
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
