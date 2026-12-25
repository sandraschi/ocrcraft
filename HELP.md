# OCRCraft Help Center

**Last reviewed:** 2026-12-24

## 1. Getting Started

- **Desktop App:** Run `.\start.ps1` (or `cargo run -p ocrcraft-app`) to launch the native GPU studio.
- **CLI & MCP Server:** Run `.\start.ps1 -Mcp` (or `ocrcraft-mcp mcp`) to expose all 39 commands over stdio MCP to Claude Desktop, Cursor, or Antigravity.

## 2. Document & Book Scanning

- **Welcome Screen:** Pick a starter card (*Quick OCR*, *Book Scan Studio*, or *Document Compare*) or close with `Escape`.
- **Load Images or PDFs:** Drag and drop any PNG, JPEG, TIFF, BMP, WebP, or multi-page `.pdf` straight onto the window (or use **Load File**). Multi-page PDFs are automatically rasterized at 150 DPI via `hayro` into individual draggable page cards.
- **Book Scan Rail:** Drag page cards in the left sidebar to reorder pages, use `Ctrl+Click` or `Shift+Click` to multi-select, and use **Rotate 90**, **Split Spread**, and **Clean Shadow** to prep facing book pages.
- **Run OCR:** Pick an engine (`auto`, `winrt`, `ollama-vlm`, `mistral-ocr`, `deepseek-api`, or `demo`) and click **Run OCR**.

## 3. Photo & Slide Scanning + PhotoCraft Handoff

- **Capture Modes (`scan.capture`):** Supports `document`, `photo` (requests 600 DPI color), `slide` (requests 2400 DPI), `negative_color` (C-41 auto-invert), and `negative_bw` (B&W auto-invert). Reports actual driver DPI and any warnings. Note: Windows WinRT `ImageScanner` uses the flatbed source and does not control a transparency/film backlight (unverified on film hardware; requires native TWAIN).
- **Invert Negative:** Removes the C-41 orange film base mask via per-channel black/white normalization and converts negatives into positive images.
- **Split Bed Photos:** Place multiple prints or mounted 35mm slides on one flatbed scan and click **Split Bed Photos** to auto-crop each frame into its own lossless PNG card.
- **Despeckle:** Runs a median filter to reduce isolated dust and scratch spots on archival scans.
- **Open in PhotoCraft:** Click **Open in PhotoCraft** to stage a lossless copy + `.photocraft.json` metadata sidecar in `%LOCALAPPDATA%\ocrcraft\photocraft-handoff\` and launch StoryTold PhotoCraft automatically if `photocraft` is on `PATH` or `PHOTOCRAFT_BIN` is set.

## 4. Exporting, Archiving & Cross-Connections

- **Searchable PDF:** Embeds an invisible Unicode Type0 (`Identity-H` + `ToUnicode` CMap) word-aligned text layer over the scan with DPI-scaled page dimensions.
- **Word & Rich Text (`Export DOCX` / `Export RTF`):** Powered by `storytold/craft-libs` (`craft-docx` + `craft-rtf`), preserving headings and bordered tables.
- **Spreadsheets & Ebooks (`Export XLSX` / `Export EPUB`):** Multi-worksheet Excel export (one sheet per Markdown table) and EPUB 3 assembly across all page cards.
- **Auto-Organize & Corpus Depot:** Classifies documents by whole-word rules (`tax`, `invoice`, `receipt`, `contract`, `book_page`, `form`, `letter`), extracts dates and amounts, files non-overwriting Markdown + scan copies into `<archive>/<category>/<YYYY>/`, and indexes into SQLite FTS5.
- **Send to WikiCraft:** Generates YAML frontmatter + `[[ocr/<tag>]]` wiki-links and writes to the WikiCraft export inbox (or pushes directly via `wikicraft-mcp` when on `PATH`).

## 5. Tips & Tricks

- Use `Ctrl + Mouse Wheel` to zoom the entire GPU interface smoothly, or **View > Reset Zoom (100%)**.
- Toggle Light / Dark mode from **View > Toggle Light / Dark Theme**.

## 6. Common Pitfalls & Safety

- Unimplemented engines return an explicit `not_implemented` error instead of fabricated OCR text.
- `engine = "auto"` never falls back to `demo`; use `engine = "demo"` only for offline testing.
- OCR confidence is reported as `null` whenever an engine (such as Windows WinRT OCR) does not supply real confidence scores.
- All file outputs (organized archives, split spreads, photo crops, handoff files) allocate unique suffixes (`_2`, `_3`) and never silently overwrite existing files.

## 7. Planned Extensions

- Local ONNX Runtime (`ort` Indra-OCR 1M) and an engine reporting real per-word confidence for the Confidence Verify loupe.
- Native TWAIN DSM (`twaindsm.dll`) and Linux/macOS SANE/eSCL scanner capture.
- Irreversible PDF redaction (pixel burn-in + text-stream removal) and free Hot Folders.

## 8. Project Files & Docs

- [README.md](./README.md) -- Overview, quick start, and architecture
- [docs/commands.md](./docs/commands.md) -- Full 39-command CLI & MCP catalog
- [docs/PRD.md](./docs/PRD.md) -- Product Requirements Document
- [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) -- Tiered delivery roadmap
- [docs/gaps.md](./docs/gaps.md) -- Dated known gaps
