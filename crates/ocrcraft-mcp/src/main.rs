#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::io::{self, Write};

use clap::{Parser, Subcommand};
use craft_jsonrpc::{error_response, process_legacy, RpcError};
use craft_mcp_server::{read_message, Incoming, SUPPORTED_VERSIONS};
use ocrcraft_core::{command_catalog, Command, OcrCraftEngine};
use serde_json::{json, Value};

const MAX_LINE_BYTES: usize = 16 * 1024 * 1024;
const PARSE_ERROR: i64 = -32700;
const METHOD_NOT_FOUND: i64 = -32601;

#[derive(Parser)]
#[command(
    name = "ocrcraft-mcp",
    version,
    about = "OCRCraft CLI and MCP stdio server"
)]
struct Cli {
    #[command(subcommand)]
    cmd: CliCommand,
}

#[derive(Subcommand)]
enum CliCommand {
    /// Print the command catalog
    Commands {
        #[arg(long)]
        json: bool,
    },
    /// Run a single command by id with JSON params
    Run {
        id: String,
        #[arg(long, default_value = "{}")]
        params: String,
    },
    /// Run pure JSON-RPC 2.0 MCP server over stdio
    Mcp,
}

fn dispatch_json(engine: &mut OcrCraftEngine, id: &str, params: Value) -> Value {
    let payload = if params.is_null() || params == json!({}) {
        json!({ "command": id })
    } else {
        json!({ "command": id, "params": params })
    };
    let parsed: Result<Command, _> = serde_json::from_value(payload);
    match parsed {
        Ok(cmd) => match engine.dispatch(cmd) {
            Ok(result) => json!({ "ok": true, "result": result }),
            Err(err) => json!({ "ok": false, "error": err.to_string() }),
        },
        Err(err) => json!({ "ok": false, "error": format!("invalid_params: {err}") }),
    }
}

fn parse_cli_params(raw: &str) -> Result<Value, String> {
    serde_json::from_str::<Value>(raw).map_err(|e| format!("invalid_params_json: {e}"))
}

fn tool_input_schema(id: &str) -> Value {
    match id {
        "system.status" | "engine.list" | "corpus.list" | "scan.list" => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": false
        }),
        "ocr.process" => json!({
            "type": "object",
            "properties": {
                "path": { "type": "string", "description": "Path to input image file" },
                "engine": { "type": "string", "default": "auto", "description": "OCR engine id (auto, winrt, ollama-vlm, mistral-ocr, deepseek-api, demo)" }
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
                "dpi": { "type": "integer", "description": "Desired DPI (e.g. 300, 600, 1200, 2400)" }
            },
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
                "radius": { "type": "integer", "default": 24 }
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
                "engine": { "type": "string", "default": "auto" }
            },
            "required": ["image_path", "output_path"],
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
                "plan": {
                    "type": "array",
                    "items": {
                        "type": "object",
                        "properties": {
                            "page_index": { "type": "integer" },
                            "rotate": { "type": "integer", "default": 0 },
                            "drop": { "type": "boolean", "default": false }
                        },
                        "required": ["page_index"]
                    }
                }
            },
            "required": ["path", "output_path", "plan"],
            "additionalProperties": false
        }),
        "export.docx" | "export.rtf" => json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" },
                "output_path": { "type": "string" },
                "title": { "type": "string" }
            },
            "required": ["text", "output_path"],
            "additionalProperties": false
        }),
        "export.xlsx" => json!({
            "type": "object",
            "properties": {
                "text": { "type": "string" },
                "output_path": { "type": "string" }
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
                            "body": { "type": "string" }
                        },
                        "required": ["title", "body"]
                    }
                },
                "output_path": { "type": "string" }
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
        "batch.process_folder" => json!({
            "type": "object",
            "properties": {
                "inbox_dir": { "type": "string" },
                "output_dir": { "type": "string" },
                "engine": { "type": "string", "default": "auto" },
                "create_searchable_pdf": { "type": "boolean", "default": true },
                "organize": { "type": "boolean", "default": true },
                "move_processed": { "type": "boolean", "default": true }
            },
            "required": ["inbox_dir"],
            "additionalProperties": false
        }),
        _ => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": true
        }),
    }
}

