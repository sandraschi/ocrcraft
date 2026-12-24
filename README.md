# OCRCraft

Offline-first, pure-Rust desktop OCR, scanning, PDF studio, and document archival suite -- a FOSS replacement for ABBYY FineReader PDF.

- **Single-binary native desktop app (`ocrcraft-app`)** rendered on the GPU via `egui 0.37` (zero Python, zero Node, zero WebView2, zero localhost ports).
- **CLI & MCP stdio server (`ocrcraft-mcp`)** sharing the exact same typed `Command::dispatch` bus in `ocrcraft-core`.
- **Version:** `0.1.1` (pre-release) | **License:** MIT OR Apache-2.0 | **Last reviewed:** 2026-12-24

## Install

```powershell
# Build from source (requires Rust 1.85+)
git clone https://github.com/sandraschi/ocrcraft
cd ocrcraft
cargo build --release --workspace
```

Run the desktop app or MCP server:

```powershell
# Desktop app
cargo run -p ocrcraft-app

# CLI command catalog
cargo run -q -p ocrcraft-mcp -- commands --json

# MCP stdio server (Claude Desktop / Cursor / Antigravity)
cargo run -q -p ocrcraft-mcp -- mcp
```

## Feature Matrix

| Feature | Status | Notes |
|---|---|---|
| 3-tier Pure-Rust workspace (`ocrcraft-core`, `ocrcraft-mcp`, `ocrcraft-app`) | Implemented | Zero `unsafe`, zero-panic lints, zero sibling path deps |
| Universal `Command::dispatch` bus (23 commands: CLI + MCP + GUI) | Implemented | Shared typed commands and JSON responses |
| MCP `2024-11-05` stdio JSON-RPC server + `commands --json` | Implemented | Real `inputSchema`, `isError`, `ping`, notification handling |
| Windows WinRT OCR (`Windows.Media.Ocr`) with word bounding boxes | Implemented | Built-in offline Windows 10/11 OCR (`winrt` / `auto`); raster images only (`.pdf` returns `NotImplemented`) |
| Ollama Vision (`ollama-vlm`) & BYOK cloud (`mistral-ocr`, `deepseek-api`) | Implemented | Optional HTTP engines via `ureq` |
| Deterministic `demo` OCR engine oracle | Implemented | Explicit `engine = "demo"` only; `auto` never falls back to `demo` |
| Persistent SQLite FTS5 Corpus Depot (`corpus.*`) | Implemented | BM25 full-text search via bundled `rusqlite` |
| Windows `ImageScanner` (WIA/eSCL) discovery & capture (`scan.list`, `scan.capture`) | Implemented | Flatbed and feeder/ADF capture on Windows |
| Image preprocessing (`image.rotate`, `split_spread`, `clean_shadow`, `check_blank`) | Implemented | Pure-Rust `image` crate pipeline, non-overwriting outputs |
| Word-aligned Unicode searchable PDF (`pdf.create_searchable`) | Implemented | Type0 Identity-H `ToUnicode` CMap, DPI-scaled MediaBox (150 DPI fallback) |
| PDF inspect & transform (`pdf.inspect`, `pdf.transform`) | Implemented | Reorder, drop (with `prune_objects`), rotate pages |
| OpenXML & EPUB 3 export (`export.docx`, `export.xlsx`, `export.epub`) | Implemented | Inline tables + headings in `.docx`, multi-sheet `.xlsx`, EPUB 3 with `dcterms:modified` |
| Document Diff (`diff.compare`), Organizer (`organize.*`), WikiCraft bridge (`wikicraft.*`) | Implemented | Line hunks, whole-word category classifier, non-overwriting archival, WikiCraft inbox/CLI/HTTP |
| Native `egui 0.37` desktop UI with GPU textures & draggable page-card rail | Implemented | 3-3-1 Welcome screen, Menu Bar, `Ctrl+Wheel` zoom, Light/Dark theme, compile-time i18n (`en`, `en-XA`, `ar-XB`) |
| PDF input rasterization in `ocr.process` | Planned | Currently returns `NotImplemented` for `.pdf` paths |
| Irreversible PDF redaction & Confidence Verify loupe | Planned | Requires pixel burn-in + OCR engine with real per-word confidence |
| Local ONNX Runtime (`ort` Indra-OCR 1M), native TWAIN/SANE, Hot Folders | Planned | Tracked in [docs/gaps.md](./docs/gaps.md) and [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) |

## Documentation

- [docs/PRD.md](./docs/PRD.md) -- Product Requirements Document
- [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) -- Tiered delivery roadmap
- [docs/commands.md](./docs/commands.md) -- Command & MCP tool catalog
- [docs/gaps.md](./docs/gaps.md) -- Honest dated gap tracker
- [HELP.md](./HELP.md) -- In-app Help Center content
- [CHANGELOG.md](./CHANGELOG.md) -- Release history
