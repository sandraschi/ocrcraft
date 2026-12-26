# OCRCraft Help Center

**Last reviewed:** 2026-12-26

## 1. Getting Started

- **Desktop App:** Open **OCRCraft** from the Start menu, or `ocrcraft.exe` from the portable zip. If you built it from source, run `.\start.ps1` (or `cargo run -p ocrcraft-app`).
- **First page:** Choose **Doc Scan**, put a page on the scanner and click **Scan Page**, or drop a picture or PDF onto the window. Scans are read at once; for files, click **Run OCR**. Then choose **Export**.

![Doc Scan: page list on the left, scan with word boxes in the middle, text on the right](./docs/images/doc-scan.png)

- **CLI & MCP Server:** `ocrcraft-mcp` offers all 40 commands to scripts and agents; see [Agents](#agents).

## 2. Document & Book Scanning

- **Welcome Screen:** Pick a starter card (*Quick OCR*, *Book Scan Studio*, or *Document Compare*) or close with `Escape`.
- **Load Images or PDFs:** Drag and drop any PNG, JPEG, TIFF, BMP, WebP, or multi-page `.pdf` straight onto the window (or click **Open Files...** on any scan page). Every page of a PDF or a multi-page TIFF becomes a page card of its own; PDF pages are drawn at 300 DPI.
- **Doc Scan:** For letters, forms and receipts. Scans at 300 DPI from the source chosen in Settings (glass or feeder, optionally duplex). Has photocopy, OCR, the depot and the PDF, Word, RTF and Excel exports.
- **Book Scan:** Lay the open book on the glass and click **Scan Double Page**. With auto-split on (the default) each scan becomes two pages, in right-to-left order if chosen. Use **Split Spread**, **Clean Shadow** and **Rotate 90** for single pages, then export an ebook or PDF. Auto-split never touches Doc Scan or Photo Scan.
- **Pages:** Each scan page keeps its own page list. Drag cards to reorder them and tick the boxes to select several.
- **Run OCR:** Pick an engine (`auto`, `winrt`, `ollama-vlm`, `mistral-ocr` or `deepseek-api`) and click **Run OCR**. `auto` and `winrt` read on this PC. `mistral-ocr` and `deepseek-api` send the page to that web service.
- **Language:** By default the languages of your Windows account are used. If the text is in another one, choose it beside the engine. Only installed languages are listed. To add one, open the Windows Settings, **Time & language**, **Language & region**, and add the language with its text recognition feature. Not every language has it.
- **Turned pages:** If a page looks like nonsense, OCRCraft tries it on its side and upside down and shows it upright from then on. The scan itself is not changed; the turned copy is in `%LOCALAPPDATA%\ocrcraft\pages`. This works with `auto` and `winrt`.
- **Notes above the text** say what was noticed, for example that no text was found or that the result looks like noise.

### Invoices and price lists

![An invoice with its rows lined up in the text](./docs/images/invoice.png)

- With the `winrt` engine, rows that contain numbers are read from left to right, with a tab between the cells. The Excel export puts each cell into its own column. Numbers are exported as text, so change them to numbers in Excel before you add them up.
- An address printed beside the invoice number and date is read together with them, line by line. Drag over the address to read it alone.
- Tables without any numbers are still read in the order Windows OCR gives.

### Watching a folder

- On **Doc Scan**, switch on **Watch a folder** and choose the folder your scanner saves to. New pictures and PDFs are read by themselves while OCRCraft is open. Scans that arrive while it is closed are read the next time you open it.
- Files that are already in the folder when you switch it on are left alone. For those, use **Run Hot Folder...**, which reads everything once and moves the originals to a subfolder `done`.
- The scans stay where they are. Searchable PDFs and sorted copies go to the subfolder `processed`, and the texts go into the Corpus Depot.
- Reading always uses Windows OCR on this computer, whichever engine is selected, so nothing is sent to a web service.
- Subfolders are not included. The same file under another name is read only once.
- If a scan cannot be read, or nothing readable is found on it, **Not read** appears and the scan is not filed. Point at it to see the names, or choose **Try Again**.

### Checking the text

- Every word that was found has a box on the scan. Click a word to select it in the text; put the cursor on a word in the text to see it on the scan. **Zoom** enlarges the scan.
- Correct the text as usual. Corrected words get a green box; a red box marks a word that is no longer in the text. Point at such a box to see what was read.
- Drag over an area of the scan, such as an address or a table, to read only that part. If the page already has text, choose **Copy**, **Add to the text** or **Keep only this text**.
- Word boxes need the `winrt` engine. Turning a page or cleaning its shadow removes them; run OCR again to get them back.

## 3. Photo & Slide Scanning + PhotoCraft Handoff

![A faded slide with the divider between before and after](./docs/images/photo-scan.png)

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
- **Auto-Organize & Corpus Depot:** Sorts documents by what they are called (`invoice`, `receipt`, `contract`, `book_page`, `form`, `tax`); if several names appear, the one nearest to the top wins, and without a name typical words decide (also `letter`). English and German only, extracts dates and amounts, files non-overwriting Markdown + scan copies into `<archive>/<category>/<YYYY>/` (documents without a date go into `undated`), and indexes into SQLite FTS5.
- **Send to WikiCraft:** Generates YAML frontmatter + `[[ocr/<tag>]]` wiki-links and writes to the WikiCraft export inbox (or pushes directly via `wikicraft-mcp` when on `PATH`).

### PDF Studio

![PDF Studio with the page list and a page](./docs/images/pdf-studio.png)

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
- `engine = "auto"` never uses a web service. The engine `demo` makes up text for tests; it is not offered anywhere, but still works if a test asks for it by name.
- OCR confidence is reported as `null` whenever an engine (such as Windows WinRT OCR) does not supply real confidence scores.
- All file outputs (organized archives, split spreads, photo crops, handoff files) allocate unique suffixes (`_2`, `_3`) and never silently overwrite existing files.

## Agents

An agent such as Claude can use OCRCraft over MCP. It has to be told which folders it may use:

```powershell
ocrcraft-mcp mcp --automation-read-root D:\Scans --automation-write-root D:\ScansDone
```

- Both are required, and the server does not start without them. Repeat a flag for more folders. The bundle for Claude Desktop (`.mcpb`) asks for the two folders when you install it.
- The agent can read both kinds of folders, and write only in the second kind. Links that lead out, network folders and files with a second name elsewhere (hard links) are refused.
- A hot folder that is emptied (`move_processed`) must be in a write folder. Results without a path of their own go into the write folder.
- **The Corpus Depot is not limited:** an agent can search every text in it, also those you saved in the window.
- An agent can also scan and photocopy if a scanner is connected, and use a cloud engine if its key is set.
- A folder that another program swaps for a link in the moment between the check and the opening is not caught.

For scripts, `ocrcraft-mcp run <command> --params <json>` has no folder limits. It ends with 0 if the command worked, 1 if it failed and 2 if the parameters are no valid JSON. A hot folder counts as worked even if single files failed: look at `failed_count` and `review_count`.

## If something does not work

| What you see | What to do |
|---|---|
| Windows warns about an unknown publisher | The programs are not signed. Compare the file with `SHA256SUMS.txt` on the release page, then choose **More info** and **Run anyway**. |
| No scanner is found | Check that the scanner appears in the Windows Settings under **Bluetooth & devices**, **Printers & scanners**. A network scanner that speaks AirScan (eSCL) can be entered by its address in OCRCraft's Settings. Film scanners are not supported yet. |
| **Scan Page** fails or never starts | Close other scanning programs and try again. Only one program can use the scanner at a time. |
| No text was found, or it is nonsense | Choose the language of the page beside the engine. Scan at 300 DPI or more. Handwriting is not read reliably. |
| The language is not in the list | Add it in the Windows Settings; see **Language** [above](#2-document--book-scanning). |
| There are no boxes on the scan | Only `auto` and `winrt` give word places. Run OCR again after turning or cleaning a page. |
| A photocopy does not come out | It goes to the default printer of Windows. Check which one that is, and open its print queue. The page is printed in its real size; larger pages are made to fit. |
| A scan in the watched folder is not read | The app must be open. Subfolders and files that were there before you switched it on are left alone. Point at **Not read** to see the names. |
| The PDF can no longer be searched | You blacked something out. Every page is saved as a picture then; run OCR on the new file. |

Still stuck? The **Activity Log** in the app names the last errors. Please [open an issue](https://github.com/sandraschi/ocrcraft/issues) and copy the line into it, without private text.

## Where your files are

| What | Where |
|---|---|
| Scans | `%LOCALAPPDATA%\ocrcraft\scans` |
| Upright copies of turned pages | `%LOCALAPPDATA%\ocrcraft\pages` |
| Corpus Depot (all texts you saved) | `%LOCALAPPDATA%\ocrcraft\corpus.db` |
| Settings | `%LOCALAPPDATA%\ocrcraft\prefs.json` and `skin.json` |

Uninstalling leaves this folder alone. Copy it to keep a backup.

## 7. Planned Extensions

- Plustek OpticFilm control: prescan, scan area, automatic edge removal, light and infrared pass.
- Local ONNX Runtime (`ort` Indra-OCR 1M) and an engine reporting real per-word confidence for the Confidence Verify loupe.
- Linux/macOS SANE/eSCL scanner capture.
- Watching a folder while the app is closed.

## 8. Project Files & Docs

- [README.md](./README.md) -- Overview, quick start, and architecture
- [docs/commands.md](./docs/commands.md) -- Full 40-command CLI & MCP catalog
- [docs/PRD.md](./docs/PRD.md) -- Product Requirements Document
- [docs/TIERED_PLAN.md](./docs/TIERED_PLAN.md) -- Tiered delivery roadmap
- [docs/gaps.md](./docs/gaps.md) -- Dated known gaps
