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
    pub words: Vec<OcrWordBox>,
    pub language: String,
}

#[cfg(target_os = "windows")]
pub fn is_winrt_ocr_available() -> bool {
    windows::Media::Ocr::OcrEngine::TryCreateFromUserProfileLanguages().is_ok()
}

#[cfg(not(target_os = "windows"))]
pub fn is_winrt_ocr_available() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn run_winrt_ocr(image_path: &str) -> Result<WinRtOcrOutput, CoreError> {
    use std::path::Path;

    use crate::table_order::{arrange, ReadLine};
    use windows::core::HSTRING;
    use windows::Graphics::Imaging::BitmapDecoder;
    use windows::Media::Ocr::OcrEngine;
    use windows::Storage::{FileAccessMode, StorageFile};

    let abs = Path::new(image_path).canonicalize().map_err(|e| {
        CoreError::NotFound(format!("cannot resolve image path '{image_path}': {e}"))
    })?;
    // Strip Windows extended-length prefix \\?\ which StorageFile rejects
    let clean_path = abs
        .to_string_lossy()
        .strip_prefix(r"\\?\")
        .map(String::from)
        .unwrap_or_else(|| abs.to_string_lossy().into_owned());

    let engine = OcrEngine::TryCreateFromUserProfileLanguages().map_err(|e| {
        CoreError::Processing(format!(
            "Windows WinRT OcrEngine unavailable (install a Windows language pack): {e}"
        ))
    })?;
    let language = engine
        .RecognizerLanguage()
        .and_then(|l| l.LanguageTag())
        .map(|s| s.to_string_lossy())
        .unwrap_or_else(|_| "unknown".to_string());

    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(&clean_path))
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT StorageFile open failed: {e}")))?;
    let stream = file
        .OpenAsync(FileAccessMode::Read)
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT stream open failed: {e}")))?;
    let decoder = BitmapDecoder::CreateAsync(&stream)
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT BitmapDecoder failed: {e}")))?;
    let bitmap = decoder
        .GetSoftwareBitmapAsync()
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT GetSoftwareBitmap failed: {e}")))?;
    let result = engine
        .RecognizeAsync(&bitmap)
        .and_then(|op| op.get())
        .map_err(|e| CoreError::Processing(format!("WinRT RecognizeAsync failed: {e}")))?;

    let mut lines_out: Vec<ReadLine> = Vec::new();
    if let Ok(lines) = result.Lines() {
        let line_count = lines.Size().unwrap_or(0);
        for i in 0..line_count {
            if let Ok(line) = lines.GetAt(i) {
                let text = line.Text().map(|s| s.to_string_lossy());
                let mut words_out = Vec::new();
                if let Ok(words) = line.Words() {
                    let word_count = words.Size().unwrap_or(0);
                    for j in 0..word_count {
                        if let Ok(word) = words.GetAt(j) {
                            let w_text =
                                word.Text().map(|s| s.to_string_lossy()).unwrap_or_default();
                            if let Ok(rect) = word.BoundingRect() {
                                words_out.push(OcrWordBox {
                                    text: w_text,
                                    bbox: [
                                        rect.X,
                                        rect.Y,
                                        rect.X + rect.Width,
                                        rect.Y + rect.Height,
                                    ],
                                });
                            }
                        }
                    }
                }
                lines_out.push(ReadLine {
                    text: text.unwrap_or_default(),
                    words: words_out,
                });
            }
        }
    }

    let (text, words) = arrange(&lines_out);
    Ok(WinRtOcrOutput {
        text,
        words,
        language,
    })
}

#[cfg(not(target_os = "windows"))]
pub fn run_winrt_ocr(_image_path: &str) -> Result<WinRtOcrOutput, CoreError> {
    Err(CoreError::NotImplemented(
        "Windows WinRT OCR is only available on Windows 10/11".to_string(),
    ))
}
