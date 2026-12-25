# Build Log - OCRCraft

## v0.6.0 - 2026-12-25 (installer built locally, not published)

- **Built by**: claude (Claude Opus 5.6, Claude Code session on Goliath), first installer of this repo.
- **Version**: 0.1.1 to 0.6.0, because GitHub already has a v0.5.0 pre-release that was built from 0.1.1.
- **NSIS gate**: `TAURI_PRODUCTION_PITFALLS.md` Phase 1 read. A to H, J and K are Tauri, web frontend,
  Python sidecar and MCPB items and do not apply: no ports, no sidecar. I (locked files) is covered by
  the check for a running app in the shared craft installer.
- **Fixed before the build**: the release app opened a console window; console helpers would have
  flashed up one of their own; the programs needed the Visual C++ runtime (now linked in).
- **Scaffold**: only `release.ps1`, `craft-common.ps1` and `craft-installer.nsi` were taken from
  `mcp-central-docs\templates\craft-app`, unchanged. The full sync was not run, as it also replaces
  `start.ps1`, `start.bat`, `CLAUDE.md` and parts of `AGENTS.md`.
- **Gates**: fmt, clippy, 139 tests (38 app, 92 core, 9 mcp) and craft-gates green, run beside
  `release.ps1 -SkipGates -AllowDirty`; the sources were committed unchanged afterwards.
- **Artifacts**: `ocrcraft-app.exe` (34.9 MB), `ocrcraft-mcp.exe` (20.2 MB),
  `ocrcraft-0.6.0-setup.exe` (16.2 MB), `SHA256SUMS.txt`.
- **Tried**: silent install, install over it, start without a console window, clean exit, uninstall.
  Start menu and uninstall entries appear and go away; the user's data folder was not touched.
- **Known limits**: not signed; the app has no icon yet; a silent install (`/S`) waits at a message
  while the app is open (shared template).
- **Not verified**: a PC without the Visual C++ runtime or development tools, the setup pages by hand,
  printing and sending to WikiCraft from the installed app.
