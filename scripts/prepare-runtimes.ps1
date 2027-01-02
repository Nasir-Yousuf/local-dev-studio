# Stages verified standalone runtimes (PHP NTS x64, Composer, cacert.pem,
# Nginx for Windows, MySQL 8.4 LTS Win64, phpMyAdmin 5.2.3) into `src-tauri/bundled-runtimes/` for Tauri NSIS bundling.
# - Nginx for Windows (BSD-2-Clause), MySQL 8.4 LTS (GPLv2), and phpMyAdmin (GPLv2) are bundled
#   as separate unmodified archives (mere aggregation, never linked into the MIT Rust binary).
# - Reuses existing verified local files (cache or already staged) so rebuilds stay fast/offline.
# - Never bundles or re-hosts Apache Lounge builds.
# - Fails closed on any SHA-256 mismatch.
[CmdletBinding()]
param()

$ErrorActionPreference = "Stop"

$RepoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$OutDir = Join-Path $RepoRoot "src-tauri\bundled-runtimes"
New-Item -ItemType Directory -Path $OutDir -Force | Out-Null

$Items = @(
    @{
        kind     = "php"
        id       = "php-8.4.29-nts"
        version  = "8.4.29"
        arch     = "x64"
        filename = "php-8.4.29-nts-Win32-vs17-x64.zip"
        url      = "https://windows.php.net/downloads/releases/php-8.4.29-nts-Win32-vs17-x64.zip"
        sha256   = "ed349675f2a8d34dd19867285465ee594e24157c4969c1fe7538366892f0eaa6"
        license  = "PHP License v3.01"
        sources  = @(
            (Join-Path $OutDir "php-8.4.29-nts-Win32-vs17-x64.zip"),
            "C:\LocalDev\cache\downloads\php-8.4.29-nts-Win32-vs17-x64.zip",
            "C:\LocalDev\cache\php-8.4.29-nts-Win32-vs17-x64.zip",
            (Join-Path $env:USERPROFILE "Downloads\php-8.4.29-nts-Win32-vs17-x64.zip")
        )
    },
    @{
        kind     = "composer"
        id       = "composer-2.11.4"
        version  = "2.11.4"
        arch     = "x64"
        filename = "composer-2.11.4.phar"
        url      = "https://getcomposer.org/download/2.11.4/composer.phar"
        sha256   = "564e8ef1c09f08d3e3244b652e61379ee5153a8ea014debce0490ac9f81ec8de"
        license  = "MIT License"
        sources  = @(
            (Join-Path $OutDir "composer-2.11.4.phar"),
            "C:\LocalDev\cache\downloads\composer-2.11.4.phar",
            "C:\LocalDev\cache\downloads\composer.phar",
            (Join-Path $env:USERPROFILE "Downloads\composer.phar")
        )
    },
    @{
        kind     = "ca_bundle"
        id       = "cacert-bundled"
        version  = "2026-12-03"
        arch     = "x64"
        filename = "cacert.pem"
        # Pinned to the immutable dated bundle matching the SHA-256 below (never use rolling cacert.pem).
        url      = "https://curl.se/ca/cacert-2026-12-03.pem"
        sha256   = "e356a5219f234da64b8589947e3a6f1ed9fc0906358c8d354d804bf3c0ff2f12"
        license  = "MPL-2.0"
        sources  = @(
            (Join-Path $OutDir "cacert.pem"),
            "C:\LocalDev\runtimes\ca\cacert.pem",
            "C:\LocalDev\cache\downloads\cacert.pem",
            (Join-Path $env:USERPROFILE "Downloads\cacert.pem")
        )
    },
    @{
        kind     = "nginx"
        id       = "nginx-1.30.9"
        version  = "1.30.9"
        arch     = "x64"
        filename = "nginx-1.30.9.zip"
        url      = "https://nginx.org/download/nginx-1.30.9.zip"
        sha256   = "db2abd0f1a9fcee92a07ecaeb929a721fe40efe1171ea8cecb3317297791559a"
        license  = "BSD-2-Clause"
        sources  = @(
            (Join-Path $OutDir "nginx-1.30.9.zip"),
            "C:\LocalDev\cache\downloads\nginx-1.30.9.zip",
            "C:\LocalDev\cache\nginx-1.30.9.zip",
            (Join-Path $env:USERPROFILE "Downloads\nginx-1.30.9.zip")
        )
    },
    @{
        kind     = "mysql"
        id       = "mysql-8.4.13.1"
        version  = "8.4.13.1"
        arch     = "x64"
        filename = "mysql-8.4.13.1-winx64.zip"
        url      = "https://cdn.mysql.com/Downloads/MySQL-8.4/mysql-8.4.13.1-winx64.zip"
        sha256   = "b96b13299bd0e74deaf543ae77d7aea5dac57bfae24ae30902d8899912a43382"
        license  = "GPLv2"
        sources  = @(
            (Join-Path $OutDir "mysql-8.4.13.1-winx64.zip"),
            "C:\LocalDev\cache\downloads\mysql-8.4.13.1-winx64.zip",
            "C:\LocalDev\cache\mysql-8.4.13.1-winx64.zip",
            (Join-Path $env:USERPROFILE "Downloads\mysql-8.4.13.1-winx64.zip")
        )
    },
    @{
        kind     = "phpmyadmin"
        id       = "phpmyadmin-5.2.3"
        version  = "5.2.3"
        arch     = "all"
        filename = "phpMyAdmin-5.2.3-all-languages.zip"
        url      = "https://files.phpmyadmin.net/phpMyAdmin/5.2.3/phpMyAdmin-5.2.3-all-languages.zip"
        sha256   = "2d2e13c735366d318425c78e4ee2cc8fc648d77faba3ddea2cd516e43885733f"
        license  = "GPLv2"
        sources  = @(
            (Join-Path $OutDir "phpMyAdmin-5.2.3-all-languages.zip"),
            "C:\LocalDev\cache\downloads\phpMyAdmin-5.2.3-all-languages.zip",
            "C:\LocalDev\cache\phpMyAdmin-5.2.3-all-languages.zip",
            (Join-Path $env:USERPROFILE "Downloads\phpMyAdmin-5.2.3-all-languages.zip")
        )
    }
)

