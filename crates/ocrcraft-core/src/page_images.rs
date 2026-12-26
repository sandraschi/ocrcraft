//! One picture for each page of a document. PDFs are drawn; a TIFF from an office scanner or a
//! fax often holds many pages in one file, and none of them may get lost.

use std::io::Read;
use std::path::{Path, PathBuf};

use crate::pdf::{rasterize_pdf_pages, read_image_dpi, save_png_preserving_dpi};
use crate::CoreError;

/// PDF pages are drawn at this resolution before reading.
pub const PDF_READ_DPI: f32 = 300.0;
/// No scanner writes more pages into one file; more means that the file is damaged.
const MAX_PAGES: usize = 20_000;

/// The pages of a TIFF as places in the file.
struct TiffLayout {
    little: bool,
    big: bool,
    pages: Vec<u64>,
    /// The page that programs show which only know the first one.
    first: u64,
}

struct TiffReader<'a> {
    raw: &'a [u8],
    little: bool,
    big: bool,
}

impl TiffReader<'_> {
    fn number(&self, at: u64, size: usize) -> Option<u64> {
        let at = usize::try_from(at).ok()?;
        let bytes = self.raw.get(at..at.checked_add(size)?)?;
        let join = |sum: u64, b: &u8| (sum << 8) | u64::from(*b);
        Some(if self.little {
            bytes.iter().rev().fold(0, join)
        } else {
            bytes.iter().fold(0, join)
        })
    }

    /// Kind of the page at `at` and the place of the next one.
    fn page(&self, at: u64) -> Option<(u64, u64)> {
        let (head, entry, offset) = if self.big { (8, 20, 8) } else { (2, 12, 4) };
        let count = self.number(at, head)?;
        let entries = at.checked_add(head as u64)?;
        let end = entries.checked_add(count.checked_mul(entry)?)?;
        let next = self.number(end, offset)?;
        let mut kind = 0;
        for i in 0..count {
            let field = entries + i * entry;
            if self.number(field, 2)? == 254 {
                let size = if self.number(field + 2, 2)? == 3 {
                    2
                } else {
                    4
                };
                kind = self.number(field + 4 + offset as u64, size)?;
                break;
            }
        }
        Some((kind, next))
    }
}

fn tiff_layout(raw: &[u8]) -> Result<Option<TiffLayout>, CoreError> {
    let (little, big) = match raw.get(..4) {
        Some(b"II\x2A\x00") => (true, false),
        Some(b"MM\x00\x2A") => (false, false),
        Some(b"II\x2B\x00") => (true, true),
        Some(b"MM\x00\x2B") => (false, true),
        _ => return Ok(None),
    };
    let tiff = TiffReader { raw, little, big };
    let damaged = |page: usize| {
        CoreError::Processing(format!(
            "this TIFF is damaged: page {page} cannot be found, so nothing was read"
        ))
    };
    let first = if big {
        tiff.number(8, 8)
    } else {
        tiff.number(4, 4)
    }
    .ok_or_else(|| damaged(1))?;
    let mut seen = std::collections::HashSet::new();
    let mut all = Vec::new();
    let mut at = first;
    while at != 0 {
        if !seen.insert(at) || all.len() >= MAX_PAGES {
            return Err(damaged(all.len() + 1));
        }
        let (kind, next) = tiff.page(at).ok_or_else(|| damaged(all.len() + 1))?;
        all.push((at, kind));
        at = next;
    }
    // Bit 0 marks a small preview of another page, bit 2 a mask.
    let mut pages: Vec<u64> = all
        .iter()
        .filter(|(_, kind)| kind & 0b101 == 0)
        .map(|(at, _)| *at)
        .collect();
    if pages.is_empty() {
        pages = all.iter().map(|(at, _)| *at).collect();
    }
    if pages.is_empty() {
        return Err(damaged(1));
    }
    Ok(Some(TiffLayout {
        little,
        big,
        pages,
        first,
    }))
}

/// Decode one page: a copy of the file that starts with this page is a file any decoder reads.
fn decode_page(
    raw: &mut [u8],
    layout: &TiffLayout,
    at: u64,
) -> image::ImageResult<image::DynamicImage> {
    let place = if layout.big { 8..16 } else { 4..8 };
    let bytes = if layout.little {
        at.to_le_bytes()
    } else {
        at.to_be_bytes()
    };
    let value = match (layout.big, layout.little) {
        (true, _) => &bytes[..],
        (false, true) => &bytes[..4],
        (false, false) => &bytes[4..],
    };
    if let Some(start) = raw.get_mut(place) {
        start.copy_from_slice(value);
    }
    image::load_from_memory_with_format(raw, image::ImageFormat::Tiff)
}

