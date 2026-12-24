# OCRCraft - Known Gaps

**Last reviewed:** 2026-12-24

Dated, honest list of what is not built or not yet verified. Items are removed only when implemented and tested.

- **2026-12-24 - Additional OCR engines (`onnx-indra`, `ollama-vlm`, `mistral`, `deepseek`):** Windows WinRT OCR (`winrt`), Ollama VLM (`ollama-vlm`), Mistral OCR (`mistral-ocr`), DeepSeek API (`deepseek-api`), and `demo` are wired (supporting both raster images and `.pdf` files via `hayro` rasterization); local ONNX Runtime (`ort` Indra-OCR 1M) and engines reporting real per-word confidence remain planned.
- **2026-12-24 - TWAIN / eSCL / SANE capture & film transparency backlight:** Windows `ImageScanner` (WIA/eSCL) discovery (`scan.list`) and flatbed/feeder capture (`scan.capture`) are implemented, reporting actual driver DPI and warnings; however, WinRT `ImageScanner` does not control a transparency/film backlight (unverified on film/slide hardware). Native TWAIN DSM (`twaindsm.dll`) and Linux/macOS SANE/eSCL capture remain planned.
- **2026-12-24 - Irreversible PDF redaction & Hot Folders:** Word-aligned Unicode searchable PDF (`pdf.create_searchable`), PDF inspect/transform (`pdf.inspect`, `pdf.transform`), Office/ebook exports (`export.docx`, `export.rtf`, `export.xlsx`, `export.epub`), and photo/slide processing (`photo.*`, `photocraft.send`) are implemented in pure Rust; irreversible PDF redaction (pixel burn-in + content stream text removal) and free Hot Folders remain planned.
- **2026-12-24 - Additional locales:** `en`, `en-XA`, and `ar-XB` are shipped day one; `de`, `fr`, `es`, `ja`, `ko`, `zh` will be added once fonts and human review are verified.
