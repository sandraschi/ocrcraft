# Plustek OpticFilm

**Last reviewed:** 2026-12-25

The OpticFilm is a family of small USB scanners for 35 mm slides and film strips. It is the first film scanner family OCRCraft intends to control directly. **That is planned, not built**; see the [OpticFilm plan](../OPTICFILM_PLAN.md).

## What is in the box

Light shines through the film onto a line sensor, and a motor moves a carriage along the frame. Models with an "i" also have an infrared light for finding dust.

On most models you push the holder from frame to frame by hand. The slide holder takes four mounted slides, the strip holder six frames [1]. The scan window is about 36 x 25 mm, slightly larger than the 24 x 36 mm picture. That is why the edge of the mount shows in the scan and has to be cropped.

## Models

| Model | USB id | Chip | Infrared | Known open-source support |
|---|---|---|---|---|
| 7200 | 07b3:0807 | GL842 | No | SANE: complete |
| 7200i | 07b3:0c04 | GL843 | Yes | SANE: complete |
| 7300 | 07b3:0c12 | GL843 | No | SANE: complete |
| 7400 | 07b3:0c3a | GL843 or GL845 | No | SANE: complete |
| 7500i | 07b3:0c13 | GL843 | Yes | SANE: complete |
| 7600i | 07b3:0c3b | GL843 or GL845 | Yes | SANE: complete; pyopticfilm: tested on a scanner |
| 8100 | 07b3:130c | GL845 | No | SANE: complete; pyopticfilm: tested |
| 8100 (V2) | 07b3:1824 | GL128 | No | pyopticfilm: tested |
| **8200i, older** | **07b3:130d** | GL845 | Yes | SANE: complete; pyopticfilm: tested |
| **8200i, newer** | **07b3:1825** | GL128 | Yes | SANE: basic, no infrared yet; pyopticfilm: tested, with infrared |
| 8300i SE | 07b3:181f | GL128 | Yes | pyopticfilm: tested |
| 135 | 07b3:1422 | GL128 | No | pyopticfilm: experimental |
| 135i | 07b3:1436 | GL128 (one project says GL126) | Yes | pyopticfilm: tested; loads the holder by itself |
| 120, 120 Pro | not found | not found | 120: yes | None found. Medium format; the 120 has been discontinued since 2019 [2] |

Sources: the [SANE genesys backend](https://gitlab.com/sane-project/backends) and [pyopticfilm](https://github.com/jboneng/pyopticfilm), both read on 2026-12-25. "Complete", "basic" and "tested" are those projects' own words. OCRCraft has not checked them on hardware.

### There are two different 8200i scanners

Both say "8200i" on the case, but they contain different chips and need different commands. SE and Ai are software bundles: SE comes with SilverFast SE Plus, Ai with SilverFast Ai Studio [1]. SANE and pyopticfilm call the newer one "8200i SE", so the name on the box may not tell you which one you have. The USB id does. With the scanner connected and switched on:

```powershell
Get-PnpDevice -PresentOnly | Where-Object InstanceId -match 'VID_07B3' | Select-Object FriendlyName, InstanceId
```

`PID_130D` is the older scanner, `PID_1825` the newer one.

## Real resolution

The box says 7200 dpi. These are the results of one independent test site:

| Model | Advertised | Measured | Infrared |
|---|---|---|---|
| 8200i [1] | 7200 | about 3250 | Yes |
| 8100 [3] | 7200 | about 3800 | No |
| 135 [4] | 3600 | about 3280 | No |
| 120 [2] | 5300 | about 3450 | Yes |

For these scanners, 3600 dpi is the sensible setting for almost every slide. Scan times are in [Scanning slides and negatives](./slide-scanning.md#how-long-it-takes).

## How a program can control it on Windows

| Way | What it needs | Notes |
|---|---|---|
| **Plustek's own driver** | The Plustek driver, installed with the scanner's software | [filmscan](https://github.com/Bardia323/filmscan) (MIT) documents the calls: scan area, 300 to 7200 dpi, light, longer exposure and infrared. Tried on one scanner, a newer 8200i. SilverFast and other programs keep working. |
| **Windows' USB scanner driver** (`usbscan.sys`) | Windows must already link the scanner to it, which Plustek's setup can do | [RAWmakase Scanner](https://github.com/gradusnikov/rawmakase-scanner) drives an 8300i this way. |
| **WinUSB** | Replacing the scanner's driver | [pyopticfilm](https://github.com/jboneng/pyopticfilm) works this way. Programs that rely on the Plustek driver stop working until it is restored. |

We found no public programming kit from Plustek.

## Good to know

- After about five minutes without scanning, a newer 8200i can drop off USB until its power button is pressed. The filmscan author found no way to prevent this.
- Only one program can use the scanner at a time. Close SilverFast, QuickScan and VueScan before trying another one.
- Do not push the holder while the scanner is moving.

## Sources

1. [filmscanner.info: OpticFilm 8200i](https://filmscanner.info/en/PlustekOpticFilm8200i.html)
2. [filmscanner.info: OpticFilm 120](https://filmscanner.info/en/PlustekOpticFilm120.html)
3. [filmscanner.info: OpticFilm 8100](https://filmscanner.info/en/PlustekOpticFilm8100.html)
4. [filmscanner.info: OpticFilm 135](https://filmscanner.info/en/PlustekOpticFilm135.html)

Plustek, OpticFilm, SilverFast and VueScan are trademarks of their owners. OCRCraft is not affiliated with them.