fn dispatch_mcp_method(
    engine: &mut OcrCraftEngine,
    method: &str,
    params: &Value,
) -> Result<Value, RpcError> {
    match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = asked
                .filter(|v| SUPPORTED_VERSIONS.contains(v))
                .unwrap_or(SUPPORTED_VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": { "tools": { "listChanged": false } },
                "serverInfo": {
                    "name": "ocrcraft-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => {
            let tools: Vec<Value> = command_catalog()
                .into_iter()
                .map(|spec| {
                    json!({
                        "name": spec.id,
                        "description": spec.description,
                        "inputSchema": tool_input_schema(&spec.id)
                    })
                })
                .collect();
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let out = dispatch_json(engine, tool_name, args);
            let is_error = !out.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string());
            Ok(json!({
                "content": [{ "type": "text", "text": text }],
                "isError": is_error
            }))
        }
        _ => Err(RpcError::new(
            METHOD_NOT_FOUND,
            format!("Method not found: {method}"),
        )),
    }
}

fn handle_mcp_request(engine: &mut OcrCraftEngine, req: &Value) -> Option<Value> {
    process_legacy(
        req,
        |rpc_req| {
            let params = rpc_req.params.cloned().unwrap_or(Value::Null);
            dispatch_mcp_method(engine, rpc_req.method, &params)
        },
        |_| {},
    )
}

fn run_mcp_stdio(engine: &mut OcrCraftEngine) -> io::Result<()> {
    let stdin = io::stdin();
    let mut reader = stdin.lock();
    let mut stdout = io::stdout().lock();

    while let Some(incoming) = read_message(&mut reader, MAX_LINE_BYTES)? {
        let reply = match incoming {
            Incoming::Line(raw) => {
                let trimmed = raw.trim();
                if trimmed.is_empty() {
                    None
                } else {
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(parsed) => handle_mcp_request(engine, &parsed).map(|v| v.to_string()),
                        Err(err) => Some(
                            error_response(
                                Value::Null,
                                RpcError::new(PARSE_ERROR, format!("Parse error: {err}")),
                            )
                            .to_string(),
                        ),
                    }
                }
            }
            Incoming::Refused(err_json) => Some(err_json),
        };
        if let Some(resp) = reply {
            stdout.write_all(resp.as_bytes())?;
            stdout.write_all(b"\n")?;
            stdout.flush()?;
        }
    }
    Ok(())
}

fn open_engine() -> OcrCraftEngine {
    if let Ok(base) = std::env::var("LOCALAPPDATA") {
        let db_path = std::path::PathBuf::from(base)
            .join("ocrcraft")
            .join("corpus.db");
        if let Ok(eng) = OcrCraftEngine::open_persistent(&db_path) {
            return eng;
        }
    }
    match OcrCraftEngine::new() {
        Ok(eng) => eng,
        Err(err) => {
            eprintln!("ocrcraft-mcp fatal engine init error: {err}");
            std::process::exit(1);
        }
    }
}

