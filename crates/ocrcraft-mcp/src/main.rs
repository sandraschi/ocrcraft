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
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use craft_jsonrpc::{error_response, process_legacy, RpcError};
use craft_mcp_server::{read_message, Incoming, SUPPORTED_VERSIONS};
use ocrcraft_core::roots::Roots;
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
    /// Run a single command by id with JSON params. Ends with 0 if the command worked, 1 if it
    /// failed and 2 if the params are no JSON
    Run {
        id: String,
        #[arg(long, default_value = "{}")]
        params: String,
    },
    /// Serve an agent over stdio (MCP). It may only use the folders given here; both kinds are
    /// required and can be repeated
    Mcp {
        /// Folder whose files the agent may read
        #[arg(long = "automation-read-root", value_name = "DIR")]
        read_roots: Vec<PathBuf>,
        /// Folder in which the agent may read and write
        #[arg(long = "automation-write-root", value_name = "DIR")]
        write_roots: Vec<PathBuf>,
    },
}

/// Agents get "ocr_process" for "ocr.process", as several of them refuse dots in names.
fn tool_name(id: &str) -> String {
    id.replace('.', "_")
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

mod schemas;
use schemas::tool_input_schema;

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
                        "name": tool_name(&spec.id),
                        "description": spec.description,
                        "inputSchema": tool_input_schema(&spec.id)
                    })
                })
                .collect();
            Ok(json!({ "tools": tools }))
        }
        "tools/call" => {
            let asked = params.get("name").and_then(Value::as_str).unwrap_or("");
            let id = command_catalog()
                .into_iter()
                .map(|spec| spec.id)
                .find(|id| id == asked || tool_name(id) == asked);
            let args = params
                .get("arguments")
                .cloned()
                .unwrap_or_else(|| json!({}));
            let out = dispatch_json(engine, id.as_deref().unwrap_or(asked), args);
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
                // Windows PowerShell 5.1 can put a byte-order mark in front.
                let trimmed = raw.trim_start_matches('\u{feff}').trim();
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

fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).unwrap_or_else(|_| "{}".to_string())
    );
}

