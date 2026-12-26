# OCRCraft 0.7.0

OCRCraft turns scans into searchable PDFs, text and spreadsheets on your own Windows PC.

**Reading**

- Every page of a multi-page TIFF is read. Before, only the first page was, without a word about the rest.
- Pages that lie on their side or upside down are found, turned and read. A searchable PDF shows them upright.
- You can choose the language of the text. If Windows cannot read a language, OCRCraft says which one is missing and where to add it.
- Very large scans, such as A4 at 1200 dpi, are read instead of refused.
- Japanese and Chinese text no longer has a space after every character.
- If nothing readable was found, OCRCraft says so. Hot folders and watched folders leave such a scan where it is instead of filing it.

**Filing**

- Amounts are found on both sides of the currency: `EUR 12,50` and `12,50 EUR`.
- A document without a date is filed under `undated`, not under today.

**Agents and scripts**

- `ocrcraft-mcp mcp` starts only with `--automation-read-root` and `--automation-write-root`. An agent can use files in these folders only.
- `ocrcraft-mcp run` ends with 1 if the command failed and with 2 if the parameters are no valid JSON. Before, it always ended with 0.
- The tools are listed with `_` instead of a dot, for example `ocr_process`. Both spellings work.

**Also new**

- Photocopies are printed in their real size, straight through Windows. No other program opens any more.
- Screen readers hear the names of the page buttons, lists and fields. `ACCESSIBILITY.md` says what is still missing.
- A specially made PDF could end the program. This is fixed.
- An app icon, a portable zip and a bundle for Claude Desktop.
- The `demo` engine, which only makes up text for tests, is no longer offered.

Windows only. The programs are not signed, so Windows may warn about an unknown publisher.
