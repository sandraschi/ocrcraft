//! The text recognition that is part of Windows. It works offline.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::CoreError;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrWordBox {
    pub text: String,
    pub bbox: [f32; 4],
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WinRtOcrOutput {
    pub text: String,
    /// Words with their places in pixels of the picture as it was given.
    pub words: Vec<OcrWordBox>,
    pub language: String,
}

/// A language that Windows can read on this PC.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OcrLanguage {
    pub tag: String,
    pub name: String,
}

/// Turn a box clockwise together with its picture, which was `size` wide and high before.
pub fn turn_box(bbox: [f32; 4], size: (f32, f32), degrees: u16) -> [f32; 4] {
    let [x0, y0, x1, y1] = bbox;
    let (w, h) = size;
    match degrees {
        90 => [h - y1, x0, h - y0, x1],
        180 => [w - x1, h - y1, w - x0, h - y0],
        270 => [y0, w - x1, y1, w - x0],
        _ => bbox,
    }
}

/// Chinese and Japanese are written without spaces between words.
pub(crate) fn is_unspaced(c: char) -> bool {
    matches!(c, '\u{3000}'..='\u{30ff}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}')
}

/// Windows puts a space behind every Chinese or Japanese character. Take these out again.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn close_gaps(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let is_gap = |i: usize| {
        chars[i] == ' '
            && i > 0
            && is_unspaced(chars[i - 1])
            && chars.get(i + 1).copied().is_some_and(is_unspaced)
    };
    let kept = (0..chars.len()).filter(|&i| !is_gap(i));
    kept.map(|i| chars[i]).collect()
}

#[cfg(target_os = "windows")]
mod reader {
    use super::*;
    use crate::table_order::{arrange, ReadLine};
    use windows::core::HSTRING;
    use windows::Globalization::Language;
    use windows::Graphics::Imaging::{
        BitmapAlphaMode, BitmapDecoder, BitmapInterpolationMode, BitmapPixelFormat, BitmapRotation,
        BitmapTransform, ColorManagementMode, ExifOrientationMode,
    };
    use windows::Media::Ocr::{OcrEngine, OcrResult};
    use windows::Storage::{FileAccessMode, StorageFile};

