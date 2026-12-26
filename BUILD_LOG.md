# Build Log - OCRCraft

## v0.7.0 - 2026-12-26 (built locally, not published)

- **Built by**: claude (Claude Opus 5.6, Claude Code session on Goliath), from commit `6fd5b48` with a clean tree.
- **NSIS gate**: the audit of v0.6.0 still holds. No ports, sidecar or web frontend were added; the
  installer script is unchanged.
- **Gates**: fmt, clippy, 176 tests (43 app, 98 + 20 core, 10 + 5 mcp), cargo deny and craft-gates green.
- **New in the build**: app icon, portable zip with the window as `ocrcraft.exe`, bundle for Claude Desktop.
- **Artifacts** (bytes): `ocrcraft-app.exe` 38785024, `ocrcraft-mcp.exe` 23254528,
  `ocrcraft-0.7.0-setup.exe` 18298885, `ocrcraft-0.7.0-windows-x64-portable.zip` 25768766,
  `ocrcraft-v0.7.0.mcpb` 9979474, `SHA256SUMS.txt`.
- **Found while building**: `LICENSE-APACHE` held only the short notice. The full text is in now, and in the zip.
- **Failed once**: `folder_repair_reports_back_to_the_page` ran out of its 10 seconds while other builds
  were running. It may now wait up to a minute; what it checks is unchanged.
- **Tried**: both programs from the unpacked zip, in another folder and with an empty profile: welcome
  screen, a three-page fax with a turned page in dark and light mode, MCP with allowed and refused
  folders, a searchable PDF written and read back, exit codes 0, 1 and 2.
- **Known limits**: not signed. The installer and the bundle for Claude Desktop hold no licence files;
  the shared installer script has no place for them.
- **Not verified**: the 0.7.0 installer itself, the bundle inside Claude Desktop, a PC without
  development tools, the CI workflow on GitHub.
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
