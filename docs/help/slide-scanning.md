# Scanning slides and negatives

**Last reviewed:** 2026-12-25

How to rescue an old slide collection: what to do before scanning, which settings matter, and what software can and cannot repair. For devices, see [Choosing a slide scanner](./slide-scanners.md). For the Plustek OpticFilm, see [Plustek OpticFilm](./opticfilm.md).

**Where OCRCraft stands today:** it repairs scanned slides, but it cannot run a film scanner yet. Direct control of the Plustek OpticFilm is [planned](../OPTICFILM_PLAN.md). Until then, scan with the program that came with the scanner and open the files on **Photo Scan > Slides & Negatives**.

## Why it is worth doing now

Slides fade in the dark as well as in the light. Dyes break down faster when it is warm and humid, and the loss cannot be reversed chemically [1]. The US National Archives warns that colour slides, negatives and prints can fade within decades at room temperature, and advises against hot attics, damp basements and garages [2].

Kodachrome is the exception: it keeps its colours well in the dark, but fades quickly under a projector lamp [3].

## Before you scan

1. **Sort first.** Scanning is slow (see below). Pick out duplicates and failed shots on a light box.
2. **Handle by the mount.** Fingerprints cause permanent stains [4]. Wear lint-free gloves if you must touch the film.
3. **Remove loose dust** with a clean, soft brush or a hand blower. This saves more work than any software.
4. **Do not use water or household cleaners.** Colour film is sensitive to water, and cleaning products can do further damage [1][5].
5. **Keep mouldy slides apart.** Mould is a health hazard. Do not try to clean active mould; keep the slides dry and ask a conservator if they matter to you [5].

## Settings that matter

| Setting | Recommendation | Why |
|---|---|---|
| Resolution | 3600 dpi | The OpticFilm 8200i offers 7200 dpi, but a test measured about 3250 dpi of real detail [6]. 7200 dpi mostly gives a bigger file and a longer wait. |
| Colour depth | 16 bits per channel | Faded slides need strong correction. 8 bits can leave visible steps in skies and shadows. |
| File type | TIFF or PNG | Neither loses quality. Make JPEG copies for sharing. |
| Infrared | On for E-6 slides and colour negatives | Shows dust and scratches separately from the picture. See the limits below. |
| Multi-exposure | Only for dark slides | A second, longer pass brings out shadow detail and adds minutes per slide. |
| Sharpening and colour fixes in the scanner program | Off | Keep one untouched scan and repair copies. |

A full 35 mm frame at 3600 dpi and 16 bits is about 110 MB in colour and about 150 MB with the infrared channel. A thousand slides therefore need about 110 to 150 GB before backups.

### How long it takes

Measured on an OpticFilm 8200i with SilverFast on an older PC with USB 2.0 [6]:

| Resolution | Colour | With infrared | With infrared and multi-exposure |
|---|---|---|---|
| 2400 dpi | 0:36 | 1:22 | 3:02 |
| 3600 dpi | 1:27 | 3:06 | 5:25 |
| 7200 dpi | 3:59 | 9:16 | 13:36 |

At 3600 dpi with infrared, 1,000 slides are about 52 hours of scanning alone, without changing slides.

## What infrared dust removal can and cannot do

The dyes in most colour film let infrared light through, while dust and scratches block or scatter it. The scanner takes an extra infrared picture, and software fills in the marked spots [7].

| Film | Infrared cleaning |
|---|---|
| Ektachrome, Fujichrome and other E-6 slides | Works |
| C-41 colour negatives | Works |
| Black-and-white film developed as C-41 (chromogenic) | Works |
| Kodachrome | Unreliable: its dyes block some infrared, so parts of the picture can be mistaken for dust |
| Traditional silver black-and-white film | Does not work: the silver itself blocks infrared |

For the last two, use **Despeckle** in OCRCraft or retouch the picture in PhotoCraft.

## Repairing the scans in OCRCraft

1. Open the scans on **Photo Scan > Slides & Negatives**, or use **Repair a Whole Folder**.
2. Negatives only: **Invert Negative**, for colour or black and white.
3. **IR Clean**, if you have an infrared picture for the scan.
4. **Restore Fading**, then **Reduce Grain** if needed.
5. Drag the divider to compare before and after. Your original files are never changed.

These repairs were tested with made-up pictures. Tests with real slides are still open; see [gaps.md](../gaps.md).

## Afterwards

- Keep the slides. They are still the best original you have.
- Store them cool and dry. For mixed photo collections, NEDCC advises 21 C (70 F) or below and 30 to 50 percent relative humidity [8].
- Use uncoated polyester or polyethylene sleeves, never PVC [1].
- Keep at least two copies of the scans, one of them in another place.

## Sources

1. [Canadian Conservation Institute, Notes 16/5: Care of Colour Photographic Materials](https://www.canada.ca/en/conservation-institute/services/conservation-preservation-publications/canadian-conservation-institute-notes/care-colour-photographic-materials.html)
2. [US National Archives: storing family papers and photographs](https://www.archives.gov/preservation/family-archives/storing.html)
3. [Wikipedia: Kodachrome](https://en.wikipedia.org/wiki/Kodachrome)
4. [US National Archives: handling](https://www.archives.gov/preservation/family-archives/handling.html)
5. [NEDCC 3.8: Emergency Salvage of Moldy Books and Paper](https://www.nedcc.org/free-resources/preservation-leaflets/3.-emergency-management/3.8-emergency-salvage-of-moldy-books-and-paper) (written for paper; its health advice applies here too) and [US National Archives: mould and insects](https://www.archives.gov/preservation/family-archives/mold-insects.html)
6. [filmscanner.info: OpticFilm 8200i test](https://filmscanner.info/en/PlustekOpticFilm8200i.html)
7. [Wikipedia: Infrared cleaning](https://en.wikipedia.org/wiki/Infrared_cleaning) and [Digital ICE](https://en.wikipedia.org/wiki/Digital_ICE)
8. [NEDCC 5.3: Care of Photographs](https://www.nedcc.org/free-resources/preservation-leaflets/5.-photographs/5.3-care-of-photographs)

File sizes and the 52 hours are our own arithmetic from the figures above. The advice on sorting, file types, colour depth and backups is general practice, not taken from these sources.
