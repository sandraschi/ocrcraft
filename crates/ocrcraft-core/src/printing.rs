//! Printing a scanned page straight through the Windows print system. No other program is started.

use std::path::Path;

use craft_winprint_gdi as gdi;

use crate::CoreError;

const POINTS_PER_INCH: f64 = 72.0;
/// A scan may be this much larger than the paper and still be printed in its real size. The glass
/// of a scanner is a little wider than A4, and what sticks out is its empty edge.
const OVERHANG: f64 = 1.03;

fn print_error(e: gdi::PrintError) -> CoreError {
    CoreError::Processing(format!("printing failed: {e}"))
}

/// Where the picture goes on the sheet, in points from the top left corner. In real size and
/// centred if its resolution is known and it fits the paper, otherwise as large as the printer
/// can reach.
fn place(
    paper: (f64, f64),
    printable: (f64, f64, f64, f64),
    pixels: (u32, u32),
    dpi: Option<(f32, f32)>,
) -> (f64, f64, f64, f64) {
    let (width, height) = (f64::from(pixels.0), f64::from(pixels.1));
    let (dpi_x, dpi_y) = dpi.map_or((POINTS_PER_INCH, POINTS_PER_INCH), |(x, y)| {
        (f64::from(x), f64::from(y))
    });
    let (w, h) = (
        width / dpi_x * POINTS_PER_INCH,
        height / dpi_y * POINTS_PER_INCH,
    );
    if dpi.is_some() && w <= paper.0 * OVERHANG && h <= paper.1 * OVERHANG {
        return ((paper.0 - w) / 2.0, (paper.1 - h) / 2.0, w, h);
    }
    let (left, top, room_w, room_h) = printable;
    let scale = (room_w / w).min(room_h / h);
    let (w, h) = (w * scale, h * scale);
    (left + (room_w - w) / 2.0, top + (room_h - h) / 2.0, w, h)
}

/// Print one picture on one sheet. `output_file` is for printers that write files.
fn print_on(printer: &str, path: &Path, output_file: Option<&str>) -> Result<(), CoreError> {
    crate::page_images::refuse_many_pages(path)?;
    let mut picture = image::open(path)
        .map_err(|e| CoreError::Processing(format!("cannot read {}: {e}", path.display())))?;
    let mut dpi = crate::pdf::read_file_dpi(path);

    // What the user set for this printer; without it the driver uses its own defaults.
    let settings = gdi::user_settings(printer).ok();
    let sheet = gdi::page(printer, settings.as_ref()).map_err(print_error)?;
    if (picture.width() > picture.height()) != (sheet.paper.0 > sheet.paper.1) {
        picture = picture.rotate90();
        dpi = dpi.map(|(x, y)| (y, x));
    }
    let pixels = picture.into_rgb8();
    let title = path.file_name().map_or_else(
        || "OCRCraft".to_string(),
        |name| name.to_string_lossy().into_owned(),
    );
    let job = gdi::Job {
        printer,
        settings: settings.as_ref(),
        title: &title,
        output_file,
        copies: 1,
        color_policy: gdi::ColorPolicy::DriverManaged,
        primitives: &[],
    };
    let rect = place(sheet.paper, sheet.printable, pixels.dimensions(), dpi);
    let image = gdi::RgbImage {
        width: pixels.width(),
        height: pixels.height(),
        data: pixels.as_raw(),
    };
    gdi::print(&job, &image, rect).map_err(print_error)?;
    Ok(())
}

/// Print one picture on the default printer.
pub(crate) fn print_picture(path: &Path) -> Result<(), CoreError> {
    let printer = gdi::default_printer()
        .map_err(print_error)?
        .ok_or_else(|| {
            CoreError::Processing("Windows has no default printer; choose one in Settings".into())
        })?;
    print_on(&printer, path, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: (f64, f64) = (595.0, 842.0);
    const REACH: (f64, f64, f64, f64) = (12.0, 12.0, 571.0, 818.0);

    fn near(a: (f64, f64, f64, f64), b: (f64, f64, f64, f64)) -> bool {
        [(a.0, b.0), (a.1, b.1), (a.2, b.2), (a.3, b.3)]
            .iter()
            .all(|(x, y)| (x - y).abs() < 1.0)
    }

    #[test]
    fn a_page_is_printed_in_its_real_size() {
        let whole_page = place(A4, REACH, (2480, 3508), Some((300.0, 300.0)));
        assert!(near(whole_page, (0.0, 0.0, 595.0, 842.0)), "{whole_page:?}");
        // A receipt of 3 x 6 inches stays that size, in the middle of the sheet.
        let receipt = place(A4, REACH, (900, 1800), Some((300.0, 300.0)));
        assert!(near(receipt, (189.5, 205.0, 216.0, 432.0)), "{receipt:?}");
        // The whole glass of a flatbed, 216 mm wide: no shrinking for its empty edge.
        let glass = place(A4, REACH, (2551, 3508), Some((300.0, 300.0)));
        assert!((glass.2 - 612.24).abs() < 1.0, "{glass:?}");
    }

    #[test]
    fn large_pages_and_unknown_sizes_fill_what_the_printer_reaches() {
        for dpi in [None, Some((300.0, 300.0))] {
            // A3 in points is 842 x 1191.
            let (x, y, w, h) = place(A4, REACH, (3508, 4961), dpi);
            assert!(x >= 11.9 && y >= 11.9, "{x} {y}");
            assert!(x + w <= 583.1 && y + h <= 830.1, "{w} {h}");
            assert!((w / h - 3508.0 / 4961.0).abs() < 0.001, "shape kept");
            assert!(w > 570.0 || h > 817.0, "as large as possible: {w} {h}");
        }
    }

    /// Prints for real, into a PDF file.
    #[test]
    #[ignore = "needs the printer Microsoft Print to PDF"]
    fn a_page_goes_through_the_windows_print_system() -> Result<(), CoreError> {
        let io = |e: std::io::Error| CoreError::Processing(e.to_string());
        let folder = std::env::temp_dir().join(format!(
            "ocrcraft print {} $var 'quoted'; & more",
            std::process::id()
        ));
        std::fs::create_dir_all(&folder).map_err(io)?;
        let letter = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/letter.png");
        let page = folder.join("page ;$env:USERNAME'file'.png");
        std::fs::copy(letter, &page).map_err(io)?;
        let pdf = folder.join("printed.pdf");
        print_on(
            "Microsoft Print to PDF",
            &page,
            Some(&pdf.to_string_lossy()),
        )?;

        // The printer writes the file a moment after it has taken the job.
        let begun = std::time::Instant::now();
        let document = loop {
            match lopdf::Document::load(&pdf) {
                Ok(document) => break document,
                Err(e) if begun.elapsed().as_secs() > 20 => {
                    return Err(CoreError::Processing(format!("no printed file: {e}")))
                }
                Err(_) => std::thread::sleep(std::time::Duration::from_millis(200)),
            }
        };
        assert_eq!(document.get_pages().len(), 1);
        if let Ok(keep) = std::env::var("OCRCRAFT_KEEP_PRINT") {
            std::fs::copy(&pdf, keep).map_err(io)?;
        }
        std::fs::remove_dir_all(&folder).map_err(io)?;
        Ok(())
    }
}