    fn failed(what: &str) -> impl Fn(windows::core::Error) -> CoreError + '_ {
        move |e| CoreError::Processing(format!("{what}: {e}"))
    }

    pub fn is_winrt_ocr_available() -> bool {
        OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
    }

    pub fn ocr_languages() -> Vec<OcrLanguage> {
        let Ok(found) = OcrEngine::AvailableRecognizerLanguages() else {
            return Vec::new();
        };
        let mut languages: Vec<OcrLanguage> = found
            .into_iter()
            .filter_map(|l| {
                Some(OcrLanguage {
                    tag: l.LanguageTag().ok()?.to_string_lossy(),
                    name: l.DisplayName().ok()?.to_string_lossy(),
                })
            })
            .collect();
        languages.sort_by(|a, b| a.tag.cmp(&b.tag));
        languages
    }

    /// The installed language for "de", "de-AT" or "de-DE".
    fn installed_language(wanted: &str) -> Result<Language, CoreError> {
        let tag = HSTRING::from(wanted);
        if !Language::IsWellFormed(&tag).unwrap_or(false) {
            return Err(CoreError::InvalidParameter(format!(
                "language '{wanted}' is not a language tag such as 'en', 'de' or 'ja'"
            )));
        }
        let installed = ocr_languages();
        let main = |t: &str| t.split('-').next().unwrap_or(t).to_ascii_lowercase();
        let hit = installed
            .iter()
            .find(|l| l.tag.eq_ignore_ascii_case(wanted))
            .or_else(|| installed.iter().find(|l| main(&l.tag) == main(wanted)));
        if let Some(hit) = hit {
            return Language::CreateLanguage(&HSTRING::from(&hit.tag))
                .map_err(failed("Windows does not accept the language"));
        }
        let name = Language::CreateLanguage(&tag)
            .and_then(|l| l.DisplayName())
            .map_or_else(|_| wanted.to_string(), |n| n.to_string_lossy());
        let tags: Vec<&str> = installed.iter().map(|l| l.tag.as_str()).collect();
        Err(CoreError::NotFound(format!(
            "Windows cannot read {name} ({wanted}) on this PC. Installed for reading: {}. In Windows Settings, Time & language, Language & region, add {name} with its optical character recognition feature, if Windows offers it",
            tags.join(", ")
        )))
    }

    /// Width and height.
    type Size = (f32, f32);

    /// The Windows reader for one language.
    pub struct WinReader {
        engine: OcrEngine,
        language: String,
    }

    impl WinReader {
        /// Without a language, the reader for the languages of the Windows user is taken.
        pub fn new(language: Option<&str>) -> Result<Self, CoreError> {
            let missing = |e: windows::core::Error| {
                CoreError::Processing(format!(
                    "Windows has no text recognition for your languages; add a language with optical character recognition in Windows Settings, Time & language, Language & region: {e}"
                ))
            };
            let engine = match language {
                Some(wanted) => OcrEngine::TryCreateFromLanguage(&installed_language(wanted)?),
                None => OcrEngine::TryCreateFromUserProfileLanguages(),
            }
            .map_err(missing)?;
            let language = engine
                .RecognizerLanguage()
                .and_then(|l| l.LanguageTag())
                .map_or_else(|_| "unknown".to_string(), |s| s.to_string_lossy());
            Ok(Self { engine, language })
        }

        pub fn language(&self) -> &str {
            &self.language
        }

        /// Read a picture that is first turned clockwise by `degrees` (0, 90, 180 or 270).
        pub fn read(&self, image: &Path, degrees: u16) -> Result<WinRtOcrOutput, CoreError> {
            let abs = image.canonicalize().map_err(|e| {
                CoreError::NotFound(format!("cannot resolve {}: {e}", image.display()))
            })?;
            // StorageFile rejects the prefix \\?\.
            let full = abs.to_string_lossy();
            let plain = match full.strip_prefix(r"\\?\UNC\") {
                Some(share) => format!(r"\\{share}"),
                None => full.strip_prefix(r"\\?\").unwrap_or(&full).to_string(),
            };
            let stream = StorageFile::GetFileFromPathAsync(&HSTRING::from(&plain))
                .and_then(|op| op.get())
                .and_then(|file| file.OpenAsync(FileAccessMode::Read))
                .and_then(|op| op.get())
                .map_err(failed("Windows cannot open the picture"))?;
            let decoder = BitmapDecoder::CreateAsync(&stream)
                .and_then(|op| op.get())
                .map_err(failed("Windows cannot decode the picture"))?;

            let decode = || -> windows::core::Result<(OcrResult, Size, Size)> {
                let (w, h) = (decoder.PixelWidth()?, decoder.PixelHeight()?);
                let limit = OcrEngine::MaxImageDimension()?;
                let longest = w.max(h).max(1);
                let shrink = |side: u32| {
                    let small = u64::from(side) * u64::from(limit) / u64::from(longest);
                    u32::try_from(small).unwrap_or(limit).max(1)
                };
                // Windows refuses pictures above its limit.
                let (sw, sh) = if longest > limit {
                    (shrink(w), shrink(h))
                } else {
                    (w, h)
                };
                let turn = BitmapTransform::new()?;
                turn.SetScaledWidth(sw)?;
                turn.SetScaledHeight(sh)?;
                turn.SetInterpolationMode(BitmapInterpolationMode::Fant)?;
                turn.SetRotation(match degrees {
                    90 => BitmapRotation::Clockwise90Degrees,
                    180 => BitmapRotation::Clockwise180Degrees,
                    270 => BitmapRotation::Clockwise270Degrees,
                    _ => BitmapRotation::None,
                })?;
                let bitmap = decoder
                    .GetSoftwareBitmapTransformedAsync(
                        BitmapPixelFormat::Bgra8,
                        BitmapAlphaMode::Premultiplied,
                        &turn,
                        ExifOrientationMode::IgnoreExifOrientation,
                        ColorManagementMode::DoNotColorManage,
                    )?
                    .get()?;
                let result = self.engine.RecognizeAsync(&bitmap)?.get()?;
                Ok((
                    result,
                    (sw as f32, sh as f32),
                    (w as f32 / sw as f32, h as f32 / sh as f32),
                ))
            };
            let (result, size, zoom) =
                decode().map_err(failed("Windows cannot read the picture"))?;

            // Lines are put in order on the upright page; the places are turned back afterwards.
            let (text, mut words) = arrange(&lines_of(&result));
            let (upright, back) = match degrees {
                90 | 270 => ((size.1, size.0), 360 - degrees),
                180 => (size, 180),
                _ => (size, 0),
            };
            for word in &mut words {
                let [x0, y0, x1, y1] = turn_box(word.bbox, upright, back);
                word.bbox = [x0 * zoom.0, y0 * zoom.1, x1 * zoom.0, y1 * zoom.1];
            }
            Ok(WinRtOcrOutput {
                text: close_gaps(&text),
                words,
                language: self.language.clone(),
            })
        }
    }

    fn lines_of(result: &OcrResult) -> Vec<ReadLine> {
        let Ok(lines) = result.Lines() else {
            return Vec::new();
        };
        lines
            .into_iter()
            .map(|line| {
                let words = line.Words().map(|words| {
                    words
                        .into_iter()
                        .filter_map(|word| {
                            let rect = word.BoundingRect().ok()?;
                            Some(OcrWordBox {
                                text: word.Text().unwrap_or_default().to_string_lossy(),
                                bbox: [rect.X, rect.Y, rect.X + rect.Width, rect.Y + rect.Height],
                            })
                        })
                        .collect()
                });
                ReadLine {
                    text: line.Text().unwrap_or_default().to_string_lossy(),
                    words: words.unwrap_or_default(),
                }
            })
            .collect()
    }
}

