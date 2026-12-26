#!/usr/bin/env pwsh
<#
.SYNOPSIS
    Build and launch OCRCraft (native pure-Rust egui desktop app or MCP stdio server).
.DESCRIPTION
    Zero Python, zero Node, zero localhost ports. Requires Rust/Cargo only when building from source.
.EXAMPLE
    .\start.ps1
    .\start.ps1 -Release
    .\start.ps1 -Mcp -ReadRoot D:\Scans -WriteRoot D:\ScansDone
    .\start.ps1 -BuildOnly
#>
[CmdletBinding()]
param(
    [switch]$Release,
    [switch]$Mcp,
    # Folders the agent may read, and may read and write. Needed with -Mcp.
    [string]$ReadRoot,
    [string]$WriteRoot,
    [switch]$BuildOnly,
    [switch]$ForceBuild
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $repoRoot

$cargoBin = Join-Path $env:USERPROFILE ".cargo\bin"
if (Test-Path $cargoBin) {
    $env:PATH = "$cargoBin;$env:PATH"
}

function Require-Tool {
    param([string]$Name, [string]$Hint)
    if (-not (Get-Command $Name -ErrorAction SilentlyContinue)) {
        Write-Error "Required tool '$Name' not found on PATH. $Hint"
        exit 1
    }
}

$profileDir = if ($Release) { "release" } else { "debug" }
$targetBin = if ($Mcp) { "ocrcraft-mcp.exe" } else { "ocrcraft-app.exe" }
$exePath = Join-Path $repoRoot "target\$profileDir\$targetBin"

if ($ForceBuild -or $BuildOnly -or -not (Test-Path $exePath)) {
    Require-Tool -Name "cargo" -Hint "Install Rust via https://rustup.rs"
    $cargoArgs = @("build", "--workspace")
    if ($Release) {
        $cargoArgs += "--release"
    }
    Write-Host "[ocrcraft] Building workspace ($profileDir)..." -ForegroundColor Cyan
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        Write-Error "cargo build failed with exit code $LASTEXITCODE"
        exit $LASTEXITCODE
    }
}

if ($BuildOnly) {
    Write-Host "[ocrcraft] Build complete: $exePath" -ForegroundColor Green
    exit 0
}

if (-not (Test-Path $exePath)) {
    Write-Error "Expected binary not found at $exePath"
    exit 1
}

if ($Mcp) {
    if (-not $ReadRoot -or -not $WriteRoot) {
        Write-Error '-Mcp needs -ReadRoot and -WriteRoot: the folders the agent may use'
        exit 1
    }
    & $exePath mcp --automation-read-root $ReadRoot --automation-write-root $WriteRoot
    exit $LASTEXITCODE
}

Write-Host "[ocrcraft] Launching $exePath" -ForegroundColor Green
Start-Process -FilePath $exePath -WorkingDirectory $repoRoot
