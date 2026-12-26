# Privacy

**Checked against the code:** 2026-12-26, version 0.7.0

OCRCraft has no account, no telemetry, no analytics and no update check. Scans are read on your PC
with the text recognition built into Windows. A page leaves your PC only if you choose one of the
services below yourself.

## What stays on your PC

Everything OCRCraft keeps is in `%LOCALAPPDATA%\ocrcraft`:

- `corpus.db`: the Corpus Depot, with the full text of every document you saved, filed or had read
  by a hot folder or a watched folder. It is not encrypted. Any program running under your Windows
  account can read it.
- `prefs.json` and `watch.json`: settings, and which scans of the watched folder were read already.
- Folders for scans, the archive, upright copies of turned pages (`pages`) and hand-overs to other
  craft apps.

Pages of PDFs and TIFFs are kept as pictures in the Windows temp folder while you work with them.
Uninstalling OCRCraft keeps your data. To remove it, delete the folder.

## When a page or a text leaves OCRCraft

| What you do | What is sent | Where to |
|---|---|---|
| Choose the engine `mistral-ocr` and read a page | The whole page as a picture, and your key | api.mistral.ai |
| Choose the engine `deepseek-api` and read a page | The whole page as a picture, and your key | api.deepseek.com |
| Choose the engine `ollama-vlm` and read a page | The whole page as a picture | The Ollama server in `OLLAMA_HOST`, by default your own PC |
| Use the chat | Your messages and the text of the page you are looking at | The Ollama server set in Settings, by default your own PC |
| Send to WikiCraft, PhotoCraft or LightCraft | The document or picture | Those apps on your PC |
| Scan with an AirScan / eSCL scanner | The scan job | The scanner address you entered |

- `auto`, the default, only ever uses Windows OCR. So does the watched folder, whatever engine is
  selected.
- The two cloud engines work only if you set `MISTRAL_API_KEY` or `DEEPSEEK_API_KEY`. The scan page
  shows a note while one of them is selected. **Run Hot Folder** uses the selected engine, so with a
  cloud engine every file in that folder is sent.
- On start OCRCraft checks whether an Ollama server answers. No page and no text is part of that.
- Once a page has been sent, the rules of that service apply to it, not ours.

## Agents (MCP)

An agent, such as Claude, gets the text of what it reads through OCRCraft, and passes it on to its
own provider. It may open files only in the folders you gave it (see `HELP.md`, "Agents"). Two
things go beyond these folders:

- it can search and list the **whole Corpus Depot**, including texts that you saved in the window;
- it can choose the cloud engines if their keys are set for it.
