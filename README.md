# OCRCraft

Offline-first, pure-Rust desktop OCR, scanning, PDF studio, and document archival suite -- a FOSS replacement for ABBYY FineReader PDF.

- **Single-binary native desktop app (`ocrcraft-app`)** rendered on the GPU via `egui 0.37` (zero Python, zero Node, zero WebView2, zero localhost ports).
- **CLI & MCP stdio server (`ocrcraft-mcp`)** sharing the exact same typed `Command::dispatch` bus in `ocrcraft-core`.
- **Version:** `0.5.0` | **License:** MIT OR Apache-2.0 | **Last reviewed:** 2026-12-24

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
| Universal `Command::dispatch` bus (CLI + MCP + GUI) | Implemented | Shared typed commands and JSON responses |
| MCP `2024-11-05` stdio JSON-RPC server + `commands --json` | Implemented | Pure JSON-RPC on stdout; logs on stderr |
| Document Diff engine (line hunks, similarity %, unified diff) | Implemented | `diff.compare` in `ocrcraft-core` |
| Deterministic `demo` OCR engine oracle | Implemented | Offline tests and headless verification |
| In-memory Corpus Store & search (`corpus.*`) | Implemented | SQLite FTS5 persistence planned for Tier 1 |
| 3-3-1 Welcome screen + Craft Menu Bar + `Ctrl+Wheel` zoom + Light/Dark theme | Implemented | `egui 0.37` with compile-time i18n (`en`, `en-XA`, `ar-XB`) |
| Draggable & selectable page-card rail (Book Scan / Workspace) | Partial | Card rail scaffolded in `ocrcraft-app`; image thumbnail loading in Tier 1 |
| Windows WinRT OCR (`Windows.Media.Ocr`) & ONNX (`ort`) engines | Planned | Tier 1 (v0.2.0) |
| Native Windows WIA flatbed/ADF scanning & Photocopy | Planned | Tier 1 (v0.2.0) |
| PDF Studio (reorder, rotate, drop blanks, irreversible redaction) | Planned | Tier 2 (v0.3.0) |
| Word-aligned searchable PDF, `.docx`, `.xlsx`, `.epub` export | Planned | Tier 2 (v0.3.0) |
| Free Hot Folders & Ollama/BYOK VLM routing | Planned | Tier 2 (v0.3.0) |

## Documentation

- [docs/PRD.md](./docs/PRD.md) -- Product Requirements Document
- [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) -- Tiered delivery roadmap
- [docs/commands.md](./docs/commands.md) -- Command & MCP tool catalog
- [docs/gaps.md](./docs/gaps.md) -- Honest dated gap tracker
- [HELP.md](./HELP.md) -- In-app Help Center content
- [CHANGELOG.md](./CHANGELOG.md) -- Release history
