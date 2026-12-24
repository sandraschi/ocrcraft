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
        "notifications/initialized" => None,
        "tools/list" => {
            let tools: Vec<Value> = command_catalog()
                .into_iter()
                .map(|spec| {
                    json!({
                        "name": spec.id,
                        "description": spec.description,
                        "inputSchema": {
                            "type": "object",
                            "properties": {},
                            "additionalProperties": true
                        }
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
            let text = serde_json::to_string_pretty(&out).unwrap_or_else(|_| "{}".to_string());
            Some(json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": text }]
                }
            }))
        }
        _ => Some(json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Method not found: {method}") }
        })),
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
        CliCommand::Run { id, params } => {
            let parsed_params: Value = serde_json::from_str(&params).unwrap_or_else(|_| json!({}));
            let res = dispatch_json(&mut engine, &id, parsed_params);
            let out = serde_json::to_string_pretty(&res).unwrap_or_else(|_| "{}".to_string());
            println!("{out}");
        }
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
}
