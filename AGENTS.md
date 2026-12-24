# ocrcraft - Agent Guide

## Overview
Pure-Rust 3-tier ArtCraft OCR, scanning, PDF studio, and archival suite (`ocrcraft-core`, `ocrcraft-mcp`, `ocrcraft-app`).

## Standards
- Follows `D:\Dev\repos\mcp-central-docs\standards\RUST_ARTCRAFT_STANDARD.md` and `CRAFT_FLEET_RULES.md`.
- Zero `unsafe`, zero `unwrap_used`/`expect_used`/`panic`/`todo`/`unimplemented`/`unreachable`.
- Zero `../sibling` path dependencies.
- Every user-visible string belongs in `i18n/en.tsv` (plus `en-XA.tsv` and `ar-XB.tsv`).
- No em dash, en dash, or curly quotes in code, docs, or commits.

## Commands
```powershell
just check   # fmt + clippy + test
just gates   # full craft-gates.py quality gate
just run     # launch egui desktop app
just mcp     # run stdio MCP server
```
