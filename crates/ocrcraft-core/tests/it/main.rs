//! Whole commands, as the window, the command line and agents run them.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod filing;
mod limits;
mod reading;

use std::path::{Path, PathBuf};

use ocrcraft_core::{Command, OcrCraftEngine};
use serde_json::{json, Value};

/// A folder of its own for each test, deleted at the end.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ocrcraft_it_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn run(id: &str, params: Value) -> Result<Value, String> {
    run_in(&mut OcrCraftEngine::new().unwrap(), id, params)
}

fn run_in(engine: &mut OcrCraftEngine, id: &str, params: Value) -> Result<Value, String> {
    let command = if params.is_null() {
        json!({ "command": id })
    } else {
        json!({ "command": id, "params": params })
    };
    let command: Command = serde_json::from_value(command).unwrap();
    let result = engine.dispatch(command).map_err(|e| e.to_string())?;
    Ok(serde_json::to_value(result).unwrap())
}

/// A short letter we wrote and drew ourselves, 200 DPI.
fn letter() -> image::GrayImage {
    let raw = include_bytes!("../fixtures/letter.png");
    image::load_from_memory(raw).unwrap().to_luma8()
}

/// Its text as it should be read.
const LETTER: &str = "Dear Mrs Winter, thank you for the evening in the workshop. The old press is running again and the first forty sheets are drying above the window. Before we print the rest, please read the text once more. With kind regards, Martha Holm";

/// How many of the words of the letter were read.
fn words_found(text: &str) -> usize {
    let read: Vec<&str> = text.split_whitespace().collect();
    LETTER
        .split_whitespace()
        .filter(|w| read.contains(w))
        .count()
}

/// The reader built into Windows is missing on some build machines. Says so instead of passing
/// quietly.
fn reader_is_missing() -> bool {
    let missing = !ocrcraft_core::ocr_winrt::is_winrt_ocr_available();
    if missing {
        eprintln!("NOT CHECKED: Windows has no text recognition on this machine");
    }
    missing
}

/// A TIFF with one page for each picture, as office scanners write it.
fn save_tiff(path: &Path, pages: &[image::GrayImage]) {
    use tiff::encoder::{colortype::Gray8, TiffEncoder};
    let mut file = TiffEncoder::new(std::fs::File::create(path).unwrap()).unwrap();
    for page in pages {
        file.write_image::<Gray8>(page.width(), page.height(), page.as_raw())
            .unwrap();
    }
}
