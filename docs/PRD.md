# OCRCraft - Product Requirements Document (PRD)

- **Product:** OCRCraft (`ocrcraft`)
- **Version:** `0.8.0` (pre-release; target `v1.0.0` StoryTold Community Release)
- **Owner:** Sandra Schipal
- **Status:** Active
- **Last reviewed:** 2027-01-01

---

## 1. Executive Summary

OCRCraft is a free, open-source, offline-first, pure-Rust desktop application, CLI, and MCP server built to replace commercial "eternal tax" OCR and scanning suites for everyday document digitization, book scanning, photo/slide restoration, PDF organization, redaction, and archival. It also replaces paid scanner programs for light use. It does not aim to support hundreds of scanners: Windows-supported flatbeds and the Plustek OpticFilm family are the target.

OCRCraft compiles to standalone native binaries (`ocrcraft-app.exe` and `ocrcraft-mcp.exe`) with zero Python/Node/Electron runtime overhead, GPU-rendered `egui 0.37` UI, full offline privacy, and first-class MCP automation.

---

## 2. Problem Statement & Positioning

1. **Commercial "eternal tax" suites** lock basic desktop capabilities -- Hot Folders, Document Compare, film/IR restoration, PDF redaction -- behind recurring subscriptions or per-version upgrades.
2. **Existing FOSS tools** (`tesseract`, `ocrmypdf`) are CLI-only, lack a visual page-card workspace, cannot split book spreads or restore faded slides visually, and do not expose an AI-native MCP surface.
3. **Python/Webapp prototypes** (like `ocr-mcp`) require large venvs, localhost ports, and WebView2 wrappers, making them heavy for everyday desktop use.

OCRCraft unifies document OCR, flatbed/ADF/AirScan scanning, book digitization, film/slide restoration tools, PDF studio, and local LLM document chat in one fast native Rust workspace.

---

## 3. Target Personas

1. **Home / Freelance Archivist ("Paperless Office")**: Scans receipts, Austrian/German tax forms, and contracts on USB flatbed/ADF or Wi-Fi AirScan scanners; wants 1-click Photocopy, searchable PDFs, auto-classification/filing, and instant offline full-text search.
2. **Book & Academic Digitizer**: Places open paperbacks on a flatbed or feeds stacks through a duplex ADF; needs selectable/draggable page cards, automatic 2-page spread splitting (including RTL order), gutter-shadow cleanup, blank-page filtering, and EPUB 3 / DOCX / RTF export.
3. **Photo & Film Archivist**: Scans prints on a flatbed, and salvages old slide and negative collections with a Plustek OpticFilm; needs prescan, scan-area selection, automatic edge removal, light control and an infrared pass (all planned), plus flatbed multi-frame auto-crop, negative inversion, infrared dust/scratch cleaning, fade restoration, grain reduction, and 1-click lossless handoff to StoryTold PhotoCraft or LightCraft.
4. **Legal / Compliance Reviewer**: Compares two document revisions (scanned or digital), reorders/rotates/drops PDF pages, and applies irreversible pixel-burned PDF redactions.
5. **AI / Agent Power User**: Drives all 40 commands over stdio MCP (`ocrcraft-mcp`) or chats locally about scanned documents via Ollama inside the desktop app.

---

## 4. Three-Tier Architecture & Shared StoryTold Crates

