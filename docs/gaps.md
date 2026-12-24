# OCRCraft - Known Gaps

**Last reviewed:** 2026-12-24

Dated, honest list of what is not built or not yet verified. Items are removed only when implemented and tested.

- **2026-12-24 - PDF input rasterization in `ocr.process`:** `ocr.process` currently accepts raster image files (PNG, JPEG, TIFF, BMP, WebP). Passing a `.pdf` file returns `NotImplemented` until a pure-Rust or PDFium page rasterizer is wired.
- **2026-12-24 - Additional OCR engines (`onnx-indra`, `ollama-vlm`, `mistral`, `deepseek`):** Windows WinRT OCR (`winrt`), Ollama VLM (`ollama-vlm`), Mistral OCR (`mistral-ocr`), DeepSeek API (`deepseek-api`), and `demo` are wired; local ONNX Runtime (`ort` Indra-OCR 1M) and engines reporting real per-word confidence remain planned.
- **2026-12-24 - TWAIN / eSCL / SANE capture:** Windows `ImageScanner` (WIA/eSCL) discovery (`scan.list`) and capture (`scan.capture`) are implemented; native TWAIN DSM (`twaindsm.dll`) FFI adapter and Linux/macOS SANE/eSCL capture remain planned.
- **2026-12-24 - Irreversible PDF redaction:** Word-aligned searchable PDF (`pdf.create_searchable`), PDF inspect/transform (`pdf.inspect`, `pdf.transform`), and `.docx`/`.xlsx`/`.epub` exports (`export.docx`, `export.xlsx`, `export.epub`) are implemented in pure Rust; irreversible PDF redaction (pixel burn-in + content stream text removal) remains planned.
- **2026-12-24 - Additional locales:** `en`, `en-XA`, and `ar-XB` are shipped day one; `de`, `fr`, `es`, `ja`, `ko`, `zh` will be added once fonts and human review are verified.
