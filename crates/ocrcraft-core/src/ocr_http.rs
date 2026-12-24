use std::path::Path;
use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::CoreError;

fn read_image_base64(image_path: &str) -> Result<(String, &'static str), CoreError> {
    let path = Path::new(image_path);
    if !path.exists() {
        return Err(CoreError::NotFound(format!(
            "image not found: {image_path}"
        )));
    }
    let bytes = std::fs::read(path)
        .map_err(|e| CoreError::Processing(format!("failed reading image '{image_path}': {e}")))?;
    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_lowercase)
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("bmp") => "image/bmp",
        Some("tif" | "tiff") => "image/tiff",
        _ => "image/png",
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    Ok((b64, mime))
}

pub fn has_mistral_key() -> bool {
    std::env::var("MISTRAL_API_KEY")
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false)
}

pub fn has_deepseek_key() -> bool {
    std::env::var("DEEPSEEK_API_KEY")
        .map(|k| !k.trim().is_empty())
        .unwrap_or(false)
}

pub fn run_ollama_vlm(image_path: &str) -> Result<String, CoreError> {
    let (b64, _mime) = read_image_base64(image_path)?;
    let host =
        std::env::var("OLLAMA_HOST").unwrap_or_else(|_| "http://127.0.0.1:11434".to_string());
    let model =
        std::env::var("OCRCRAFT_OLLAMA_MODEL").unwrap_or_else(|_| "qwen2.5vl:7b".to_string());
    let url = format!("{}/api/chat", host.trim_end_matches('/'));

    let body = json!({
        "model": model,
        "stream": false,
        "messages": [{
            "role": "user",
            "content": "Extract all text from this document accurately as clean Markdown. Preserve tables and math formulas ($...$). Output only the extracted content.",
            "images": [b64]
        }]
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(120))
        .build();
    let resp = agent
        .post(&url)
        .send_json(body)
        .map_err(|e| CoreError::Processing(format!("Ollama HTTP request failed ({url}): {e}")))?;

    let val: Value = resp
        .into_json()
        .map_err(|e| CoreError::Processing(format!("Ollama JSON decode failed: {e}")))?;

    let text = val["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(CoreError::Processing(
            "Ollama returned empty OCR content".to_string(),
        ));
    }
    Ok(text)
}

pub fn run_mistral_ocr(image_path: &str) -> Result<String, CoreError> {
    let api_key = std::env::var("MISTRAL_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| {
            CoreError::InvalidParameter(
                "MISTRAL_API_KEY environment variable is not set".to_string(),
            )
        })?;
    let (b64, mime) = read_image_base64(image_path)?;
    let data_url = format!("data:{mime};base64,{b64}");

    let body = json!({
        "model": "mistral-ocr-latest",
        "document": {
            "type": "image_url",
            "image_url": data_url
        }
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(90))
        .build();
    let resp = agent
        .post("https://api.mistral.ai/v1/ocr")
        .set("Authorization", &format!("Bearer {api_key}"))
        .send_json(body)
        .map_err(|e| CoreError::Processing(format!("Mistral OCR API request failed: {e}")))?;

    let val: Value = resp
        .into_json()
        .map_err(|e| CoreError::Processing(format!("Mistral OCR JSON decode failed: {e}")))?;

    let mut pages_text = Vec::new();
    if let Some(pages) = val["pages"].as_array() {
        for p in pages {
            if let Some(md) = p["markdown"].as_str() {
                pages_text.push(md.trim().to_string());
            }
        }
    }
    let combined = pages_text.join("\n\n");
    if combined.is_empty() {
        return Err(CoreError::Processing(
            "Mistral OCR API returned no markdown pages".to_string(),
        ));
    }
    Ok(combined)
}

pub fn run_deepseek_api(image_path: &str) -> Result<String, CoreError> {
    let api_key = std::env::var("DEEPSEEK_API_KEY")
        .ok()
        .filter(|k| !k.trim().is_empty())
        .ok_or_else(|| {
            CoreError::InvalidParameter(
                "DEEPSEEK_API_KEY environment variable is not set".to_string(),
            )
        })?;
    let (b64, mime) = read_image_base64(image_path)?;
    let data_url = format!("data:{mime};base64,{b64}");
    let model = std::env::var("DEEPSEEK_OCR_MODEL").unwrap_or_else(|_| "deepseek-chat".to_string());

    let body = json!({
        "model": model,
        "messages": [{
            "role": "user",
            "content": [
                { "type": "text", "text": "Transcribe all text from this document into clean Markdown." },
                { "type": "image_url", "image_url": { "url": data_url } }
            ]
        }]
    });

    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(90))
        .build();
    let resp = agent
        .post("https://api.deepseek.com/v1/chat/completions")
        .set("Authorization", &format!("Bearer {api_key}"))
        .send_json(body)
        .map_err(|e| CoreError::Processing(format!("DeepSeek API request failed: {e}")))?;

    let val: Value = resp
        .into_json()
        .map_err(|e| CoreError::Processing(format!("DeepSeek API JSON decode failed: {e}")))?;

    let text = val["choices"][0]["message"]["content"]
        .as_str()
        .unwrap_or("")
        .trim()
        .to_string();
    if text.is_empty() {
        return Err(CoreError::Processing(
            "DeepSeek API returned empty OCR content".to_string(),
        ));
    }
    Ok(text)
}
