# Handover: OCRCraft 0.7.0, final build

**Written:** 2026-12-26 19:17 by claude (Claude Opus 5.6)

Continues `HANDOVER_2026-12-26_1815_claude-ocrcraft_beta-0.7.0.md`; what that file says still holds, except
for the points below. Nothing was pushed, tagged, released or submitted.

## What changed

- `37a25e4`: the form text says when pages leave the PC.
- `1a91549`: the MCP server accepts a byte-order mark before the first message (Windows PowerShell 5.1), with
  a test.
- `592f0db`: formatting.

## Last concrete action

`scripts/release.ps1` on `592f0db`: 177 tests passed, 0 failed. `dist/` holds these files, not the ones from
`6fd5b48` that `BUILD_LOG.md` lists; the checksums are in `dist/SHA256SUMS.txt`.

Checked with the packaged programs and other files: a three-page TIFF with turned pages, noise, a missing file,
file names with dots, a searchable PDF, the watched folder, the window. Over MCP: outside files, `..`, junction,
hard link, network path and a write into the read folder all refused.

## Next step

Sandra decides on push and release: `scripts/release.ps1 -Publish`. The GitHub description names another
company's product; a new text is suggested in `docs/STORYTOLD_BETA_TODO.md`.

## Not checked

Setup file, bundle in Claude Desktop, a PC without the development tools, a real scanner, printing, the cloud
engines, CI on GitHub.
