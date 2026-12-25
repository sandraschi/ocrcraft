# OpticFilm control - plan

**Last reviewed:** 2026-12-25
**Status:** Planned. No code yet, nothing tried on a scanner.
**Decision (Sandra, 2026-12-25):** OCRCraft replaces VueScan for light use. For the Plustek OpticFilm it must control everything: prescan, scan area, automatic removal of ragged edges, light and the infrared pass. This replaces the same day's earlier decision to leave film scanning to VueScan.

Background and sources: [Plustek OpticFilm](./help/opticfilm.md).

## What is needed and what is already known

| Need | Known from | Gap |
|---|---|---|
| Prescan | Any low-resolution scan works as one (300 dpi and up) | None known |
| Scan area | Driver call takes origin, width and height | Drawing the box in the app |
| Ragged edge removal | `insane` (`crates/core/src/frame.rs`, MIT OR Apache-2.0, Rust) finds the picture in the mount, also when turned | Trying it on Sandra's slides |
| Light | Driver call for the lamp; exposure x2, x3 or x4 at 900 dpi and above | Whether x3 behaves as documented |
| Infrared pass | Second scan of the same area with an infrared flag | Lining it up with the colour scan; feeding `photo.ir_clean` |

## Three ways to talk to the scanner

| | A. Plustek's driver | B. Our own USB code over `usbscan.sys` | C. Helper program from SANE or pyopticfilm over WinUSB |
|---|---|---|---|
| Work | Smallest | Largest | Medium |
| Other scanner programs keep working | Yes | Yes | Not those that need the Plustek driver |
| User must install | Plustek driver | Possibly nothing more; unverified on a clean PC | WinUSB, with administrator rights |
| Who moves the motor safely | Plustek's code | We do | SANE or pyopticfilm |
| Licence | `filmscan` notes are MIT | SANE and pyopticfilm are GPL: use them for facts, copy no code | Separate GPL program next to ours |
| Proven on | One newer 8200i (07b3:1825) | One 8300i, by another project | Several models |

**Recommendation: A first.** It reaches every feature on the list with the least risk to the scanner, and nothing on the PC has to be replaced. B can follow later to drop the need for Plustek's driver. C only if A fails on Sandra's scanner.

Extracting data from VueScan is not needed: the public projects cover the same ground.

## Design

- A small separate program, `ocrcraft-film`, loads the Plustek driver. The driver can show its own message boxes or hang, so it must never run inside the app window. The app starts it, reads progress, and can stop it.
- New commands on the existing bus, so app, CLI and MCP all get them: `film.list`, `film.status`, `film.preview`, `film.scan`.
- Output: one 16-bit TIFF, with infrared as a fourth channel when asked. The original scan is never changed.
- A made-up scanner for tests, so everything except the last step runs without hardware.
- The unsafe driver calls stay in one small crate with checked sizes for every structure.

## Slices

| # | Slice | Done when |
|---|---|---|
| 1 | **Identify.** Find the scanner, tell 130D from 1825, check that the driver is there, show status. Nothing moves. | The app names Sandra's scanner correctly |
| 2 | **Prescan and area.** Light on, 300 dpi preview, box drawn on the preview | A preview of a real slide, and the box matches the scan |
| 3 | **Scan.** 16-bit colour at the chosen dpi, progress, stop, clear errors when the scanner sleeps | A full 3600 dpi scan, a stopped scan, and the carriage parked after both |
| 4 | **Edges.** Finds the picture in the mount, straightens and crops; the box can be corrected by hand | Works on 20 different real slides |
| 5 | **Infrared.** Second pass, lined up, straight into IR Clean | Dust gone on an E-6 slide; a warning for Kodachrome and silver film |
| 6 | **Dark slides.** Longer exposure and merging | Visibly better shadows, no colour shift |
| 7 | **Collection mode.** Next slide, automatic numbering, repairs in the background | Sandra scans a full box without touching settings |

## Safety rules for hardware tests

- The first scan of each slice runs only with Sandra at the scanner.
- No test uses an irreplaceable slide until slice 3 has passed.
- One program at a time: close SilverFast, QuickScan and VueScan first.
- If the scanner makes a grinding noise, switch it off. Never retry on its own.
- Hardware results are recorded with the model, USB id and driver version, and checked by another agent (fleet rule).

## Open questions

1. Which 8200i does Sandra have, 130D or 1825? The driver notes cover 1825 only.
2. Is the Plustek driver installed? On 2026-12-25 it was not found on the development PC; the scanner was not connected.
3. Does the driver's licence allow use by other programs? OCRCraft would not ship the driver, only call an installed copy.
4. Can the scanner be kept awake? The `filmscan` author could not.