#[cfg(not(target_os = "windows"))]
mod reader {
    use super::*;

    pub fn is_winrt_ocr_available() -> bool {
        false
    }

    pub fn ocr_languages() -> Vec<OcrLanguage> {
        Vec::new()
    }

    pub struct WinReader;

    impl WinReader {
        pub fn new(_language: Option<&str>) -> Result<Self, CoreError> {
            Err(CoreError::NotImplemented(
                "the text recognition of Windows is only available on Windows 10 and 11"
                    .to_string(),
            ))
        }

        pub fn language(&self) -> &str {
            "unknown"
        }

        pub fn read(&self, _image: &Path, _degrees: u16) -> Result<WinRtOcrOutput, CoreError> {
            Err(CoreError::NotImplemented("Windows only".to_string()))
        }
    }
}

pub use reader::{is_winrt_ocr_available, ocr_languages, WinReader};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_chinese_and_japanese_lose_their_gaps() {
        let read = "\u{672c} \u{65e5} \u{306f} \u{3001} A4 \u{7d19}\n\u{6b21} a b";
        let wanted = "\u{672c}\u{65e5}\u{306f}\u{3001} A4 \u{7d19}\n\u{6b21} a b";
        assert_eq!(close_gaps(read), wanted);
    }

    #[test]
    fn boxes_turn_with_their_picture_and_back() {
        // A picture of 100 x 40 with a word near its top left corner.
        let word = [10.0, 5.0, 30.0, 12.0];
        assert_eq!(turn_box(word, (100.0, 40.0), 90), [28.0, 10.0, 35.0, 30.0]);
        assert_eq!(turn_box(word, (100.0, 40.0), 180), [70.0, 28.0, 90.0, 35.0]);
        for (degrees, turned) in [
            (90, (40.0, 100.0)),
            (180, (100.0, 40.0)),
            (270, (40.0, 100.0)),
        ] {
            let there = turn_box(word, (100.0, 40.0), degrees);
            assert_eq!(turn_box(there, turned, 360 - degrees), word);
        }
    }
}
