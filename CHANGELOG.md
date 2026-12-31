# Changelog

All notable changes to `ocrcraft` are documented here.

## [0.8.0] - 2026-12-31

- New: the window speaks nine languages, and has more skins. Most translations are machine-made and unreviewed.
- Photocopies are printed through Windows directly, without PowerShell.
- More fields and buttons have names for screen readers.
- Fixed: Copy and paste work with other programs, web links open in the browser, and languages such as Japanese and Chinese show up properly.

## [0.7.0] - 2026-12-26

- Fixed multi-page TIFFs, the usual format of faxes and many scanners, being read only up to the first page. All pages are read now: as text, for searchable PDFs, in hot and watched folders and in the window, where each page gets a card.
- Fixed pages on their side or upside down giving nonsense that was filed as if it were text. Such pages are turned and read; the searchable PDF and the window show them upright. The scan itself is not changed.
- Added a choice of language to the window and to every command that reads (`language`), and the command `ocr.languages`. A language Windows cannot read is named, with the place in Settings to add it.
- Added warnings when no text or only noise was found. Hot folders and watched folders leave such files where they are and report them as `needs_review`.
- Fixed very large scans, such as A4 at 1200 dpi, being refused. They are scaled for reading, and the word places still fit the original.
- Fixed spaces after every character of Japanese and Chinese text.
- PDF pages are read at 300 instead of 150 DPI.
- Fixed amounts written before the currency (`12,50 EUR`) not being found.
- Fixed documents without a date being filed under today's year. They go into `undated`, and dates that do not exist are ignored.
- Fixed the MCP server refusing the first message of a client started from Windows PowerShell 5.1 (byte-order mark).
- Fixed file names such as `scan..1.png` being refused. Only `..` as a folder is refused.
- **Changed:** `ocrcraft-mcp mcp` needs `--automation-read-root` and `--automation-write-root`, and an agent can use files only in these folders.
- **Changed:** `ocrcraft-mcp run` ends with 1 if the command failed and with 2 if the parameters are no valid JSON. It always ended with 0.
- MCP lists the tools with `_` instead of a dot; both spellings work.
- The `demo` engine is no longer offered or counted. A saved setting with it becomes `auto`.
- The scan page shows a note while an engine is selected that sends pages to a web service.
- Fixed a specially made PDF ending the program (RUSTSEC-2026-0187), and updated the libraries for PDF, zip and SQLite.
- Added an app icon, a portable zip, a bundle for Claude Desktop, `PRIVACY.md`, `SECURITY.md`, `NOTICE`, `ATTRIBUTION.md`, `deny.toml` and a CI workflow.
- Photocopies are printed through the Windows print system, in their real size. Until now, PowerShell opened the program that prints pictures, which could show a window of its own.
- Added `ACCESSIBILITY.md`, help for common problems and more pictures; the README now starts with what a user needs.
- Screen readers now hear the names of the page buttons, page lists, depot entries, choice lists and settings fields. Before, most of them had none.

## [0.6.0] - 2026-12-25

