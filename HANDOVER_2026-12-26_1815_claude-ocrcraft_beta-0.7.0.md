# Handover: OCRCraft 0.7.0, ready to publish

**Written:** 2026-12-26 18:15 by claude-ocrcraft (Claude Opus 5.6)

## Task

Sandra: "get organcraft, giscraft, splatcraft and ocrcraft ready for submission as good as you can".
This session did OCRCraft only.

## State

Version 0.7.0 is committed on `main`, local only. origin/main is at `42a361d`. Nothing was pushed, tagged,
released or submitted. The files in `dist/` were built from `6fd5b48`; `BUILD_LOG.md` lists them.

What changed is in `CHANGELOG.md`, what is open in `docs/STORYTOLD_BETA_TODO.md` and `docs/gaps.md`.

## Next step

Sandra decides on push and release. `scripts/release.ps1 -Publish` tags, pushes and uploads. Then the CI
workflow runs for the first time.

## Watch out

- The CI tests read real pages. If the GitHub runner has no Windows text recognition and cannot add it,
  they fail there although they pass here.
- `ocrcraft-mcp mcp` needs two folder flags now. Existing agent settings without them stop working.
- Two libraries changed much for the crafted PDF fix (lopdf 0.42, hayro 0.10). Only PDFs that we made
  ourselves were read since.
- The Windows TIFF encoder writes fax pages inverted. Turn the bits first when making test files.

## Not done, on purpose

- Shoebox (pile of receipts to one PDF plus a sheet): not started, listed in `docs/gaps.md`.
- Splitting the four large source files.
- The product names in the scanner guides (`docs/help/`): Sandra's decision.
- No scanner, printer, cloud service, Ollama, PhotoCraft, LightCraft or WikiCraft was used.
- The open `need` traces ask for a check by an agent other than claude. They are still open, and
  0.7.0 needs one too.