function Get-LowerSha256([string]$Path) {
    return (Get-FileHash -Algorithm SHA256 -LiteralPath $Path).Hash.ToLowerInvariant()
}

function Ensure-VerifiedItem($Item) {
    $Dest = Join-Path $OutDir $Item.filename
    $Expected = $Item.sha256.ToLowerInvariant()

    if ((Test-Path -LiteralPath $Dest -PathType Leaf) -and ((Get-LowerSha256 $Dest) -eq $Expected)) {
        Write-Host "[prepare-runtimes] Cached OK: $($Item.filename)"
        return
    }

    foreach ($Src in $Item.sources) {
        if ($Src -eq $Dest) { continue }
        if ((Test-Path -LiteralPath $Src -PathType Leaf) -and ((Get-LowerSha256 $Src) -eq $Expected)) {
            Copy-Item -LiteralPath $Src -Destination $Dest -Force
            Write-Host "[prepare-runtimes] Reused verified local copy: $Src -> $($Item.filename)"
            return
        }
    }

    Write-Host "[prepare-runtimes] Downloading $($Item.filename) from $($Item.url)..."
    $Tmp = "$Dest.part"
    $Ok = $false
    for ($Attempt = 1; $Attempt -le 3; $Attempt++) {
        try {
            if (Test-Path -LiteralPath $Tmp) { Remove-Item -LiteralPath $Tmp -Force }
            Invoke-WebRequest -Uri $Item.url -OutFile $Tmp -UseBasicParsing -TimeoutSec 600
            $Actual = Get-LowerSha256 $Tmp
            if ($Actual -ne $Expected) {
                Remove-Item -LiteralPath $Tmp -Force -ErrorAction SilentlyContinue
                throw "SHA-256 mismatch for $($Item.filename): expected $Expected, got $Actual"
            }
            Move-Item -LiteralPath $Tmp -Destination $Dest -Force
            Write-Host "[prepare-runtimes] Downloaded & verified OK: $($Item.filename)"
            $Ok = $true
            break
        }
        catch {
            if (Test-Path -LiteralPath $Tmp) { Remove-Item -LiteralPath $Tmp -Force -ErrorAction SilentlyContinue }
            Write-Warning "[prepare-runtimes] Attempt $Attempt failed for $($Item.filename): $_"
            if ($Attempt -lt 3) { Start-Sleep -Seconds ($Attempt * 2) }
        }
    }
    if (-not $Ok) {
        throw "Failed to stage verified $($Item.filename) after 3 attempts."
    }
}

$ManifestEntries = @()
foreach ($Item in $Items) {
    Ensure-VerifiedItem $Item
    $ManifestEntries += [ordered]@{
        kind     = $Item.kind
        id       = $Item.id
        version  = $Item.version
        arch     = $Item.arch
        filename = $Item.filename
        sha256   = $Item.sha256
        license  = $Item.license
        url      = $Item.url
    }
}

$Manifest = [ordered]@{
    schema = 1
    items  = $ManifestEntries
}
$ManifestPath = Join-Path $OutDir "bundle-manifest.json"
[System.IO.File]::WriteAllText($ManifestPath, ($Manifest | ConvertTo-Json -Depth 4), [System.Text.UTF8Encoding]::new($false))
Write-Host "[prepare-runtimes] Wrote $ManifestPath"
