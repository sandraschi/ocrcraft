# OCRCraft Help Center

**Last reviewed:** 2026-12-24

## 1. Getting Started

- **Desktop App:** Run `.\start.ps1` (or `cargo run -p ocrcraft-app`) to launch the native GPU studio.
- **CLI & MCP Server:** Run `.\start.ps1 -Mcp` (or `ocrcraft-mcp mcp`) to expose all 39 commands over stdio MCP to Claude Desktop, Cursor, or Antigravity.

## 2. Document & Book Scanning

- **Welcome Screen:** Pick a starter card (*Quick OCR*, *Book Scan Studio*, or *Document Compare*) or close with `Escape`.
- **Load Images or PDFs:** Drag and drop any PNG, JPEG, TIFF, BMP, WebP, or multi-page `.pdf` straight onto the window (or click **Open Files...** on any scan page). Multi-page PDFs are automatically rasterized at 150 DPI via `hayro` into individual draggable page cards.
- **Doc Scan:** For letters, forms and receipts. Scans at 300 DPI from the source chosen in Settings (glass or feeder, optionally duplex). Has photocopy, OCR, the depot and the PDF, Word, RTF and Excel exports.
- **Book Scan:** Lay the open book on the glass and click **Scan Double Page**. With auto-split on (the default) each scan becomes two pages, in right-to-left order if chosen. Use **Split Spread**, **Clean Shadow** and **Rotate 90** for single pages, then export an ebook or PDF. Auto-split never touches Doc Scan or Photo Scan.
- **Pages:** Each scan page keeps its own page list. Drag cards to reorder them and tick the boxes to select several.
- **Run OCR:** Pick an engine (`auto`, `winrt`, `ollama-vlm`, `mistral-ocr`, `deepseek-api`, or `demo`) and click **Run OCR**.

### Invoices and price lists

- With the `winrt` engine, rows that contain numbers are read from left to right, with a tab between the cells. The Excel export puts each cell into its own column. Numbers are exported as text, so change them to numbers in Excel before you add them up.
- An address printed beside the invoice number and date is read together with them, line by line. Drag over the address to read it alone.
- Tables without any numbers are still read in the order Windows OCR gives.

### Watching a folder

- On **Doc Scan**, switch on **Watch a folder** and choose the folder your scanner saves to. New pictures and PDFs are read by themselves while OCRCraft is open. Scans that arrive while it is closed are read the next time you open it.
- Files that are already in the folder when you switch it on are left alone. For those, use **Run Hot Folder...**, which reads everything once and moves the originals to a subfolder `done`.
- The scans stay where they are. Searchable PDFs and sorted copies go to the subfolder `processed`, and the texts go into the Corpus Depot.
- Reading always uses Windows OCR on this computer, whichever engine is selected, so nothing is sent to a web service.
- Subfolders are not included. The same file under another name is read only once.
- If a scan cannot be read, **Not read** appears. Point at it to see the names, or choose **Try Again**.

### Checking the text

- Every word that was found has a box on the scan. Click a word to select it in the text; put the cursor on a word in the text to see it on the scan. **Zoom** enlarges the scan.
- Correct the text as usual. Corrected words get a green box; a red box marks a word that is no longer in the text. Point at such a box to see what was read.
- Drag over an area of the scan, such as an address or a table, to read only that part. If the page already has text, choose **Copy**, **Add to the text** or **Keep only this text**.
- Word boxes need the `winrt` engine. Turning a page or cleaning its shadow removes them; run OCR again to get them back.

## 3. Photo & Slide Scanning + PhotoCraft Handoff

