# OCRCraft - Known Gaps

**Last reviewed:** 2026-12-24

Dated, honest list of what is not built or not yet verified. Items are removed only when implemented and tested.

- **2026-12-24 - Additional OCR engines (`onnx-indra`, `ollama-vlm`, `mistral`, `deepseek`):** Windows WinRT OCR (`winrt`) and `demo` are implemented; ONNX/Ollama/BYOK land next.
- **2026-12-24 - TWAIN / eSCL / SANE capture:** Windows `ImageScanner` (WIA/eSCL) discovery (`scan.list`) and capture (`scan.capture`) are implemented; native TWAIN DSM (`twaindsm.dll`) FFI adapter and Linux/macOS SANE/eSCL capture remain planned.
- **2026-12-24 - Irreversible PDF redaction & EPUB assembly:** Word-aligned searchable PDF (`pdf.create_searchable`), PDF inspect/transform (`pdf.inspect`, `pdf.transform`), and `.docx`/`.xlsx` exports (`export.docx`, `export.xlsx`) are implemented in pure Rust; PDF redaction and EPUB assembly remain planned.
- **2026-12-24 - Additional locales:** `en`, `en-XA`, and `ar-XB` are shipped day one; `de`, `fr`, `es`, `ja`, `ko`, `zh` will be added once fonts and human review are verified.
