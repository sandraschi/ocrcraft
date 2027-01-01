//! The built program: what its exit code says, and when it refuses to serve an agent.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};

/// An empty profile, so that the depot of whoever runs the tests stays untouched.
struct Profile(PathBuf);

impl Profile {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ocrcraft_cli_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    fn start(&self, args: &[&str], input: &str) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_ocrcraft-mcp"))
            .args(args)
            .env("LOCALAPPDATA", &self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A program that refused may be gone already.
        let _ = writeln!(child.stdin.take().unwrap(), "{input}");
        child.wait_with_output().unwrap()
    }
}

impl Drop for Profile {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_script_can_tell_success_from_failure() {
    let profile = Profile::new("exit");
    let code = |args: &[&str]| profile.start(args, "").status.code();
    assert_eq!(code(&["run", "engine.list"]), Some(0));
    let missing = r#"{"path":"missing_999.png"}"#;
    assert_eq!(code(&["run", "ocr.process", "--params", missing]), Some(1));
    assert_eq!(code(&["run", "no.such_command"]), Some(1));
    assert_eq!(
        code(&["run", "ocr.process", "--params", "{broken"]),
        Some(2)
    );
}

/// Windows PowerShell 5.1 can put a byte-order mark in front of what it pipes.
#[test]
fn a_byte_order_mark_before_the_first_message_is_no_error() {
    let profile = Profile::new("bom");
    let dir = profile.0.to_str().unwrap();
    let folders = [
        "--automation-read-root",
        dir,
        "--automation-write-root",
        dir,
    ];
    let args: Vec<&str> = std::iter::once("mcp").chain(folders).collect();
    let hello = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let out = profile.start(&args, &format!("\u{feff}{hello}"));
    let answer = String::from_utf8_lossy(&out.stdout);
    assert!(answer.contains("serverInfo"), "{answer}");
}

/// RUSTSEC-2026-0187: such a file ended the whole program.
#[test]
fn a_pdf_nested_too_deeply_is_an_error() {
    let profile = Profile::new("nested");
    let file = profile.0.join("nested.pdf");
    let deep = 100_000;
    let mut pdf = "%PDF-1.5\n1 0 obj\n<</Type/Catalog/Pages 2 0 R/X ".to_string();
    pdf += &"[".repeat(deep);
    pdf += &"]".repeat(deep);
    pdf += ">>\nendobj\n";
    let pages = pdf.len();
    pdf += "2 0 obj\n<</Type/Pages/Kids[]/Count 0>>\nendobj\n";
    let xref = pdf.len();
    pdf += &format!(
        "xref\n0 3\n0000000000 65535 f \n0000000009 00000 n \n{pages:010} 00000 n \n\
         trailer\n<</Size 3/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n"
    );
    std::fs::write(&file, pdf).unwrap();
    for id in ["pdf.inspect", "ocr.process"] {
        let params = serde_json::json!({ "path": file }).to_string();
        let out = profile.start(&["run", id, "--params", &params], "");
        assert!(
            matches!(out.status.code(), Some(0 | 1)),
            "{id}: {:?}",
            out.status
        );
        assert!(!out.stdout.is_empty(), "{id} was cut off");
    }
}

#[test]
fn only_real_readers_are_offered() {
    let profile = Profile::new("engines");
    let out = profile.start(&["run", "engine.list"], "");
    let said: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let ids: Vec<&str> = said["result"]["engines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["id"].as_str().unwrap())
        .collect();
    assert!(ids.contains(&"winrt"));
    assert!(
        !ids.contains(&"demo") && !ids.contains(&"onnx-indra"),
        "{ids:?}"
    );
}

#[test]
fn an_agent_starts_only_with_both_folders() {
    let profile = Profile::new("agent");
    let folder = |name: &str| {
        let dir = profile.0.join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir.display().to_string()
    };
    let (read, write) = (folder("read"), folder("write"));
    let gone = profile.0.join("gone").display().to_string();
    let (r, w) = ("--automation-read-root", "--automation-write-root");
    let ask = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;

    for args in [
        &["mcp"][..],
        &["mcp", r, &read],
        &["mcp", w, &write],
        &["mcp", r, &gone, w, &write],
        &["mcp", r, &read, w, &gone],
    ] {
        let out = profile.start(args, ask);
        assert!(!out.status.success() && out.stdout.is_empty(), "{args:?}");
    }

    let outside = profile.0.join("secret.docx").display().to_string();
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": { "name": "export_docx", "arguments": { "text": "a", "output_path": outside } }
    });
    let out = profile.start(&["mcp", r, &read, w, &write], &format!("{ask}\n{call}"));
    assert!(out.status.success());
    let said = String::from_utf8(out.stdout).unwrap();
    let answers: Vec<serde_json::Value> = said
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert!(answers[0]["result"]["serverInfo"].is_object(), "{said}");
    assert_eq!(answers[1]["result"]["isError"], true);
    assert!(!profile.0.join("secret.docx").exists());
}

/// Claude Desktop shows the bundle's own list of tools.
#[test]
fn the_bundle_lists_every_tool_and_asks_for_the_folders() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../../mcpb/manifest.json")).unwrap();
    let listed: Vec<&str> = manifest["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    let wanted: Vec<String> = ocrcraft_core::command_catalog()
        .iter()
        .map(|c| c.id.replace('.', "_"))
        .collect();
    assert_eq!(listed, wanted);
    let args = manifest["server"]["mcp_config"]["args"].to_string();
    for root in ["--automation-read-root", "--automation-write-root"] {
        assert!(args.contains(root), "{args}");
    }
}

#[test]
fn hot_folder_with_failed_file_exits_nonzero() {
    let profile = Profile::new("hot_fail");
    let inbox = profile.0.join("inbox");
    let out = profile.0.join("out");
    std::fs::create_dir_all(&inbox).unwrap();
    std::fs::write(inbox.join("corrupt.png"), b"not a valid png").unwrap();
    let params = serde_json::json!({
        "inbox_dir": inbox,
        "output_dir": out,
        "engine": "winrt"
    })
    .to_string();
    let res = profile.start(&["run", "batch.process_folder", "--params", &params], "");
    assert_eq!(res.status.code(), Some(1), "{res:?}");
    let body: serde_json::Value = serde_json::from_slice(&res.stdout).unwrap();
    assert_eq!(body["ok"], true);
    assert_eq!(body["result"]["failed_count"], 1);
}
