# Verifies Windows x64 release artifacts produced by `tauri build --bundles nsis`
# and emits `SHA256SUMS.txt` + `release-metadata.json` alongside the installer.
# Read-only with respect to user data, hosts, PATH, services, and registry.
[CmdletBinding()]
param(
    [string]$OutputDir = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$TauriConfPath = Join-Path $RepoRoot "src-tauri\tauri.conf.json"
$PkgJsonPath = Join-Path $RepoRoot "package.json"
$CargoTomlPath = Join-Path $RepoRoot "Cargo.toml"

if (-not $OutputDir) {
    $OutputDir = Join-Path $RepoRoot "target\release\bundle\nsis"
}
if (-not (Test-Path -LiteralPath $OutputDir -PathType Container)) {
    throw "Installer output directory not found: $OutputDir"
}

# 1. Version consistency check across manifests
$TauriConf = Get-Content -LiteralPath $TauriConfPath -Raw | ConvertFrom-Json
$PkgJson = Get-Content -LiteralPath $PkgJsonPath -Raw | ConvertFrom-Json
$CargoToml = Get-Content -LiteralPath $CargoTomlPath -Raw
if ($CargoToml -notmatch '(?m)^\[workspace\.package\][\s\S]*?^version\s*=\s*"([^"]+)"') {
    throw "Could not parse workspace.package.version from Cargo.toml"
}
$CargoVersion = $Matches[1]
$TauriVersion = [string]$TauriConf.version
$PkgVersion = [string]$PkgJson.version

if (($CargoVersion -ne $TauriVersion) -or ($CargoVersion -ne $PkgVersion)) {
    throw "Version mismatch: Cargo.toml=$CargoVersion tauri.conf.json=$TauriVersion package.json=$PkgVersion"
}
$Version = $CargoVersion
Write-Host "[verify-release] Version consistency OK: $Version"

# 2. Required artifacts exist
$ProductName = [string]$TauriConf.productName
$ExpectedInstallerName = "${ProductName}_${Version}_x64-setup.exe"
$InstallerPath = Join-Path $OutputDir $ExpectedInstallerName
$StudioExe = Join-Path $RepoRoot "target\release\localdev-studio.exe"
$HelperExe = Join-Path $RepoRoot "src-tauri\binaries\localdev-helper-x86_64-pc-windows-msvc.exe"
$NsisScript = Join-Path $RepoRoot "target\release\nsis\x64\installer.nsi"
$DistDir = Join-Path $RepoRoot "dist"

foreach ($req in @($InstallerPath, $StudioExe, $HelperExe, $NsisScript, $DistDir)) {
    if (-not (Test-Path -LiteralPath $req)) {
        throw "Required build artifact missing: $req"
    }
}

# 3. Verify Studio metadata & PE imports
$StudioInfo = (Get-Item -LiteralPath $StudioExe).VersionInfo
if ($StudioInfo.FileVersion -ne $Version) {
    throw "localdev-studio.exe FileVersion mismatch: expected '$Version', got '$($StudioInfo.FileVersion)'"
}
if ($StudioInfo.ProductName -ne $ProductName) {
    throw "localdev-studio.exe ProductName mismatch: expected '$ProductName', got '$($StudioInfo.ProductName)'"
}

$InstallerInfo = (Get-Item -LiteralPath $InstallerPath).VersionInfo
if ($InstallerInfo.FileVersion -ne $Version) {
    throw "Installer FileVersion mismatch: expected '$Version', got '$($InstallerInfo.FileVersion)'"
}

# 4. Verify Helper launches cleanly and reports matching version
$HelperVer = (& $HelperExe --version).Trim()
if ($LASTEXITCODE -ne 0 -or $HelperVer -ne "localdev-helper $Version") {
    throw "Helper --version check failed: expected 'localdev-helper $Version', got '$HelperVer' (exit $LASTEXITCODE)"
}
Write-Host "[verify-release] Helper version OK: $HelperVer"

# 5. PE dependency check (no VCRUNTIME140/MSVCP140)
$Dumpbin = Get-ChildItem -Path "C:\Program Files\Microsoft Visual Studio" -Filter "dumpbin.exe" -Recurse -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -like "*\Hostx64\x64\dumpbin.exe" } |
    Select-Object -First 1 -ExpandProperty FullName
if ($Dumpbin) {
    foreach ($bin in @($StudioExe, $HelperExe)) {
        $deps = & $Dumpbin /NOLOGO /DEPENDENTS $bin
        if ($LASTEXITCODE -ne 0) {
            throw "dumpbin /DEPENDENTS failed on $bin (exit $LASTEXITCODE)"
        }
        $bad = $deps | Where-Object { $_ -match "VCRUNTIME140|MSVCP140" }
        if ($bad) {
            throw "Unexpected VC++ runtime dependency in ${bin}: $($bad -join ', ')"
        }
    }
    Write-Host "[verify-release] PE import checks OK (no VCRUNTIME140/MSVCP140)."
} else {
    Write-Warning "[verify-release] dumpbin.exe not found; PE import check skipped."
}

# 6. Verify frontend dist has zero source maps
$SourceMaps = @(Get-ChildItem -LiteralPath $DistDir -Recurse -File -Filter "*.map")
if ($SourceMaps.Count -gt 0) {
    throw "Forbidden source map(s) found in dist/: $($SourceMaps.FullName -join ', ')"
}
Write-Host "[verify-release] Frontend dist check OK (0 .map files)."

