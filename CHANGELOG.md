# Changelog

All notable changes to `ocrcraft` are documented here.

## [0.5.0] - 2026-12-24

- Added Document Organizer (`organize.classify` and `organize.file`): auto-detects category (`tax`, `invoice`, `receipt`, `contract`, `book_page`, `form`, `letter`), dates, monetary amounts, tags, and files scans + Markdown sidecars into `<archive>/<category>/<YYYY>/` while indexing into SQLite FTS5.
- Added WikiCraft cross-connection (`wikicraft.publish` and `wikicraft.search`): generates YAML frontmatter + `[[ocr/<tag>]]` wiki-links, writes to the WikiCraft export inbox, and pushes directly via `wikicraft-mcp page-save` when installed locally.
- Wired 1-click **Auto-Organize** and **Send to WikiCraft** buttons into `ocrcraft-app`.

## [0.4.0] - 2026-12-24

- Added pure-Rust EPUB 3 ebook assembler (`export.epub`).
- Added local Ollama Vision (`ollama-vlm`) and BYOK cloud (`mistral-ocr`, `deepseek-api`) HTTP OCR engines via `ureq`.
- Upgraded `ocrcraft-app` `egui 0.37` desktop UI with real GPU image textures, live scanner capture, engine selector, Rotate/Split Spread/Clean Shadow actions, Searchable PDF/DOCX/XLSX/EPUB exports, live FTS5 Corpus Depot search, and 3-3-1 Welcome readiness pills.

## [0.3.0] - 2026-12-24

- Added live Windows `ImageScanner` capture (`scan.capture`) supporting flatbed, feeder/ADF, and auto sources.
- Added pure-Rust PDF engine (`lopdf`): word-aligned searchable PDF (`pdf.create_searchable`), PDF page inspector (`pdf.inspect`), and page reorder/drop/rotate transform (`pdf.transform`).
- Added pure-Rust OpenXML exporters (`export.docx` and `export.xlsx`) with Markdown heading and table support.

## [0.2.0] - 2026-12-24

- Added real offline Windows WinRT OCR (`Windows.Media.Ocr`) with word-level bounding boxes (`engine = "winrt"` / `"auto"`).
- Upgraded Corpus Depot to persistent SQLite FTS5 with BM25 full-text search (`rusqlite` bundled).
- Added pure-Rust image pipeline (`image.rotate`, `image.split_spread`, `image.clean_shadow`, `image.check_blank`).
- Added live Windows `ImageScanner` (WIA/eSCL) discovery via `scan.list` and cross-platform scanner protocol model (`Wia`, `Twain`, `Escl`, `Sane`).

## [0.1.0] - 2026-12-24

- Initial day-one Pure-Rust ArtCraft 3-tier workspace (`ocrcraft-core`, `ocrcraft-mcp`, `ocrcraft-app`).
- Universal `Command::dispatch` bus with `system.status`, `engine.list`, `ocr.process`, `diff.compare`, `corpus.register`, `corpus.search`, `corpus.list`, and `scan.list`.
- Deterministic `demo` OCR oracle, real line-level Document Diff engine, and in-memory Corpus store.
- Pure stdio MCP `2024-11-05` JSON-RPC server + `clap` `--json` CLI.
- Native `egui 0.37` desktop app with 3-3-1 Welcome screen, standard Craft Menu Bar, `Ctrl+Wheel` zoom, Light/Dark vector toggle, compile-time i18n (`en`, `en-XA`, `ar-XB`), and draggable page-card sidebar.