- Added a Windows installer (`just release-dry`). It needs no administrator rights, and uninstalling keeps scans, depot and settings.
- The installed app no longer opens a console window, and starts on a Windows without the Visual C++ runtime.
- Fixed invoices being filed under tax because they mention VAT or a tax number. Documents are now sorted by what they are called, such as invoice, tax assessment or rental contract, and words mentioned in passing no longer become tags.
- Added a watched folder to Doc Scan: while the app is open, new scans in a folder are read by themselves with Windows OCR, get a searchable PDF and go into the Corpus Depot. The scans stay where they are, and files that were already there are left alone.
- Fixed tables being pulled apart by Windows OCR: invoices and price lists are now read row by row, with a tab between the cells. Text printed in columns stays as it was. The text field lines the cells up in columns, numbers at the decimal comma and headings above their numbers.
- Excel export puts the cells of such rows into columns of their own.
- Added text checking to Doc Scan and Book Scan: boxes show the words found on the scan, a click on a word selects it in the text, and the scan can be enlarged.
- Added reading only one area: drag over a part of the scan, then copy its text, add it or keep only it.
- Fixed searchable PDFs from the app ignoring corrected text and reading every page again. They now contain the text shown in the app.
- Exporting one page as a searchable PDF no longer freezes the window.
- Added a PDF Studio page: open a PDF, change the page order, turn or remove pages and black out private parts with the mouse, then save a new PDF. The opened file is never changed.
- Fixed `pdf.transform` keeping the content of dropped pages in the file when a bookmark or link still pointed at them.
- Fixed `pdf.transform` losing page size, fonts and rotation that a PDF defines for a group of pages. Protected PDFs are now refused.
- Fixed `pdf.redact` leaving temporary page pictures behind when it failed.
- Added a before/after view to Photo Scan: drag the divider to compare a repaired photo with the picture as opened.
- Added folder repair to Photo Scan (negatives, fading, dust, grain). Originals are never changed, and a stopped run can continue.
- Photo repairs now run in the background, so the window no longer freezes on large scans.
- Planned full control of Plustek OpticFilm scanners: prescan, scan area, automatic edge removal, light and infrared pass (`docs/OPTICFILM_PLAN.md`). Not built yet.
- Added help pages on scanning slides, choosing a slide scanner and the OpticFilm family, with short versions in the Help Center in all languages.
- Replaced Workspace with three scan pages, each with its own page list: Doc Scan, Book Scan and Photo Scan (Prints, Slides & Negatives).
- Fixed the book auto-split setting also splitting ordinary document scans. It now applies to Book Scan only and is on by default for new installs.
- Fixed Book Scan using whatever scan mode was last picked elsewhere. Each page now has fixed settings; books and photos always use the glass.
- Auto-OCR now reads every newly scanned page, not only the last one.
- Removed the typed file path field, the scan mode picker and the default scan mode setting from the app. The CLI and MCP modes are unchanged.

## [0.1.1] - 2026-12-24

- Adopted `hayro` (`0.7.1`) for pure-Rust PDF page rasterization in `ocr.process` and `ocrcraft-app` drag-and-drop.
- Adopted `storytold/craft-libs` (`craft-docx`, `craft-rtf`, `craft-wordmodel`, `craft-mcp-server`, `craft-jsonrpc`) for spec-compliant `.docx` / `.rtf` export and bounded MCP stdio framing.
- Added Photo & Slide Scanner pipeline (`photo.invert_negative`, `photo.split_bed`, `photo.despeckle`, high-DPI/negative `scan.capture` modes) and StoryTold PhotoCraft handoff (`photocraft.send`), bringing the command catalog to 28 commands.
- Added `start.ps1` pure-Rust launcher and aligned `README.md`, `HELP.md`, `docs/PRD.md`, and `docs/gaps.md` to community Craft app conventions (including explicit StoryTold/ArtCraft independence notice).
- Reset workspace version to `0.1.1` (honest pre-T2 versioning while below the 50-test T2 floor and with redaction/TWAIN/ONNX still open).
- Fixed F1 data-loss hazards: unique stem allocation in `organize.file`, `imaging.rs` derived paths, and `wikicraft.publish` inbox files; propagated SQLite corpus registration errors.
- Fixed F2 `ocr.process`: validate input file existence before running any engine (including `demo`), and removed silent `auto -> demo` fallback.
- Fixed F3 & F4 searchable PDF: switched invisible text layer to PDF 1.5 Type0 `Identity-H` font with `ToUnicode` CMap (full Unicode + spaces between words) and DPI-based MediaBox scaling (PNG `pHYs` / JPEG JFIF, 150 DPI fallback).
- Fixed F5 OCR confidence honesty: changed `CommandResult::Ocr.confidence` to `Option<f32>` and removed all hardcoded confidence constants.
- Fixed F6 MCP protocol: exposed real per-tool JSON `inputSchema` for all 23 commands, set `isError: true` on failed tool calls, added `ping` handler, silenced unknown notifications, and rejected malformed `--params` JSON in CLI `run`.
- Fixed F7 PDF input in `ocr.process`: return explicit `CoreError::NotImplemented` for `.pdf` paths instead of raw WinRT decode errors.
- Second pass: whole-word boundary matching in `organize.classify`, `pdf.transform` bounds checking and `prune_objects()`, multi-sheet `.xlsx`, inline tables + headings + borders in `.docx`, unique book ID + `dcterms:modified` in `.epub`, URL-encoded `wikicraft.search`, `PATH` lookup for `wikicraft-mcp`, and live TCP reachability probe for `ollama-vlm`.

