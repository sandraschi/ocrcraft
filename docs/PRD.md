# OCRCraft - Product Requirements Document (PRD)

- **Product:** OCRCraft (`ocrcraft`)
- **Version:** `0.1.0`
- **Owner:** Sandra Schipal
- **Status:** Active
- **Last reviewed:** 2026-12-24

## 1. Mission

Replace commercial "eternal tax" OCR suites (ABBYY FineReader PDF, Adobe Acrobat Pro) with a fast, offline-first, single-binary pure-Rust desktop app, CLI, and MCP server.

## 2. Three-Tier Architecture

1. **`ocrcraft-core` (L1)**: Zero UI/MCP dependencies. Owns `Command::dispatch`, OCR engine trait, image preprocessing, PDF operations, document diff, export writers, and corpus storage.
2. **`ocrcraft-mcp` (L2)**: `clap` `--json` CLI + stdio JSON-RPC MCP server exposing every `Command` cleanly with zero stdout noise.
3. **`ocrcraft-app` (L3)**: Native `egui 0.37` / `eframe` GPU desktop app calling `ocrcraft-core::dispatch` directly in-process with zero localhost ports.

## 3. Core Workflows

- **Quick Capture & OCR**: Paste screenshot (`Ctrl+V`), drop file, or trigger WIA scan -> instant OCR via built-in WinRT/ONNX or local Ollama VLM / BYOK cloud.
- **Book Scan Studio**: Left rail of selectable, drag-and-drop reorderable page cards; facing-page spread split; gutter-shadow cleanup; chapter detection; EPUB assembly.
- **Confidence Verify**: Step through low-confidence words (`Tab` -> edit -> `Enter`) with a zoomed scan crop above the editor.
- **PDF Studio**: Inspect page thumbnails, reorder, rotate, auto-drop blank pages, and apply irreversible redactions.
- **Document Compare**: Side-by-side and unified diff between two documents or scans.
- **Corpus Depot & Hot Folders**: Offline full-text searchable archive (SQLite FTS5) fed automatically by watched folders.

## 4. Guardrails

- `#![forbid(unsafe_code)]` and `#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::todo, clippy::unimplemented, clippy::unreachable)]`.
- Every user-visible string comes from `i18n/*.tsv` (`en`, `en-XA`, `ar-XB` day one).
- Unimplemented paths return explicit `CoreError::NotImplemented`, never fake success.
- Zero `../sibling` Cargo path dependencies.
