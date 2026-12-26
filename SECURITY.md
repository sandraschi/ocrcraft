# Security

OCRCraft runs on your own PC and opens no network port. `PRIVACY.md` lists every connection it makes.

## What to report

- A picture, TIFF or PDF that runs code, crashes OCRCraft or makes it write outside the folder you
  chose.
- An agent that gets at files outside the folders given with `--automation-read-root` and
  `--automation-write-root`.
- A page or text that is sent anywhere without being asked for.
- Text that can still be found in a PDF after it was blacked out.

## Known limits

- Text on a scanned page is data, never an instruction. An agent that reads scans must not follow
  orders printed on them.
- The folder limits check a path before it is opened. A folder that another program swaps for a
  link in the moment between is not caught.
- The Corpus Depot is shared by the window, the command line and agents. Agents can search all of it.
- An agent can ask OCRCraft to contact a scanner at an address it names.
- `ocrcraft-mcp run` is meant for you and your scripts. It has no folder limits.
- The programs are not signed, so Windows may warn about an unknown publisher. Compare the file with
  `SHA256SUMS.txt`.

## How to report

Do not open a public issue with the details. Use GitHub's private vulnerability reporting for this
repository (Security > Report a vulnerability) if it is available. Otherwise open an issue that only
asks the maintainer for a private contact.

Please include the OCRCraft version, the Windows version and the steps. There is one maintainer and
no bounty.

## Supported versions

Only the latest release and `main` receive fixes.
