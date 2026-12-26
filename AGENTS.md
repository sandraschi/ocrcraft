# ocrcraft - Agent Guide

## Overview
Pure-Rust 3-tier ArtCraft OCR, scanning, PDF studio, and archival suite (`ocrcraft-core`, `ocrcraft-mcp`, `ocrcraft-app`).

## Standards
- Follows `D:\Dev\repos\mcp-central-docs\standards\RUST_ARTCRAFT_STANDARD.md` and `CRAFT_FLEET_RULES.md`.
- Zero `unsafe`, zero `unwrap_used`/`expect_used`/`panic`/`todo`/`unimplemented`/`unreachable`.
- Zero `../sibling` path dependencies.
- Every user-visible string belongs in all nine catalogs in `i18n/`; a test compares their keys.
- A new command needs an arm in `roots.rs` that says which files it touches, a schema in `ocrcraft-mcp`, and a line in `docs/commands.md` and `mcpb/manifest.json`.
- No em dash, en dash, or curly quotes in code, docs, or commits.

## Commands
```powershell
just check   # fmt + clippy + test
just gates   # full craft-gates.py quality gate
just run     # launch egui desktop app
just mcp D:\Scans D:\ScansDone   # run stdio MCP server with a folder to read and one to write
```
