set shell := ["pwsh.exe", "-NoProfile", "-Command"]

cargo_env := '$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"'

default:
    @just --list

fmt:
    {{cargo_env}}; cargo fmt --all -- --check

clippy:
    {{cargo_env}}; cargo clippy --workspace --all-targets -- -D warnings

test:
    {{cargo_env}}; cargo test --workspace

check: fmt clippy test

gates:
    {{cargo_env}}; uv run python D:\Dev\repos\mcp-central-docs\scripts\craft-gates.py all --app-root .

run:
    {{cargo_env}}; cargo run -p ocrcraft-app

# Both folders must exist: just mcp D:\Scans D:\ScansDone
mcp read write:
    {{cargo_env}}; cargo run -p ocrcraft-mcp -- mcp --automation-read-root {{read}} --automation-write-root {{write}}

commands:
    {{cargo_env}}; cargo run -q -p ocrcraft-mcp -- commands --json

build-release:
    {{cargo_env}}; cargo build --release --workspace

# Checks, release build and installer in dist/. Nothing is published.
release-dry:
    powershell -NoProfile -ExecutionPolicy Bypass -File scripts/release.ps1
