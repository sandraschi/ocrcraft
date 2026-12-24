#![forbid(unsafe_code)]
#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    clippy::unreachable
)]

use std::io::{self, BufRead, Write};

use clap::{Parser, Subcommand};
use ocrcraft_core::{command_catalog, Command, OcrCraftEngine};
use serde_json::{json, Value};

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
                "source": { "type": "string", "default": "default" },
                "output_dir": { "type": "string" }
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
        "export.docx" => json!({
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
        _ => json!({
            "type": "object",
            "properties": {},
            "additionalProperties": true
        }),
    }
}

fn handle_mcp_request(engine: &mut OcrCraftEngine, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(Value::as_str)?;
    let id = req.get("id").cloned();

    match method {
        "initialize" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {} },
                "serverInfo": {
                    "name": "ocrcraft-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                }
            }
        })),
        "ping" => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        })),
        "notifications/initialized" => None,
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
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            }))
        }
        "tools/call" => {
            let params = req.get("params").cloned().unwrap_or_else(|| json!({}));
            let tool_name = params.get("name").and_then(Value::as_str).unwrap_or("");
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let out = dispatch_json(engine, tool_name, args);
            let is_error = !out.get("ok").and_then(Value::as_bool).unwrap_or(false);
            let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string());
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": text }],
                    "isError": is_error
                }
            }))
        }
        _ => {
            // JSON-RPC 2.0 notifications omit "id" and must never receive a reply.
            let req_id = id?;
            Some(json!({
                "jsonrpc": "2.0",
                "id": req_id,
                "error": { "code": -32601, "message": format!("Method not found: {method}") }
            }))
        }
    }
}

fn run_mcp_stdio(engine: &mut OcrCraftEngine) -> io::Result<()> {
    let stdin = io::stdin();
    let mut stdout = io::stdout().lock();

    for line in stdin.lock().lines() {
        let raw = line?;
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let parsed: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(err) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": Value::Null,
                    "error": { "code": -32700, "message": format!("Parse error: {err}") }
                });
                writeln!(stdout, "{err_resp}")?;
                stdout.flush()?;
                continue;
            }
        };
        if let Some(resp) = handle_mcp_request(engine, &parsed) {
            writeln!(stdout, "{resp}")?;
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
}
