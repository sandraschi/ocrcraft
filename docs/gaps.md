# OCRCraft - Known Gaps

**Last reviewed:** 2026-12-24

Dated, honest list of what is not built or not yet verified. Items are removed only when implemented and tested.

- **2026-12-24 - Additional OCR engines (`onnx-indra`, `ollama-vlm`, `mistral`, `deepseek`):** Windows WinRT OCR (`winrt`), Ollama VLM (`ollama-vlm`), Mistral OCR (`mistral-ocr`), DeepSeek API (`deepseek-api`), and `demo` are wired (supporting both raster images and `.pdf` files via `hayro` rasterization); local ONNX Runtime (`ort` Indra-OCR 1M) and engines reporting real per-word confidence remain planned.
- **2026-12-24 - TWAIN / SANE capture & film transparency backlight:** Windows `ImageScanner` (WIA/eSCL) discovery/capture (`scan.list`, `scan.capture`) and pure-Rust cross-platform AirScan / eSCL HTTP capture (`scan.escl_capabilities`, `scan.escl_capture`) are implemented. However, WinRT `ImageScanner` does not control a transparency/film backlight (unverified on film/slide hardware), and native TWAIN DSM (`twaindsm.dll`) and Linux/macOS SANE capture remain planned.
- **2026-12-24 - Visual PDF redaction UI & watched-folder daemon:** Irreversible PDF redaction (`pdf.redact`, 150 DPI pixel burn-in + hidden-text removal), multi-page searchable PDF (`pdf.create_searchable_batch`), and one-shot Hot Folder batch digitization (`batch.process_folder`) are implemented in `ocrcraft-core`; interactive canvas redaction-box drawing in `ocrcraft-app` and a continuous background folder watcher remain planned.
- **2026-12-24 - Additional locales:** `en`, `en-XA`, and `ar-XB` are shipped day one; `de`, `fr`, `es`, `ja`, `ko`, `zh` will be added once fonts and human review are verified.