fn main() {
    let cli = Cli::parse();
    let mut engine = open_engine();

    match cli.cmd {
        CliCommand::Commands { json: as_json } => {
            let catalog = command_catalog();
            if as_json {
                let out =
                    serde_json::to_string_pretty(&catalog).unwrap_or_else(|_| "[]".to_string());
                println!("{out}");
            } else {
                for spec in catalog {
                    println!("{} - {}", spec.id, spec.description);
                }
            }
        }
        CliCommand::Run { id, params } => match parse_cli_params(&params) {
            Ok(parsed_params) => {
                let res = dispatch_json(&mut engine, &id, parsed_params);
                let out = serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".to_string());
                println!("{out}");
            }
            Err(err) => {
                let res = json!({ "ok": false, "error": err });
                let out = serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".to_string());
                println!("{out}");
                std::process::exit(2);
            }
        },
        CliCommand::Mcp => {
            if let Err(err) = run_mcp_stdio(&mut engine) {
                eprintln!("ocrcraft-mcp stdio error: {err}");
                std::process::exit(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_and_tools_list_succeed() -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let init = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}),
        );
        assert!(init.is_some());

        let list = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}}),
        );
        assert!(list.is_some());
        if let Some(val) = list {
            let tools = val["result"]["tools"].as_array();
            assert!(tools.is_some());
            assert!(tools.map_or(0, Vec::len) >= 12);
        }
        Ok(())
    }

    #[test]
    fn mcp_tools_call_system_status() -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let call = handle_mcp_request(
            &mut engine,
            &json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": { "name": "system.status", "arguments": {} }
            }),
        );
        assert!(call.is_some());
        Ok(())
    }

    #[test]
    fn mcp_tools_list_exposes_real_input_schemas() -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let list = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 4, "method": "tools/list", "params": {}}),
        )
        .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing tools/list".into()))?;
        let tools = list["result"]["tools"]
            .as_array()
            .ok_or_else(|| ocrcraft_core::CoreError::Processing("tools not array".into()))?;
        let ocr = tools
            .iter()
            .find(|t| t["name"] == "ocr.process")
            .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing ocr.process".into()))?;
        assert!(ocr["inputSchema"]["properties"]["path"].is_object());
        assert_eq!(ocr["inputSchema"]["required"], json!(["path"]));
        Ok(())
    }

    #[test]
    fn mcp_failed_tool_call_sets_is_error_true() -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let call = handle_mcp_request(
            &mut engine,
            &json!({
                "jsonrpc": "2.0",
                "id": 5,
                "method": "tools/call",
                "params": { "name": "ocr.process", "arguments": { "path": "missing_999.png", "engine": "demo" } }
            }),
        )
        .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing response".into()))?;
        assert_eq!(call["result"]["isError"], json!(true));
        Ok(())
    }

    #[test]
    fn mcp_handles_ping_and_ignores_unknown_notifications() -> Result<(), ocrcraft_core::CoreError>
    {
        let mut engine = OcrCraftEngine::new()?;
        let ping = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 6, "method": "ping"}),
        )
        .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing ping response".into()))?;
        assert_eq!(ping["result"], json!({}));

        let notif = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "method": "notifications/cancelled", "params": {}}),
        );
        assert!(notif.is_none());
        Ok(())
    }

    #[test]
    fn parse_cli_params_rejects_broken_json() {
        assert!(parse_cli_params("{broken").is_err());
        assert_eq!(parse_cli_params("{}").ok(), Some(json!({})));
    }

    #[test]
    fn mcp_tools_list_covers_all_twenty_nine_commands_with_batch_schema(
    ) -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let list = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 9, "method": "tools/list", "params": {}}),
        )
        .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing tools/list".into()))?;
        let tools = list["result"]["tools"]
            .as_array()
            .ok_or_else(|| ocrcraft_core::CoreError::Processing("tools not array".into()))?;
        assert_eq!(tools.len(), 29);
        let batch = tools
            .iter()
            .find(|t| t["name"] == "batch.process_folder")
            .ok_or_else(|| {
                ocrcraft_core::CoreError::Processing("missing batch.process_folder".into())
            })?;
        assert_eq!(batch["inputSchema"]["required"], json!(["inbox_dir"]));
        Ok(())
    }

    #[test]
    fn mcp_unknown_method_returns_method_not_found() -> Result<(), ocrcraft_core::CoreError> {
        let mut engine = OcrCraftEngine::new()?;
        let resp = handle_mcp_request(
            &mut engine,
            &json!({"jsonrpc": "2.0", "id": 10, "method": "nonexistent/method"}),
        )
        .ok_or_else(|| ocrcraft_core::CoreError::Processing("missing error response".into()))?;
        assert_eq!(resp["error"]["code"], json!(-32601));
        Ok(())
    }
}
