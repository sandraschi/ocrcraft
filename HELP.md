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

- Unimplemented engines and `.pdf` inputs in `ocr.process` return an explicit `not_implemented` error instead of fabricated OCR text.
- `engine = "auto"` never falls back to `demo`; use `engine = "demo"` only for offline testing and verification.
- OCR confidence is reported as `null` whenever an engine (such as Windows WinRT OCR) does not supply real confidence scores.

## 5. Planned Extensions

- PDF page rasterization for direct `.pdf` input to `ocr.process`.
- Local ONNX Runtime (`ort` Indra-OCR 1M) and an engine that supplies real per-word confidence for the Confidence Verify loupe.
- Native TWAIN DSM (`twaindsm.dll`) and Linux/macOS SANE/eSCL scanner capture.
- Irreversible PDF redaction (pixel burn-in + text-stream removal) and free Hot Folders.

## 6. Bundled Skills

- `ocr-expert`: Guidance for choosing OCR engines, preprocessing book scans, and verifying extraction quality.

## 7. Project Files & Docs

- `README.md` -- Overview and feature matrix
- `docs/PRD.md` -- Product Requirements Document
- `docs/TIERED_PLAN.md` -- Delivery roadmap
- `docs/commands.md` -- Full command & MCP tool catalog
- `docs/gaps.md` -- Dated known gaps