1. **`ocrcraft-core` (L1)**: Pure Rust domain engine with zero UI or MCP dependencies.
   - Universal `Command::dispatch(&mut self, cmd: Command) -> Result<CommandResult, CoreError>` bus (`#[serde(deny_unknown_fields)]`, 40 commands).
   - **OCR engines**: Windows WinRT OCR (`winrt`, offline default for `auto` -- never silently falls back to cloud or `demo`), deterministic `demo` oracle, local Ollama Vision HTTP (`ollama-vlm`), BYOK cloud (`mistral-ocr`, `deepseek-api`), and planned local ONNX (`onnx-indra`).
   - **Scanning & Hardware**: Windows WinRT `ImageScanner` (flatbed, ADF `FeederConfiguration`, `CanScanDuplex`/`SetDuplex`, folder-diff capture fallback verified on Canon LiDE 400), pure-Rust cross-platform AirScan / eSCL HTTP (`scan.escl_capabilities`, `scan.escl_capture` with multi-page ADF loop and duplex), manual duplex interleaving (`scan.interleave_duplex`), and 1-click Photocopy (`scan.photocopy`).
   - **PDF engine**: `hayro 0.7.1` pure-Rust PDF rasterization (for `.pdf` OCR input and GUI drag-and-drop), `lopdf` word-aligned Unicode searchable PDF (`Type0` `Identity-H` + `ToUnicode` CMap + DPI-preserving MediaBox) for single files (`pdf.create_searchable`) and batches (`pdf.create_searchable_batch`), `pdf.inspect`, `pdf.transform` (with `prune_objects`), and irreversible `pdf.redact` (150 DPI pixel burn-in + hidden-text removal).
   - **Imaging & Book Scan**: `image.rotate`, `image.split_spread`, `image.clean_shadow`, `image.check_blank` -- all preserving source DPI metadata.
   - **Photo & Slide Restoration**: `photo.invert_negative` (C-41 orange-mask removal & B&W), `photo.split_bed` (multi-photo/35mm slide auto-crop), `photo.despeckle`, `photo.ir_clean` (4-channel RGBI or paired RGB+IR dust/scratch inpainting for C-41/E-6 dye films), `photo.restore_fading`, `photo.reduce_grain`.
   - **Exports (via `storytold/craft-libs`)**: `craft-docx` + `craft-wordmodel` (`export.docx`), `craft-rtf` (`export.rtf`), multi-sheet `export.xlsx`, EPUB 3 (`export.epub`), plus `.md`/`.txt`/`.json`. No coupling to internal `pdfcraft-*` crates.
   - **Organizer, Corpus & Ecosystem Bridges**: Whole-word + German compound-stem classification (`organize.classify`), category/year archival (`organize.file`), persistent SQLite FTS5 Corpus Depot (`corpus.*`), free Hot Folders (`batch.process_folder`), WikiCraft bridge (`wikicraft.publish`, `wikicraft.search`), PhotoCraft bridge (`photocraft.send`), and LightCraft bridge (`lightcraft.send`).
2. **`ocrcraft-mcp` (L2)**: `clap` `--json` CLI + stdio JSON-RPC MCP server powered by `craft-mcp-server` and `craft-jsonrpc`, exposing all 40 commands with strict JSON `inputSchema` (`additionalProperties: false`) and zero stdout noise.
3. **`ocrcraft-app` (L3)**: Native `egui 0.37` / `eframe` GPU desktop app calling `ocrcraft-core::dispatch` in-process on background worker threads (zero localhost ports), with devcraft-grade Craft themes, live i18n (`en`, `de`, `fr`, `es`, `ja`, `ko`, `zh`, `en-XA`, `ar-XB`), persisted `prefs.json`, local Ollama Document Chat tab, dedicated Book Scan view, Activity Log tab, and Settings tab.

---

## 5. Feature Matrix & Status (2026-12-25)