## [0.5.0] - 2026-12-24 (pre-reset historical tag)

- Added Document Organizer (`organize.classify` and `organize.file`): auto-detects category (`tax`, `invoice`, `receipt`, `contract`, `book_page`, `form`, `letter`), dates, monetary amounts, tags, and files scans + Markdown sidecars into `<archive>/<category>/<YYYY>/` while indexing into SQLite FTS5.
- Added WikiCraft cross-connection (`wikicraft.publish` and `wikicraft.search`): generates YAML frontmatter + `[[ocr/<tag>]]` wiki-links, writes to the WikiCraft export inbox, and pushes directly via `wikicraft-mcp page-save` when installed locally.
- Wired 1-click **Auto-Organize** and **Send to WikiCraft** buttons into `ocrcraft-app`.

## [0.4.0] - 2026-12-24

- Added pure-Rust EPUB 3 ebook assembler (`export.epub`).
- Added local Ollama Vision (`ollama-vlm`) and BYOK cloud (`mistral-ocr`, `deepseek-api`) HTTP OCR engines via `ureq`.
- Upgraded `ocrcraft-app` `egui 0.37` desktop UI with real GPU image textures, live scanner capture, engine selector, Rotate/Split Spread/Clean Shadow actions, Searchable PDF/DOCX/XLSX/EPUB exports, live FTS5 Corpus Depot search, and 3-3-1 Welcome readiness pills.

## [0.3.0] - 2026-12-24

- Added live Windows `ImageScanner` capture (`scan.capture`) supporting flatbed, feeder/ADF, and auto sources.
- Added pure-Rust PDF engine (`lopdf`): word-aligned searchable PDF (`pdf.create_searchable`), PDF page inspector (`pdf.inspect`), and page reorder/drop/rotate transform (`pdf.transform`).
- Added pure-Rust OpenXML exporters (`export.docx` and `export.xlsx`) with Markdown heading and table support.

## [0.2.0] - 2026-12-24

- Added real offline Windows WinRT OCR (`Windows.Media.Ocr`) with word-level bounding boxes (`engine = "winrt"` / `"auto"`).
- Upgraded Corpus Depot to persistent SQLite FTS5 with BM25 full-text search (`rusqlite` bundled).
- Added pure-Rust image pipeline (`image.rotate`, `image.split_spread`, `image.clean_shadow`, `image.check_blank`).
- Added live Windows `ImageScanner` (WIA/eSCL) discovery via `scan.list` and cross-platform scanner protocol model (`Wia`, `Twain`, `Escl`, `Sane`).

## [0.1.0] - 2026-12-24

- Initial day-one Pure-Rust ArtCraft 3-tier workspace (`ocrcraft-core`, `ocrcraft-mcp`, `ocrcraft-app`).
- Universal `Command::dispatch` bus with `system.status`, `engine.list`, `ocr.process`, `diff.compare`, `corpus.register`, `corpus.search`, `corpus.list`, and `scan.list`.
- Deterministic `demo` OCR oracle, real line-level Document Diff engine, and in-memory Corpus store.
- Pure stdio MCP `2024-11-05` JSON-RPC server + `clap` `--json` CLI.
- Native `egui 0.37` desktop app with 3-3-1 Welcome screen, standard Craft Menu Bar, `Ctrl+Wheel` zoom, Light/Dark vector toggle, compile-time i18n (`en`, `en-XA`, `ar-XB`), and draggable page-card sidebar.