# 7. Verify NSIS script bundles helper beside Studio and zero forbidden runtimes/PDBs
$NsisText = Get-Content -LiteralPath $NsisScript -Raw
if ($NsisText -notmatch '"/oname=localdev-helper\.exe"') {
    throw "Generated installer.nsi does not stage localdev-helper.exe beside localdev-studio.exe"
}
if ($NsisText -notmatch 'INSTALLWEBVIEW2MODE\s+"downloadBootstrapper"') {
    throw "Generated installer.nsi missing downloadBootstrapper WebView2 configuration"
}
$ForbiddenPatterns = @('httpd\.exe', '\.pdb"')
foreach ($pat in $ForbiddenPatterns) {
    if ($NsisText -match "(?i)$pat") {
        throw "Forbidden runtime or debug artifact pattern '$pat' matched inside installer.nsi"
    }
}
$BundledDir = Join-Path $RepoRoot "src-tauri\bundled-runtimes"
$BundleManifest = Join-Path $BundledDir "bundle-manifest.json"
if (-not (Test-Path -LiteralPath $BundleManifest -PathType Leaf)) {
    throw "Missing bundled runtime manifest: $BundleManifest"
}
$ManifestJson = Get-Content -LiteralPath $BundleManifest -Raw | ConvertFrom-Json
$ExpectedKinds = @("ca_bundle", "php", "composer", "nginx", "mysql", "phpmyadmin")
$ActualKinds = @($ManifestJson.items | ForEach-Object { $_.kind })
foreach ($k in $ExpectedKinds) {
    if ($ActualKinds -notcontains $k) {
        throw "Bundled runtime manifest missing expected runtime kind '$k' (found: $($ActualKinds -join ', '))"
    }
}
if ($ManifestJson.items.Count -ne $ExpectedKinds.Count) {
    throw "Expected $($ExpectedKinds.Count) bundled runtimes in bundle-manifest.json, found $($ManifestJson.items.Count)"
}
foreach ($entry in $ManifestJson.items) {
    $fp = Join-Path $BundledDir $entry.filename
    if (-not (Test-Path -LiteralPath $fp -PathType Leaf)) {
        throw "Missing bundled runtime file: $fp"
    }
    $actual = (Get-FileHash -Algorithm SHA256 -LiteralPath $fp).Hash.ToLowerInvariant()
    if ($actual -ne $entry.sha256.ToLowerInvariant()) {
        throw "Bundled runtime SHA-256 mismatch for $($entry.filename): expected $($entry.sha256), got $actual"
    }
}
Write-Host "[verify-release] Bundled runtimes verified (all 6: ca_bundle + php + composer + nginx + mysql + phpmyadmin SHA-256 OK)."
$UnexpectedSidecars = @(Get-ChildItem -LiteralPath (Join-Path $RepoRoot "src-tauri\binaries") -File |
    Where-Object { $_.Name -ne "localdev-helper-x86_64-pc-windows-msvc.exe" })
if ($UnexpectedSidecars.Count -gt 0) {
    throw "Unexpected file(s) in src-tauri/binaries/: $($UnexpectedSidecars.Name -join ', ')"
}
Write-Host "[verify-release] NSIS bundle boundary check OK (no Apache Lounge/PDBs)."

# 8. Collect checksums, Authenticode status, and emit SHA256SUMS.txt + release-metadata.json
$GitSha = (& git -C $RepoRoot rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0) { $GitSha = "unknown" }

$Artifacts = @(
    @{ role = "installer"; path = $InstallerPath },
    @{ role = "studio";    path = $StudioExe },
    @{ role = "helper";    path = $HelperExe }
)

$SumLines = @()
$MetaArtifacts = @()
$AllSigned = $true
foreach ($a in $Artifacts) {
    $item = Get-Item -LiteralPath $a.path
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $a.path).Hash.ToLowerInvariant()
    $sig = [string](Get-AuthenticodeSignature -LiteralPath $a.path).Status
    if ($sig -ne "Valid") { $AllSigned = $false }
    $SumLines += "$hash  $($item.Name)"
    $MetaArtifacts += [ordered]@{
        role                 = $a.role
        name                 = $item.Name
        size_bytes           = $item.Length
        sha256               = $hash
        authenticode_status  = $sig
    }
}

$SumsPath = Join-Path $OutputDir "SHA256SUMS.txt"
[System.IO.File]::WriteAllLines($SumsPath, $SumLines, [System.Text.UTF8Encoding]::new($false))

$Metadata = [ordered]@{
    product                  = $ProductName
    version                  = $Version
    bundle_identifier        = [string]$TauriConf.identifier
    target                   = "x86_64-pc-windows-msvc"
    installer_format         = "nsis-currentUser"
    webview2_mode            = [string]$TauriConf.bundle.windows.webviewInstallMode.type
    git_commit               = $GitSha
    generated_at_utc         = (Get-Date).ToUniversalTime().ToString("o")
    all_artifacts_signed     = $AllSigned
    production_release_ready = $false
    artifacts                = $MetaArtifacts
}
$MetaPath = Join-Path $OutputDir "release-metadata.json"
$Metadata | ConvertTo-Json -Depth 5 | Set-Content -LiteralPath $MetaPath -Encoding UTF8

Write-Host "[verify-release] Wrote $SumsPath"
Write-Host "[verify-release] Wrote $MetaPath"
Write-Host "[verify-release] ALL CHECKS PASSED (signed=$AllSigned, production_release_ready=false)"
