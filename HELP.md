# OCRCraft Help Center

**Last reviewed:** 2026-12-24

## 1. Getting Started

Launch `ocrcraft-app` for the native GPU desktop studio, or run `ocrcraft-mcp mcp` to expose all commands over stdio MCP to Claude Desktop, Cursor, or Antigravity.

## 2. Usage

- **Welcome Screen:** Pick a starter card (*Quick OCR*, *Book Scan*, or *Document Compare*) or close with `Escape`.
- **Book Scan Rail:** Drag page cards in the left sidebar to reorder pages, use `Ctrl+Click` or `Shift+Click` to multi-select, and click a card to inspect it.
- **Document Compare:** Paste or load Original and Revised text to compute line-level diffs and similarity percentage.

## 3. Tips & Tricks

- Use `Ctrl + Mouse Wheel` (or `Ctrl + +` / `Ctrl + -` / `Ctrl + 0`) to zoom the entire GPU interface smoothly.
- Toggle Light / Dark mode from the top bar theme button.

## 4. Common Pitfalls & Safety

- Unimplemented engines return an explicit `not_implemented` error instead of fabricated OCR text.
- Use `engine = "demo"` only for offline testing and verification.

## 5. Planned Extensions

- Tier 1 (`v0.2.0`): Built-in Windows WinRT OCR, ONNX Indra-OCR 1M, Windows WIA flatbed/ADF scanner, SQLite FTS5 Corpus Depot.
- Tier 2 (`v0.3.0`): Multi-Page PDF Studio with irreversible redaction, word-aligned searchable PDF, `.docx`/`.xlsx`/`.epub` export, free Hot Folders.

## 6. Bundled Skills

- `ocr-expert`: Guidance for choosing OCR engines, preprocessing book scans, and verifying extraction quality.

## 7. Project Files & Docs

- `README.md` -- Overview and feature matrix
- `docs/PRD.md` -- Product Requirements Document
- `docs/TIERED_PLAN.md` -- Delivery roadmap
- `docs/commands.md` -- Full command & MCP tool catalog
- `docs/gaps.md` -- Dated known gaps
