#!/usr/bin/env pwsh
# build-msi.ps1 — Costruisce l'installer MSI di FerrumTerm con WiX (candle + light).
# Uso: ./build-msi.ps1 [versione]
# Requisiti sul runner Windows: WiX Toolset (candle.exe, light.exe) nel PATH.
$ErrorActionPreference = 'Stop'
set -euo pipefail 2>$null | Out-Null  # best-effort compatibilità bash-style

$REPO_ROOT = Resolve-Path "$PSScriptRoot/../../.."
$MSI_DIR = Join-Path $REPO_ROOT "packaging/windows/msi"
$WXS = Join-Path $MSI_DIR "Product.wxs"
$OUTPUT_DIR = Join-Path $REPO_ROOT "msi-out"

$VERSION = if ($args.Count -gt 0) { $args[0] } else {
  $cargoToml = Join-Path $REPO_ROOT "ferrumterm/Cargo.toml"
  (Get-Content $cargoToml | Select-String '^version = ').ToString() -replace '^version = "',"" -replace '".*$',''
}

$MSI_OUT = Join-Path $OUTPUT_DIR "ferrumterm-${VERSION}-x64.msi"
$WIXOBJ = Join-Path $OUTPUT_DIR "product.wixobj"

Write-Host "=== Build MSI FerrumTerm v${VERSION} ==="
Write-Host "WXS: $WXS"
Write-Host "Output: $MSI_OUT"

if (-not (Test-Path $OUTPUT_DIR)) { New-Item -ItemType Directory -Path $OUTPUT_DIR | Out-Null }

# Verifica che il binario esista (prodotto da CI: target/release/ferrumterm.exe)
$EXE = Join-Path $REPO_ROOT "target/release/ferrumterm.exe"
if (-not (Test-Path $EXE)) {
  Write-Error "Binario non trovato: $EXE. Buildare prima target/release/ferrumterm.exe."
  exit 1
}

# Compila il sorgente WiX in oggetto.
& candle.exe -nologo -arch x64 -ext WixUtilExtension -ext WixUIExtension -out $WIXOBJ $WXS
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

# Linka l'oggetto in MSI.
& light.exe -nologo -ext WixUtilExtension -ext WixUIExtension -out $MSI_OUT $WIXOBJ
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "MSI generato: $MSI_OUT"
Get-Item $MSI_OUT | Select-Object Name, Length, LastWriteTime
