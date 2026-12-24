---
name: ocr-expert
description: Guidance for choosing OCR engines, preprocessing book scans, and verifying document extraction quality in OCRCraft.
---

# OCRCraft Expert Skill

Use `ocrcraft-mcp` commands in this order:
1. Run `system.status` and `engine.list` to see which OCR engines are active.
2. Run `ocr.process` with an available engine (`demo` in v0.1.0; `winrt` / `onnx-indra` in v0.2.0).
3. Use `diff.compare` to verify changes between document revisions.
4. Store verified extractions in the Corpus Depot with `corpus.register` and retrieve them via `corpus.search`.
