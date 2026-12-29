# Builds `localdev-helper.exe` with helper-scoped static CRT (`+crt-static`)
# and stages it as Tauri's Windows x64 externalBin sidecar.
# Uses an isolated CARGO_TARGET_DIR so `localdev-studio.exe` keeps its own flags/cache.
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$TargetDir = Join-Path $RepoRoot "target\helper-static-crt"
$BuiltExe = Join-Path $TargetDir "release\localdev-helper.exe"
$BinariesDir = Join-Path $RepoRoot "src-tauri\binaries"
$SidecarExe = Join-Path $BinariesDir "localdev-helper-x86_64-pc-windows-msvc.exe"

Write-Host "[prepare-helper] Building localdev-helper (x86_64-pc-windows-msvc, +crt-static)..."
$PrevTargetDir = $env:CARGO_TARGET_DIR
$PrevRustFlags = $env:RUSTFLAGS
try {
    $env:CARGO_TARGET_DIR = $TargetDir
    $env:RUSTFLAGS = "-C target-feature=+crt-static"
    & cargo build --release --locked --target x86_64-pc-windows-msvc -p localdev-helper
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build for localdev-helper failed with exit code $LASTEXITCODE"
    }
    $BuiltExe = Join-Path $TargetDir "x86_64-pc-windows-msvc\release\localdev-helper.exe"
}
finally {
    if ($null -eq $PrevTargetDir) { Remove-Item Env:CARGO_TARGET_DIR -ErrorAction SilentlyContinue } else { $env:CARGO_TARGET_DIR = $PrevTargetDir }
    if ($null -eq $PrevRustFlags) { Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue } else { $env:RUSTFLAGS = $PrevRustFlags }
}

if (-not (Test-Path -LiteralPath $BuiltExe -PathType Leaf)) {
    throw "Expected built helper binary not found: $BuiltExe"
}

# Verify helper launches cleanly and reports version.
$VersionOut = (& $BuiltExe --version).Trim()
if ($LASTEXITCODE -ne 0 -or -not $VersionOut.StartsWith("localdev-helper ")) {
    throw "Helper --version smoke check failed (exit $LASTEXITCODE, output: '$VersionOut')"
}
Write-Host "[prepare-helper] Smoke check OK: $VersionOut"

# Verify zero VCRUNTIME140.dll dynamic dependency when dumpbin.exe is available.
$Dumpbin = Get-ChildItem -Path "C:\Program Files\Microsoft Visual Studio" -Filter "dumpbin.exe" -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -like "*\Hostx64\x64\dumpbin.exe" } |
    Select-Object -First 1 -ExpandProperty FullName
if ($Dumpbin) {
    $Deps = & $Dumpbin /NOLOGO /DEPENDENTS $BuiltExe
    if ($LASTEXITCODE -ne 0) {
        throw "dumpbin /DEPENDENTS failed with exit code $LASTEXITCODE"
    }
    $BadImports = $Deps | Where-Object { $_ -match "VCRUNTIME140|MSVCP140" }
    if ($BadImports) {
        throw "Helper unexpectedly depends on VC++ runtime DLL(s): $($BadImports -join ', ')"
    }
    Write-Host "[prepare-helper] PE import check OK (no VCRUNTIME140/MSVCP140 dependency)."
} else {
    Write-Warning "[prepare-helper] dumpbin.exe not found; skipping PE import check."
}

New-Item -ItemType Directory -Path $BinariesDir -Force | Out-Null
Copy-Item -LiteralPath $BuiltExe -Destination $SidecarExe -Force
Write-Host "[prepare-helper] Staged sidecar: $SidecarExe ($((Get-Item -LiteralPath $SidecarExe).Length) bytes)"
