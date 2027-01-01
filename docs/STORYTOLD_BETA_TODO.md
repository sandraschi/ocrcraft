# Storytold Beta Request - OCRCraft

**Target:** https://getartcraft.com/beta (four fields: app name, email, repo, description)
**Prepared:** 2026-12-26 for version 0.7.0, which is on GitHub as source, but not released.

## The request (ready to paste after the release)

**App name:** OCRCraft

**Email:** (Sandra fills this in)

**Repo:** https://github.com/sandraschi/ocrcraft

**Description:**

> OCRCraft is the paper intake for the craft suite: it takes a pile of paper and gives the other apps files they can work with. It reads scans, photos of pages, faxes and PDFs on the PC itself with the text recognition of Windows, turns pages that lie on their side, reads invoices row by row, and lets you check every word against the scan. The result is a searchable PDF, Word, Excel or e-book file, filed by kind and year and found again by full-text search. A watched folder reads whatever the scanner saves there. Book pages are split at the spine, and photos from one scan are cut apart and handed to PhotoCraft or LightCraft. Every function is a command: the window, the command line and the MCP server share them, and an agent only gets the folders you name. It reads offline; pages go to a cloud engine only if you have stored a key for one and it is selected. Pure Rust, no unsafe code, MIT OR Apache-2.0. Windows only. Beta: scanning was tried with one flatbed; document feeders and network scanners were not.

## How it differs from "Scan & OCR" in PdfCraft

PdfCraft already makes the PDF you have open searchable. A reviewer will ask what OCRCraft adds:

- it starts at the paper: scanner, feeder, photocopy, watched folder, a whole folder at once;
- it files: kind of document, date, amount, archive by year, search over everything read;
- it keeps tables as columns for Excel;
- it handles books, prints and slides, not only documents;
- agents and scripts can run all of it.

If someone only wants one PDF made searchable, PdfCraft is the better tool, and saying so helps.

## Ready

- [x] Both licence files, `NOTICE`, `ATTRIBUTION.md`, `PRIVACY.md`, `SECURITY.md`, `ACCESSIBILITY.md`, `deny.toml`
- [x] The app starts no PowerShell or command window; photocopies are printed through the Windows print system
- [x] No unsafe code, no path dependencies outside the repo
- [x] Welcome screen on the 3-3-1 pattern, Help Center, Ctrl + mouse wheel zoom
- [x] Agent folders required, with a test that starts the real program
- [x] Plain exes, installer, portable zip with `ocrcraft.exe` in it, bundle for Claude Desktop, `SHA256SUMS.txt`
- [x] App icon drawn by our own script
- [x] Product names of others removed from the README and the app, except file formats, integrations and the scanner family OCRCraft plans to support

## Open

- [x] Pushed, and the first CI run passed (2026-12-26).
- [ ] Release 0.7.0 (Sandra). The files in `dist/` have to be built again first, because printing and the names for screen readers changed since. The only release on GitHub is the pre-release 0.5.0.
- [x] GitHub description, changed on 2026-12-26 to: `Paper intake for Windows: scans, faxes and PDFs become searchable PDFs, Word and Excel files, read on your own PC. Pure Rust, CLI and MCP.`
- [ ] Email and Submit (Sandra)
- [ ] A PC without development tools
- [ ] Someone who uses a screen reader
- [x] Start `explorer.exe` by its full path (four places in the app). The rules ask for that with programs of Windows
- [ ] A real document feeder, a network scanner, a real photocopy, real slides
- [ ] The scanner guides in `docs/help/` name scanners and scanner programs. They are buying and compatibility advice; a reviewer may still want the program names out.
- [ ] The Storytold standards themselves are not kept in this repo. The points above were judged from the fleet's summary of them.
