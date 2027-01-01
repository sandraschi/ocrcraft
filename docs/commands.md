# OCRCraft Command Catalog

**Last reviewed:** 2026-12-26

Every command below is dispatched identically by `ocrcraft-mcp` (CLI `--json` and MCP stdio `tools/call`) and `ocrcraft-app` (in-process). MCP lists the names with `_` instead of the dot.

| Command ID | Description |
|---|---|
| `system.status` | Return app version, available OCR engines, and corpus stats |
| `engine.list` | List registered OCR engines and their availability |
| `ocr.languages` | List the languages that the Windows reader can read on this PC |
| `ocr.process` | Run OCR on a document path using the selected engine |
| `diff.compare` | Compare two texts and return similarity, summary, hunks, and unified diff |
| `corpus.register` | Register an OCR document in the local Corpus Depot |
| `corpus.search` | Search the Corpus Depot by text query or tag |
| `corpus.list` | List registered documents in the Corpus Depot |
| `scan.list` | List connected WIA/TWAIN/eSCL scanners |
| `scan.capture` | Capture a scan from a connected flatbed or feeder scanner |
| `scan.escl_capabilities` | Query capabilities of an AirScan / eSCL network scanner over HTTP |
| `scan.escl_capture` | Capture a scan over HTTP from an AirScan / eSCL network scanner |
| `scan.interleave_duplex` | Interleave odd and even page stacks from a manual duplex scan into reading order |
| `image.rotate` | Rotate a scanned page image by 90, 180, or 270 degrees |
| `image.split_spread` | Split a two-page book spread along the center spine gutter |
| `image.clean_shadow` | Normalize uneven book-spine lighting and gutter shadows |
| `image.check_blank` | Detect whether a scanned page image is effectively blank |
| `pdf.create_searchable` | Run OCR on an image or PDF and build a word-aligned searchable PDF |
| `pdf.create_searchable_batch` | Run OCR on multiple images or PDFs in order and combine them into one searchable PDF |
| `pdf.inspect` | Inspect a PDF and return page count, rotations, and text previews |
| `pdf.transform` | Reorder, drop, and rotate pages in a PDF |
| `pdf.redact` | Irreversibly burn solid black redaction boxes into PDF pages (150 or 300 DPI; strips text on redacted pages while keeping unredacted pages searchable by default) |
| `export.docx` | Export OCR text and Markdown tables to a Word .docx file |
| `export.rtf` | Export OCR text and Markdown tables to a Rich Text Format .rtf file |
| `export.xlsx` | Export OCR tables or structured lines to an Excel .xlsx workbook |
| `export.epub` | Assemble scanned book chapters into an EPUB 3 ebook |
| `organize.classify` | Classify an OCR document by category, date, amount, and suggested tags |
| `organize.file` | File a scanned document and Markdown sidecar into a category/year archive |
| `wikicraft.publish` | Publish an OCR document with wiki-links directly into WikiCraft |
| `wikicraft.search` | Search related pages in a running WikiCraft instance |
| `photo.invert_negative` | Invert a scanned C-41 color or B&W film negative into a positive image |
| `photo.split_bed` | Auto-crop multiple photos or mounted 35mm slides from a single flatbed scan |
| `photo.despeckle` | Apply a median dust and scratch cleanup pass to a scanned photo or slide |
| `photocraft.send` | Stage a scanned photo or slide with metadata and open it in StoryTold PhotoCraft |
| `lightcraft.send` | Stage a scanned photo or slide with metadata and open it in StoryTold LightCraft |
| `photo.ir_clean` | Remove dust and scratches using an infrared channel (RGBI 4-channel or paired IR scan) for C-41/E-6 dye films |
| `photo.restore_fading` | Correct archival color-fade cast on aged slides and prints via per-channel black/white point rebalancing |
| `photo.reduce_grain` | Apply edge-preserving film grain reduction (light, medium, heavy) to a scanned slide or negative |
| `scan.photocopy` | 1-click photocopy: scan page(s) from the connected scanner and send directly to the default system printer |
| `batch.process_folder` | Run Hot Folder batch OCR, searchable PDF export, and auto-organization on an inbox folder |
| `image.deskew` | Detect and straighten small-angle slant on a scanned page image while preserving DPI |
| `shoebox.process` | Turn a pile of receipt scans or PDFs into one searchable PDF plus an Excel ledger with date, shop, amount, and scan links |
| `film.list` | Check Plustek OpticFilm driver readiness and list detected or mock film scanners (Slice 1) |