fn main() -> ExitCode {
    match Cli::parse().cmd {
        CliCommand::Commands { json: as_json } => {
            let catalog = command_catalog();
            if as_json {
                print_json(&json!(catalog));
            } else {
                for spec in catalog {
                    println!("{} - {}", spec.id, spec.description);
                }
            }
            ExitCode::SUCCESS
        }
        CliCommand::Run { id, params } => match parse_cli_params(&params) {
            Ok(params) => {
                let res = dispatch_json(&mut open_engine(), &id, params);
                print_json(&res);
                let has_failures = res["result"]["failed_count"].as_u64().unwrap_or(0) > 0;
                if res["ok"] == true && !has_failures {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(1)
                }
            }
            Err(err) => {
                print_json(&json!({ "ok": false, "error": err }));
                ExitCode::from(2)
            }
        },
        CliCommand::Mcp {
            read_roots,
            write_roots,
        } => {
            let roots = match Roots::new(&read_roots, &write_roots) {
                Ok(roots) => roots,
                Err(err) => {
                    eprintln!("ocrcraft-mcp does not start: {err}");
                    return ExitCode::from(2);
                }
            };
            let mut engine = match OcrCraftEngine::open_for_roots(roots) {
                Ok(eng) => eng,
                Err(err) => {
                    eprintln!("ocrcraft-mcp fatal engine init error: {err}");
                    return ExitCode::from(1);
                }
            };
            if let Err(err) = run_mcp_stdio(&mut engine) {
                eprintln!("ocrcraft-mcp stdio error: {err}");
                return ExitCode::from(1);
            }
            ExitCode::SUCCESS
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
            .find(|t| t["name"] == "ocr_process")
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
    fn mcp_tools_list_covers_every_command_with_batch_schema(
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
        assert_eq!(tools.len(), command_catalog().len());
        let batch = tools
            .iter()
            .find(|t| t["name"] == "batch_process_folder")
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

    fn synthesize_from_schema(schema: &Value) -> Value {
        if let Some(def) = schema.get("default") {
            return def.clone();
        }
        match schema
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("string")
        {
            "string" => json!("sample"),
            "integer" => {
                if let Some(first) = schema
                    .get("enum")
                    .and_then(Value::as_array)
                    .and_then(|a| a.first())
                {
                    first.clone()
                } else {
                    json!(1)
                }
            }
            "number" => json!(1.0),
            "boolean" => json!(true),
            "array" => {
                let item_schema = schema
                    .get("items")
                    .cloned()
                    .unwrap_or_else(|| json!({"type": "string"}));
                let count = schema.get("minItems").and_then(Value::as_u64).unwrap_or(1) as usize;
                let items: Vec<Value> = (0..count)
                    .map(|_| synthesize_from_schema(&item_schema))
                    .collect();
                Value::Array(items)
            }
            "object" => {
                let mut map = serde_json::Map::new();
                if let Some(props) = schema.get("properties").and_then(Value::as_object) {
                    let req: Vec<&str> = schema
                        .get("required")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).collect())
                        .unwrap_or_default();
                    for (k, prop_schema) in props {
                        if req.contains(&k.as_str()) || prop_schema.get("default").is_some() {
                            map.insert(k.clone(), synthesize_from_schema(prop_schema));
                        }
                    }
                }
                Value::Object(map)
            }
            _ => json!("sample"),
        }
    }

    /// Every parameter that names a file is checked: found by its name in the schemas, so a new
    /// command cannot be forgotten.
    #[test]
    fn no_file_parameter_leads_out_of_the_folders() -> Result<(), Box<dyn std::error::Error>> {
        let base = std::env::temp_dir().join(format!("ocrcraft_roots_{}", std::process::id()));
        let home = base.join("home");
        std::fs::create_dir_all(&home)?;
        let inside = home.join("page.png");
        std::fs::write(&inside, b"stub")?;
        let outside = base.join("page.png");
        std::fs::write(&outside, b"stub")?;
        let mut engine = OcrCraftEngine::new()?;
        let folder = [home.clone()];
        engine.limit_to(Roots::new(&folder, &folder)?);

        let is_file = |name: &str| {
            ["path", "paths", "dir", "root"]
                .iter()
                .any(|end| name == *end || name.ends_with(&format!("_{end}")))
        };
        let mut checked = 0;
        for spec in command_catalog() {
            let schema = tool_input_schema(&spec.id);
            let Some(props) = schema["properties"].as_object() else {
                continue;
            };
            let files: Vec<&String> = props.keys().filter(|name| is_file(name)).collect();
            for bad in &files {
                let mut params = synthesize_from_schema(&schema);
                for name in &files {
                    let path = if name == bad { &outside } else { &inside };
                    params[name.as_str()] = if props[name.as_str()]["type"] == "array" {
                        json!([path])
                    } else {
                        json!(path)
                    };
                }
                let error = dispatch_json(&mut engine, &spec.id, params)["error"].to_string();
                assert!(
                    error.contains("not allowed to"),
                    "{} {bad}: {error}",
                    spec.id
                );
                checked += 1;
            }
        }
        assert!(checked > 30, "only {checked} parameters were found");
        std::fs::remove_dir_all(&base)?;
        Ok(())
    }

    #[test]
    fn every_mcp_schema_parses_into_command_and_rejects_unknown_fields(
    ) -> Result<(), ocrcraft_core::CoreError> {
        for spec in command_catalog() {
            let schema = tool_input_schema(&spec.id);
            let params = synthesize_from_schema(&schema);
            let payload = if params == json!({}) {
                json!({ "command": spec.id })
            } else {
                json!({ "command": spec.id, "params": params.clone() })
            };
            let parsed: Result<Command, _> = serde_json::from_value(payload);
            assert!(
                parsed.is_ok(),
                "command '{}' failed to parse from its own MCP schema: {:?} (params: {})",
                spec.id,
                parsed.err(),
                params
            );

            // Unknown fields must be rejected for parameterized commands
            if let Some(mut obj) = params.as_object().cloned() {
                if !obj.is_empty() {
                    obj.insert("__unknown_field__".to_string(), json!(123));
                    let bad_payload = json!({ "command": spec.id, "params": Value::Object(obj) });
                    assert!(
                        serde_json::from_value::<Command>(bad_payload).is_err(),
                        "command '{}' silently ignored __unknown_field__",
                        spec.id
                    );
                }
            }
        }

        // Verify nested structs reject unknown fields
        let bad_plan = json!({
            "command": "pdf.transform",
            "params": {
                "path": "a.pdf",
                "output_path": "b.pdf",
                "plan": [{ "index": 0, "rotate": 90 }]
            }
        });
        assert!(serde_json::from_value::<Command>(bad_plan).is_err());

        let bad_epub = json!({
            "command": "export.epub",
            "params": {
                "title": "T",
                "output_path": "b.epub",
                "chapters": [{ "title": "C1", "body": "oops" }]
            }
        });
        assert!(serde_json::from_value::<Command>(bad_epub).is_err());

        // Verify image.clean_shadow default radius matches code default (12)
        let shadow_schema = tool_input_schema("image.clean_shadow");
        let parsed_shadow: Command = serde_json::from_value(json!({
            "command": "image.clean_shadow",
            "params": { "path": "a.png" }
        }))
        .map_err(|e| ocrcraft_core::CoreError::Processing(e.to_string()))?;
        if let Command::ImageCleanShadow { radius, .. } = parsed_shadow {
            assert_eq!(
                shadow_schema["properties"]["radius"]["default"],
                json!(radius)
            );
        }
        Ok(())
    }
}
