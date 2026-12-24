# OCRCraft - Tiered Delivery Plan

**Last reviewed:** 2026-12-24

| Tier | Target Version | Scope | Exit Gate |
|---|---|---|---|
| **T0** | `v0.1.0` | 3-tier Cargo workspace, `Command::dispatch` bus, `demo` oracle, Document Diff, in-memory Corpus, MCP stdio server, 3-3-1 Welcome screen, Menu Bar, draggable page-card rail, i18n catalogs (`en`, `en-XA`, `ar-XB`), `craft-gates.toml` | `just gates` green, >= 10 tests, MCP stdio probe verified |
| **T1** | `v0.2.0` | Real Windows WinRT OCR (`Windows.Media.Ocr`) + ONNX Runtime (`ort` Indra-OCR 1M), real Windows WIA scanner + Photocopy, SQLite FTS5 Corpus persistence, image deskew/spread-split/shadow-clean/blank-detect, scan canvas with bbox overlays | >= 25 tests, real hardware/engine smoke tests |
| **T2** | `v0.3.0` | Multi-Page PDF Studio (reorder, rotate, drop blanks, irreversible redaction), word-aligned searchable PDF, `.docx`/`.xlsx`/`.epub` export, Confidence Verify loupe (requires an OCR engine that reports real per-word confidence; WinRT OCR does not), Ollama/LM Studio & BYOK cloud engines, free Hot Folders | >= 55 tests, headless `egui_kittest` UI verification, 2nd-agent review |
| **T3** | `v1.0.0` | StoryTold community release: plain `.exe` assets, NSIS installer, 1 week of daily use by Sandra, reviewed multi-locale i18n (`de`, `fr`, `es`, `ja`, `ko`, `zh`) | Full release checklist + signed-off daily use |
