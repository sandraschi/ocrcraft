# OCRCraft - Product Requirements Document (PRD)

- **Product:** OCRCraft (`ocrcraft`)
- **Version:** `0.1.1` (pre-release)
- **Owner:** Sandra Schipal
- **Status:** Active
- **Last reviewed:** 2026-12-24

## 1. Mission

Replace commercial "eternal tax" OCR and scanning suites (ABBYY FineReader PDF, VueScan, SilverFast) with a fast, offline-first, single-binary pure-Rust desktop app, CLI, and MCP server.

## 2. Three-Tier Architecture & Shared Crates

1. **`ocrcraft-core` (L1)**: Zero UI/MCP dependencies. Owns `Command::dispatch`, OCR engines (WinRT + Ollama/Mistral/DeepSeek HTTP + demo oracle), `hayro` pure-Rust PDF rasterization, `lopdf` searchable PDF + transform, `craft-docx`/`craft-rtf`/XLSX/EPUB exporters, `photo` film/slide pipeline, `organizer`, SQLite FTS5 `corpus`, `scanner`, and WikiCraft / PhotoCraft bridges.
2. **`ocrcraft-mcp` (L2)**: `clap` `--json` CLI + stdio JSON-RPC MCP server powered by `storytold/craft-libs` (`craft-mcp-server` + `craft-jsonrpc`) exposing all 39 commands with real JSON `inputSchema` and zero stdout noise.
3. **`ocrcraft-app` (L3)**: Native `egui 0.37` / `eframe` GPU desktop app calling `ocrcraft-core::dispatch` directly in-process with zero localhost ports.

## 3. Core Workflows

- **Quick Capture, Photocopy & OCR**: Drop any image or multi-page `.pdf` (rasterized via `hayro`), trigger Windows `ImageScanner` (flatbed/ADF/duplex) or AirScan/eSCL HTTP capture, or use 1-click **Photocopy** (`scan.photocopy`) to scan straight to the default printer -> instant OCR via built-in WinRT or local Ollama VLM / BYOK cloud.
- **Book Scan Studio**: Left rail of selectable, drag-and-drop reorderable page cards; paperback spread auto-split (with RTL support); gutter-shadow cleanup; blank-page detection; manual duplex interleaving; EPUB 3 assembly.
- **Photo & Slide Scanning + PhotoCraft / LightCraft Bridge**: High-DPI photo/slide/negative capture modes, C-41 and B&W film negative inversion, multi-photo/slide flatbed auto-crop, median despeckle, VueScan-inspired infrared dust/scratch cleaning (`photo.ir_clean` on RGBI or paired RGB+IR scans for dye-based C-41/E-6 films), archival color-fade restoration (`photo.restore_fading`), edge-preserving film grain reduction (`photo.reduce_grain`), and 1-click lossless handoff to StoryTold PhotoCraft or LightCraft. AI B&W photo colorization (optional local ComfyUI/DDColor or PhotoCraft/LightCraft integration) is planned.
- **Confidence Verify (Planned)**: Step through low-confidence words (`Tab` -> edit -> `Enter`) with a zoomed scan crop above the editor (requires an OCR engine that reports real per-word confidence).
- **PDF Studio**: Word-aligned Unicode searchable PDF (`Type0` `Identity-H` + `ToUnicode` CMap + DPI-scaled MediaBox), page inspect/reorder/rotate/drop, and planned irreversible redaction.
- **Document Compare, Organizer & WikiCraft**: Side-by-side line diff, whole-word category/date/amount archival, persistent SQLite FTS5 Corpus Depot, WikiCraft publishing/search, and planned free Hot Folders.

## 4. Guardrails

- `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented, clippy::unreachable)]`.
- Every user-visible string comes from `i18n/*.tsv` (`en`, `en-XA`, `ar-XB` day one).
- Unimplemented paths return explicit `CoreError::NotImplemented`, never fake success.
- Zero `../sibling` Cargo path dependencies.
- Never silently overwrite user files; always allocate unique output suffixes.