| Area | Feature | Status |
|---|---|---|
| **Shell & Craft UX** | 3-3-1 Welcome screen, standard Craft menus, background workers + busy spinner, cached hardware probe | **Shipped** |
| **Shell & Craft UX** | 6 Craft themes (`Midnight Blue`, `Obsidian Slate`, `Forest Pine`, `Paper Light`, `Warm Ivory`, `High Contrast`), persisted `prefs.json` | **Shipped** |
| **Shell & Craft UX** | Live i18n catalog (`en`, `de`, `en-XA`, `ar-XB`, `docs/i18n.md`), Activity Log tab + Open Scans Folder, Settings tab | **Shipped** |
| **Shell & Craft UX** | Additional locales (`fr`, `es`, `ja`, `ko`, `zh`) | **Partial** (translated, not checked by native speakers) |
| **Scan pages** | Doc Scan, Book Scan and Photo Scan (Prints, Slides & Negatives), each with its own page list and fixed scan settings | **Partial** (tested with files; no real scan through the new pages yet) |
| **Scan pages** | Left rail with selectable, drag-and-drop reorderable page cards, multi-select, multi-page PDF drop, auto-OCR after scan | **Shipped** |
| **Scan pages** | Built-in **LLM Document Chat** tab (Ollama `/api/tags` + `/api/chat` grounded on active page OCR text) | **Partial** (built, not run live) |
| **Scan pages** | Text checking: word boxes on the scan, click to find a word, read one area, corrections kept in the searchable PDF | **Partial** (tested with made-up pages; word boxes only with `winrt`) |
| **Scan pages** | **Confidence Verify** (Tab-step low-confidence words); needs an engine that reports confidence | Planned |
| **Scanning** | Windows WinRT `ImageScanner` (flatbed verified on Canon LiDE 400; ADF feeder & duplex built) | **Partial** (flatbed verified; ADF/duplex unverified) |
| **Scanning** | Cross-platform AirScan / eSCL HTTP (`scan.escl_capabilities`, `scan.escl_capture` with ADF/duplex loop) | **Partial** (mock-tested, no real AirScan run) |
| **Scanning** | Manual duplex stack interleaving (`scan.interleave_duplex`) & **1-click Photocopy** (`scan.photocopy` + GUI button) | **Partial** (printed into a PDF file, not yet on paper) |
| **Scanning** | Linux/macOS SANE | Planned |
| **Scanning** | Plustek OpticFilm control: prescan, scan area, automatic edge removal, light, infrared pass ([plan](./OPTICFILM_PLAN.md)) | Planned |
| **Scanning** | Other dedicated film scanners | **Not planned** |
| **OCR Engines** | Windows WinRT OCR (`winrt`), Ollama VLM (`ollama-vlm`), Mistral (`mistral-ocr`), DeepSeek (`deepseek-api`), `demo` | **Shipped** (`winrt`/`demo` verified; HTTP engines partial) |
| **OCR Engines** | Local ONNX Runtime (`ort` Indra-OCR 1M) & engines reporting real per-word confidence | Planned |
| **Book Scan** | Book Scan page, paperback auto-split on scan + RTL order toggle, gutter-shadow cleanup, blank-page check, EPUB 3 | **Shipped** |
| **Photo & Slide** | High-DPI photo/slide/negative modes, C-41/B&W negative inversion, flatbed multi-frame auto-crop, median despeckle | **Shipped** |
| **Photo & Slide** | Before/after view and repair of a whole folder, originals never changed | **Partial** (tested with made-up pictures; no real slides yet) |
| **Photo & Slide** | IR dust/scratch cleaning (`photo.ir_clean`), fade restoration (`photo.restore_fading`), grain reduction (`photo.reduce_grain`) | **Partial** (synthetic tests; no real film scan yet) |
| **Photo & Slide** | 1-click lossless handoff to **PhotoCraft** (`photocraft.send`) & **LightCraft** (`lightcraft.send`) | **Shipped** |
| **Photo & Slide** | Optional AI B&W photo colorization (ComfyUI/DDColor or PhotoCraft/LightCraft pipeline) | Planned |
| **PDF Studio** | Word-aligned Unicode searchable PDF (single & multi-page batch, DPI-accurate MediaBox), `pdf.inspect`, `pdf.transform`, irreversible `pdf.redact` | **Shipped** |
| **PDF Studio** | PDF Studio page: page previews, reorder, turn, remove, draw redaction boxes, save as a new PDF | **Partial** (tested with made-up PDFs; no real documents yet) |
| **PDF Studio** | Redaction above 150 DPI and text kept searchable on pages without redactions | Planned |
| **Exports** | `.docx` (`craft-docx`), `.rtf` (`craft-rtf`), multi-sheet `.xlsx`, `.epub`, `.md`/`.txt`/`.json` | **Shipped** |
| **Compare & Archive** | Side-by-side line diff, document classifier & category/year filer, SQLite FTS5 Corpus Depot, WikiCraft bridge | **Shipped** |
| **Automation** | Free Hot Folders (`batch.process_folder`) with collision-safe output stems | **Shipped** |
| **Automation** | Watched folder on Doc Scan while the app is open (`winrt` only) | Implemented, tested with made-up scans only |
| **Automation** | Watching a folder while the app is closed | Planned |
| **MCP** | Pure stdio JSON-RPC MCP server (`craft-mcp-server`) exposing all 40 commands with strict JSON schemas; agents get only the folders they are given | **Shipped** |
| **OCR Engines** | All pages of a TIFF, turned pages, choice of language, scans above the size limit of Windows OCR | Implemented, tested with made-up pages only |

---

## 6. Quality, Safety & Containment Guardrails

1. **Zero-panic policy:** `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented, clippy::unreachable)]`.
2. **Honesty & privacy:** `auto` OCR engine selection is strictly local-only (never silently uploads to cloud or falls back to `demo`). Unimplemented paths return explicit `CoreError::NotImplemented`.
3. **No data loss:** Never silently overwrite user files; always allocate unique output suffixes. A scan without readable text is never filed or moved.
4. **No sibling path deps:** Builds cleanly from a fresh git clone (`storytold/craft-libs` pinned by git revision).
5. **Automated gates:** `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (176 tests on 2026-12-26, including a schema round-trip for every MCP command), `glyph_allowlist_forbids_tofu_symbols`, and `craft-gates.py all` (5/5 green).
6. **Release floor:** Stay `< 1.0.0` until T2 hardening and sustained daily hardware verification are complete.

---

## 7. Non-Goals

- Bundling PyTorch/CUDA weights inside the installer (local VLMs and optional AI colorizers connect over HTTP or sibling Craft apps).
- Cloud user accounts, telemetry, licensing servers, or subscription paywalls.
- Full DTP / vector-PDF layout editing (owned by StoryTold's `pdfcraft` / `wordcraft`).