- **Photo Scan, Prints:** Scans the glass at 600 DPI. **Split Photos** crops each print into its own lossless PNG.
- **Photo Scan, Slides & Negatives:** Has no scan button yet, because OCRCraft cannot control a film scanner. Support for the Plustek OpticFilm is [planned](./docs/OPTICFILM_PLAN.md). For now, scan with the program that came with your scanner and open the files here.
- **More about slides:** [Scanning slides and negatives](./docs/help/slide-scanning.md), [Choosing a slide scanner](./docs/help/slide-scanners.md) and [Plustek OpticFilm](./docs/help/opticfilm.md). Short versions are in the app's Help Center.
- **Before and after:** Each repair makes a new page and keeps the original. Drag the divider on the picture to compare it with the picture as you opened it. Rotating a repaired picture ends the comparison.
- **Repair a Whole Folder:** Applies the chosen repairs to every picture directly in a folder (subfolders are not included). Originals are never changed. Results are PNG files in a subfolder named after the repairs, for example `repaired-fading`. Stop at any time; the same folder with the same repairs continues where it ended. To repair a picture again, delete its result first.
- **Capture Modes (CLI and MCP `scan.capture`):** Supports `document`, `photo` (requests 600 DPI color), `slide` (requests 2400 DPI), `negative_color` (C-41 auto-invert), and `negative_bw` (B&W auto-invert). Reports actual driver DPI and any warnings. Note: Windows WinRT `ImageScanner` uses the flatbed source and does not control a transparency/film backlight (unverified on film hardware).
- **Invert Negative:** Removes the C-41 orange film base mask via per-channel black/white normalization and converts negatives into positive images.
- **Despeckle:** Runs a median filter to reduce isolated dust and scratch spots on archival scans.
- **Open in PhotoCraft:** Click **Open in PhotoCraft** to stage a lossless copy + `.photocraft.json` metadata sidecar in `%LOCALAPPDATA%\ocrcraft\photocraft-handoff\` and launch StoryTold PhotoCraft automatically if `photocraft` is on `PATH` or `PHOTOCRAFT_BIN` is set.

## 4. Exporting, Archiving & Cross-Connections

- **Searchable PDF:** Embeds an invisible Unicode Type0 (`Identity-H` + `ToUnicode` CMap) word-aligned text layer over the scan with DPI-scaled page dimensions. From the app it contains the text you see, with your corrections; only pages without any text are read during the export. If the places of the words are not known, Windows OCR is used to find them.
- **Word & Rich Text (`Export DOCX` / `Export RTF`):** Powered by `storytold/craft-libs` (`craft-docx` + `craft-rtf`), preserving headings and bordered tables.
- **Spreadsheets & Ebooks (`Export XLSX` / `Export EPUB`):** Multi-worksheet Excel export (one sheet per Markdown table) and EPUB 3 assembly across all page cards.
- **Auto-Organize & Corpus Depot:** Sorts documents by what they are called (`invoice`, `receipt`, `contract`, `book_page`, `form`, `tax`); if several names appear, the one nearest to the top wins, and without a name typical words decide (also `letter`). English and German only, extracts dates and amounts, files non-overwriting Markdown + scan copies into `<archive>/<category>/<YYYY>/`, and indexes into SQLite FTS5.
- **Send to WikiCraft:** Generates YAML frontmatter + `[[ocr/<tag>]]` wiki-links and writes to the WikiCraft export inbox (or pushes directly via `wikicraft-mcp` when on `PATH`).

### PDF Studio

- Open a PDF with **Open PDF...**, `Ctrl + O` or by dropping it on the page.
- Drag pages in the list or use **Move Up** and **Move Down** to change their order. **Turn Left**, **Turn Right** and **Remove Page** act on the page you see; **Keep Page** brings a removed page back.
- Press **Black Out** and drag over the page to draw a black box. Click a box to remove it.
- **Save as New PDF...** writes a new file. The opened file is never changed.
- A PDF with black boxes is saved as pictures (150 dpi) on every page, so nothing can be recovered from under the boxes, but its text can no longer be searched or copied. Check the new file before you pass it on.
- Password-protected PDFs cannot be changed.

## 5. Tips & Tricks

- Use `Ctrl + Mouse Wheel` to zoom the entire GPU interface smoothly, or **View > Reset Zoom (100%)**.
- Toggle Light / Dark mode from **View > Toggle Light / Dark Theme**.

## 6. Common Pitfalls & Safety

- Unimplemented engines return an explicit `not_implemented` error instead of fabricated OCR text.
- `engine = "auto"` never falls back to `demo`; use `engine = "demo"` only for offline testing.
- OCR confidence is reported as `null` whenever an engine (such as Windows WinRT OCR) does not supply real confidence scores.
- All file outputs (organized archives, split spreads, photo crops, handoff files) allocate unique suffixes (`_2`, `_3`) and never silently overwrite existing files.

## 7. Planned Extensions

- Plustek OpticFilm control: prescan, scan area, automatic edge removal, light and infrared pass.
- Local ONNX Runtime (`ort` Indra-OCR 1M) and an engine reporting real per-word confidence for the Confidence Verify loupe.
- Linux/macOS SANE/eSCL scanner capture.
- Watching a folder while the app is closed.

## 8. Project Files & Docs

- [README.md](./README.md) -- Overview, quick start, and architecture
- [docs/commands.md](./docs/commands.md) -- Full 39-command CLI & MCP catalog
- [docs/PRD.md](./docs/PRD.md) -- Product Requirements Document
- [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) -- Tiered delivery roadmap
- [docs/gaps.md](./docs/gaps.md) -- Dated known gaps
