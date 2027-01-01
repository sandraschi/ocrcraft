use serde_json::{json, Value};

pub(crate) fn tool_input_schema(id: &str) -> Value {
    match id {
        "system.status" | "engine.list" | "ocr.languages" | "corpus.list" | "scan.list" => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        "ocr.process" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Picture, multi-page TIFF or PDF" },
                "engine": { "type": "string", "default": "auto", "description": "auto and winrt read on this PC; ollama-vlm asks the Ollama server set in OLLAMA_HOST; mistral-ocr and deepseek-api send the page to that cloud service" },
                "language": { "type": "string", "description": "Language of the text for the Windows reader, such as en, de or ja; see ocr_languages. Without it the languages of the Windows user are taken" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "diff.compare" => json!({
            "type": "object",
            "properties": {
                "left_text": { "type": "string" },
                "right_text": { "type": "string" },
                "left_label": { "type": "string", "default": "Original" },
                "right_label": { "type": "string", "default": "Revised" }
            },
            "required": ["left_text", "right_text"],
            "additionalProperties": false
        }),
        "corpus.register" => json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "source_path": { "type": "string" },
                "ocr_text": { "type": "string" },
                "engine": { "type": "string", "default": "auto" },
                "tags": { "type": "array", "items": { "type": "string" }, "default": [] }
            },
            "required": ["title", "source_path", "ocr_text"],
            "additionalProperties": false
        }),
        "corpus.search" | "wikicraft.search" => json!({
            "type": "object",
            "properties": {
                "query": { "type": "string" }
            },
            "required": ["query"],
            "additionalProperties": false
        }),
        "scan.capture" => json!({
            "type": "object",
            "properties": {
                "device_id": { "type": "string" },
                "source": { "type": "string", "default": "default", "description": "flatbed, feeder, transparency, auto, or default" },
                "output_dir": { "type": "string" },
                "mode": { "type": "string", "default": "document", "description": "document, photo, slide, negative_color, or negative_bw" },
                "dpi": { "type": "integer", "description": "Desired DPI (e.g. 300, 600, 1200, 2400)" },
                "duplex": { "type": "boolean", "default": false, "description": "Enable dual-side (duplex) ADF scanning when supported by feeder" }
            },
            "additionalProperties": false
        }),
        "scan.escl_capabilities" => json!({
            "type": "object",
            "properties": {
                "base_url": { "type": "string", "description": "Scanner HTTP/HTTPS base URL (e.g. http://192.168.1.50:8080)" }
            },
            "required": ["base_url"],
            "additionalProperties": false
        }),
        "scan.escl_capture" => json!({
            "type": "object",
            "properties": {
                "base_url": { "type": "string" },
                "source": { "type": "string", "default": "default", "description": "flatbed or feeder" },
                "dpi": { "type": "integer", "default": 300 },
                "color_mode": { "type": "string", "default": "color", "description": "color, grayscale, negative_color, or negative_bw" },
                "output_dir": { "type": "string" },
                "duplex": { "type": "boolean", "default": false }
            },
            "required": ["base_url"],
            "additionalProperties": false
        }),
        "scan.interleave_duplex" => json!({
            "type": "object",
            "properties": {
                "odd_paths": { "type": "array", "items": { "type": "string" } },
                "even_paths": { "type": "array", "items": { "type": "string" } },
                "reverse_even": { "type": "boolean", "default": true }
            },
            "required": ["odd_paths", "even_paths"],
            "additionalProperties": false
        }),
        "image.rotate" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "degrees": { "type": "integer", "enum": [0, 90, 180, 270] }
            },
            "required": ["path", "degrees"],
            "additionalProperties": false
        }),
        "image.split_spread" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "gutter_search_ratio": { "type": "number", "default": 0.2 },
                "trim_margin_px": { "type": "integer", "default": 4 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "image.clean_shadow" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "radius": { "type": "integer", "default": 12 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "image.check_blank" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "ink_threshold": { "type": "number", "default": 0.005 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "pdf.create_searchable" => json!({
            "type": "object",
            "properties": {
                "image_path": { "type": "string" },
                "output_path": { "type": "string" },
                "engine": { "type": "string", "default": "auto" },
                "language": { "type": "string", "description": "Language of the text, see ocr_languages" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["image_path", "output_path"],
            "additionalProperties": false
        }),
        "pdf.create_searchable_batch" => json!({
            "type": "object",
            "properties": {
                "image_paths": { "type": "array", "items": { "type": "string" } },
                "output_path": { "type": "string" },
                "engine": { "type": "string", "default": "auto" },
                "language": { "type": "string", "description": "Language of the text, see ocr_languages" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["image_paths", "output_path"],
            "additionalProperties": false
        }),
        "pdf.inspect" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "pdf.transform" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "output_path": { "type": "string" },
                "overwrite": { "type": "boolean", "default": false },
                "plan": {
                    "type": "array",
                    "description": "Ordered list of pages to keep (omit a page index to drop it)",
                    "items": {
                        "type": "object",
                        "properties": {
                            "index": { "type": "integer", "description": "0-based source page index" },
                            "rotation": { "type": "integer", "default": 0, "description": "Additional clockwise rotation in degrees (0, 90, 180, 270)" }
                        },
                        "required": ["index"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["path", "output_path", "plan"],
            "additionalProperties": false
        }),
        "pdf.redact" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "output_path": { "type": "string" },
                "dpi": { "type": "integer", "default": 150, "description": "Raster DPI for redacted pages (72-600, e.g. 150 or 300)" },
                "keep_unredacted_searchable": { "type": "boolean", "default": true, "description": "Keep pages without redaction boxes vector-sharp and searchable" },
                "overwrite": { "type": "boolean", "default": false },
                "redactions": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "page_index": { "type": "integer" },
                            "rect": {
                                "type": "array",
                                "items": { "type": "number" },
                                "minItems": 4,
                                "maxItems": 4
                            }
                        },
                        "required": ["page_index", "rect"],
                        "additionalProperties": false
                    }
                }
            },
            "required": ["path", "output_path", "redactions"],
            "additionalProperties": false
        }),
        "export.docx" | "export.rtf" => json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" },
                "output_path": { "type": "string" },
                "title": { "type": "string" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["text", "output_path"],
            "additionalProperties": false
        }),
        "export.xlsx" => json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" },
                "output_path": { "type": "string" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["text", "output_path"],
            "additionalProperties": false
        }),
        "export.epub" => json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "author": { "type": "string", "default": "" },
                "chapters": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "title": { "type": "string" },
                            "text": { "type": "string" }
                        },
                        "required": ["title", "text"],
                        "additionalProperties": false
                    }
                },
                "output_path": { "type": "string" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["title", "chapters", "output_path"],
            "additionalProperties": false
        }),
        "organize.classify" => json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "text": { "type": "string" }
            },
            "required": ["title", "text"],
            "additionalProperties": false
        }),
        "organize.file" => json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "text": { "type": "string" },
                "source_path": { "type": "string" },
                "archive_root": { "type": "string" }
            },
            "required": ["title", "text"],
            "additionalProperties": false
        }),
        "wikicraft.publish" => json!({
            "type": "object",
            "properties": {
                "title": { "type": "string" },
                "ocr_text": { "type": "string" },
                "slug": { "type": "string" },
                "source_path": { "type": "string" },
                "tags": { "type": "array", "items": { "type": "string" }, "default": [] }
            },
            "required": ["title", "ocr_text"],
            "additionalProperties": false
        }),
        "photo.invert_negative" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "color_mode": { "type": "string", "default": "c41", "description": "c41 (color negative) or bw (monochrome negative)" },
                "gamma": { "type": "number", "default": 1.0 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photo.split_bed" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "min_area_ratio": { "type": "number", "default": 0.03 },
                "bg_tolerance": { "type": "integer", "default": 24 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photo.despeckle" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "radius": { "type": "integer", "default": 1 }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photocraft.send" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "label": { "type": "string" },
                "dpi": { "type": "integer" },
                "film_mode": { "type": "string" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "lightcraft.send" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "label": { "type": "string" },
                "dpi": { "type": "integer" },
                "film_mode": { "type": "string" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photo.ir_clean" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "ir_path": { "type": "string", "description": "Optional separate monochrome infrared scan file; omit only when alpha_is_ir is true on a 4-channel RGBI scan" },
                "strength": { "type": "string", "default": "medium", "description": "light, medium, or heavy" },
                "alpha_is_ir": { "type": "boolean", "default": false, "description": "Set true only when the 4th channel of path is an infrared scan (not regular PNG transparency)" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photo.restore_fading" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "strength": { "type": "number", "default": 0.8, "description": "Blend factor 0.0 to 1.0" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "photo.reduce_grain" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "strength": { "type": "string", "default": "medium", "description": "light, medium, or heavy" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "scan.photocopy" => json!({
            "type": "object",
            "properties": {
                "device_id": { "type": "string" },
                "source": { "type": "string", "default": "default", "description": "default, flatbed, or feeder" },
                "mode": { "type": "string", "default": "document", "description": "document, photo, slide, or negative" },
                "dpi": { "type": "integer" },
                "duplex": { "type": "boolean", "default": false }
            },
            "required": [],
            "additionalProperties": false
        }),
        "batch.process_folder" => json!({
            "type": "object",
            "properties": {
                "inbox_dir": { "type": "string" },
                "output_dir": { "type": "string" },
                "engine": { "type": "string", "default": "auto" },
                "language": { "type": "string", "description": "Language of the text, see ocr_languages" },
                "create_searchable_pdf": { "type": "boolean", "default": true },
                "organize": { "type": "boolean", "default": true },
                "move_processed": { "type": "boolean", "default": true }
            },
            "required": ["inbox_dir"],
            "additionalProperties": false
        }),
        "image.deskew" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string" },
                "max_angle_deg": { "type": "number", "default": 12.0, "description": "Maximum slant angle in degrees to search (1-20)" }
            },
            "required": ["path"],
            "additionalProperties": false
        }),
        "shoebox.process" => json!({
            "type": "object",
            "properties": {
                "input_paths": { "type": "array", "items": { "type": "string" }, "description": "Receipt image/PDF file paths or folders" },
                "output_dir": { "type": "string", "description": "Folder where shoebox.pdf and shoebox.xlsx are written" },
                "engine": { "type": "string", "default": "auto" },
                "language": { "type": "string" },
                "title": { "type": "string" },
                "overwrite": { "type": "boolean", "default": false }
            },
            "required": ["input_paths", "output_dir"],
            "additionalProperties": false
        }),
        "film.list" => json!({
            "type": "object",
            "properties": {
                "include_mock": { "type": "boolean", "default": false, "description": "Include a deterministic virtual OpticFilm 8200i for offline tests" }
            },
            "additionalProperties": false
        }),
        _ => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": true
        }),
    }
}