fn is_tiff(path: &Path) -> bool {
    let mut head = [0u8; 4];
    std::fs::File::open(path)
        .and_then(|mut f| f.read_exact(&mut head))
        .is_ok_and(|()| {
            matches!(
                &head,
                b"II\x2A\x00" | b"MM\x00\x2A" | b"II\x2B\x00" | b"MM\x00\x2B"
            )
        })
}

fn read_file(path: &Path) -> Result<Vec<u8>, CoreError> {
    std::fs::read(path)
        .map_err(|e| CoreError::Processing(format!("cannot read {}: {e}", path.display())))
}

/// One picture for each page. A plain picture is returned as it is; pages of PDFs and of TIFFs
/// with several pages are written into `folder`.
pub fn page_images(path: &Path, folder: &Path) -> Result<Vec<PathBuf>, CoreError> {
    let is_pdf = path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));
    if is_pdf {
        return rasterize_pdf_pages(&path.to_string_lossy(), PDF_READ_DPI, folder);
    }
    if !is_tiff(path) {
        return Ok(vec![path.to_path_buf()]);
    }
    let mut raw = read_file(path)?;
    let Some(layout) = tiff_layout(&raw)? else {
        return Ok(vec![path.to_path_buf()]);
    };
    if layout.pages == [layout.first] {
        return Ok(vec![path.to_path_buf()]);
    }
    std::fs::create_dir_all(folder)
        .map_err(|e| CoreError::Processing(format!("failed creating page folder: {e}")))?;
    let mut files = Vec::with_capacity(layout.pages.len());
    for (idx, at) in layout.pages.iter().enumerate() {
        let page = idx + 1;
        let picture = decode_page(&mut raw, &layout, *at).map_err(|e| {
            CoreError::Processing(format!("page {page} of this TIFF cannot be decoded: {e}"))
        })?;
        let file = folder.join(format!("page_{page:04}.png"));
        save_png_preserving_dpi(&picture, &file, read_image_dpi(&raw))?;
        files.push(file);
    }
    Ok(files)
}

/// For commands that work on one picture: they must not drop the other pages of a TIFF.
pub(crate) fn refuse_many_pages(path: &Path) -> Result<(), CoreError> {
    if !is_tiff(path) {
        return Ok(());
    }
    let count = tiff_layout(&read_file(path)?)?.map_or(1, |l| l.pages.len());
    if count > 1 {
        return Err(CoreError::InvalidParameter(format!(
            "this TIFF has {count} pages and this command works on one picture; read it with ocr.process or pdf.create_searchable, or save its pages one by one first"
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A TIFF directory chain without pictures: kind of each page, in both byte orders and sizes.
    fn chain(little: bool, big: bool, kinds: &[u64]) -> Vec<u8> {
        let mut raw = Vec::new();
        let put = |raw: &mut Vec<u8>, value: u64, size: usize| {
            let bytes = if little {
                value.to_le_bytes()[..size].to_vec()
            } else {
                value.to_be_bytes()[8 - size..].to_vec()
            };
            raw.extend(bytes);
        };
        raw.extend(if little { b"II" } else { b"MM" });
        put(&mut raw, if big { 43 } else { 42 }, 2);
        let size = if big { 8 } else { 4 };
        if big {
            put(&mut raw, 8, 2);
            put(&mut raw, 0, 2);
        }
        let head = raw.len() as u64 + size as u64;
        put(&mut raw, head, size);
        for (i, kind) in kinds.iter().enumerate() {
            put(&mut raw, 1, if big { 8 } else { 2 });
            put(&mut raw, 254, 2);
            put(&mut raw, 4, 2);
            put(&mut raw, 1, size);
            put(&mut raw, *kind, 4);
            if big {
                put(&mut raw, 0, 4);
            }
            let next = raw.len() + size;
            let last = i + 1 == kinds.len();
            put(&mut raw, if last { 0 } else { next as u64 }, size);
        }
        raw
    }

    #[test]
    fn previews_and_masks_are_not_pages() -> Result<(), CoreError> {
        for (little, big) in [(true, false), (false, false), (true, true), (false, true)] {
            let count = |kinds: &[u64]| -> Result<usize, CoreError> {
                Ok(tiff_layout(&chain(little, big, kinds))?.map_or(0, |l| l.pages.len()))
            };
            // 2 marks one page of many.
            assert_eq!(count(&[2, 2, 2])?, 3, "{little} {big}");
            assert_eq!(count(&[0, 1, 4])?, 1);
            assert_eq!(count(&[1])?, 1);
        }
        assert!(tiff_layout(b"\x89PNG")?.is_none());
        assert!(tiff_layout(b"II\x2A\x00").is_err());
        Ok(())
    }
}
