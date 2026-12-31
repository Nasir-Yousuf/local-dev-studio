# LocalDev Studio — Runtime Distributions & Licensing Research

**Document Status:** Draft v1.0 (Research Verified as of **2026-12-28**)  
**Policy:** No binaries have been downloaded yet. No invented/guessed download URLs are listed below — only verified official domains, endpoints, and licensing terms.

---

## 1. Executive Summary (Guided Installation Workflow — v1.0)

Per **OQ-2**, v1.0 uses a **guided official installation workflow** with **no automated scraping or unauthorized hotlinking**:
1. Open the official upstream download page.
2. User downloads the required runtime archive directly.
3. LocalDev Studio detects or lets the user select the downloaded ZIP.
4. Import and extract it safely into staging.
5. Verify checksums or cryptographic signatures where available.
6. Validate the installation (`-v`, `-m`, VC++ runtime, etc.) before marking it ready.

| Runtime | Official Source | License | Redistribution Verdict | Recommended Integration |
| :--- | :--- | :--- | :--- | :--- |
| **PHP for Windows** | `windows.php.net` (official PHP Group) | PHP License v3.01 (OSI-approved) | Permissive redistribution allowed with attribution/license notices | **Download-on-demand** via official `releases.json` + SHA-256 verification; **NTS x64** builds |
| **MySQL Community Server** | `dev.mysql.com/downloads/mysql/8.4.html` / `cdn.mysql.com` (Oracle) | **GPLv2** (dual-licensed with Oracle Commercial) | Mere aggregation only — **never link** into the MIT Rust binary; supply GPLv2 text & GPLv2 §3 source offer for public redistribution | **Bundled standalone Win64 ZIP** (SHA-256 verified via `scripts/prepare-runtimes.ps1`, unpacked into `<DataRoot>\runtimes\mysql\`) |
| **phpMyAdmin** | `https://www.phpmyadmin.net/downloads/` / `files.phpmyadmin.net` | **GPLv2** | Mere aggregation only — standalone PHP scripts served locally on `127.0.0.1` | **Bundled standalone ZIP** (SHA-256 verified via `scripts/prepare-runtimes.ps1`, unpacked into `<DataRoot>\tools\phpmyadmin\`) |
| **Apache HTTP Server (Windows)** | Apache Lounge (`apachelounge.com`) — ASF ships source only | Apache License 2.0 | Underlying code is Apache 2.0 permissive; **Apache Lounge discourages automated hotlinking/bulk mirroring** | Respect upstream policy: user-initiated download or ZIP import + **PGP `.asc`** verification; pair with `mod_fcgid` |
| **Composer** | `getcomposer.org` | MIT License | Permissive redistribution allowed with MIT notice | Install via official installer + **SHA-384 + OpenSSL `.sig`** verification (or bundle with notice) |
| **Laravel (Framework)** | Packagist / `laravel/framework` via Composer | MIT License | Installed per-project via Composer | `composer create-project` targeting Laravel 12 or 13 |

---

## 2. PHP for Windows

### 2.1 Official Sources & Metadata
- **Primary Download Portal:** `https://windows.php.net/`
- **Official Machine-Readable Manifest:** `https://windows.php.net/downloads/releases/releases.json`
  - Lists active releases, filenames, sizes, and **SHA-256** checksums.
  - Older/superseded builds move to the official `archives` directory under `windows.php.net/downloads/releases/`.
- **Support Lifecycle (Verified as of 2026-12-28 via `php.net/supported-versions`):**

| Branch | Active Support Until | Security Support (EOL) | Compiler Tag | Status for LocalDev Studio |
| :--- | :--- | :--- | :--- | :--- |
| **PHP 8.2** | Dec 31, 2024 | **Dec 31, 2026** | `vs16` (VS 2019) | Legacy warning (EOL in days!) |
| **PHP 8.3** | Dec 31, 2025 | Dec 31, 2027 | `vs16` (VS 2019) | Supported (security fixes only) |
| **PHP 8.4** | Dec 31, 2026 | Dec 31, 2028 | `vs17` (VS 2022) | **Recommended Default** |
| **PHP 8.5** | Dec 31, 2027 | Dec 31, 2029 | `vs17` (VS 2022) | **Supported (Active)** |
| **PHP 8.6** | Dec 31, 2028 | Dec 31, 2030 | `vs18` (VS 2026) | Latest / Preview ecosystem compat |

### 2.2 Thread Safe (TS) vs Non-Thread Safe (NTS)

| Aspect | TS (Thread Safe) | NTS (Non-Thread Safe) |
| :--- | :--- | :--- |
| Filename pattern | `php-8.x.y-Win32-vs17-x64.zip` | `php-8.x.y-nts-Win32-vs17-x64.zip` |
| Designed for | In-process multithreaded SAPI (`mod_php` on Apache `mpm_winnt`) | Single-threaded execution: **FastCGI** (`php-cgi.exe`) and **CLI** (`php.exe`) |
| Multi-PHP per VirtualHost | **No** (single global DLL per Apache instance) | **Yes** (`FcgidWrapper` + `PHPRC` per VirtualHost) |
| Performance / Overhead | ZTS lock overhead | Faster, leaner, fewer extension thread-safety bugs |
| **Decision** | Not used in v1.0 | **Selected for LocalDev Studio** |

### 2.3 Windows Prerequisites & Gotchas
- **Visual C++ Redistributable (x64):**
  - `vs16` / `vs17` require VC++ Redistributable v14 (`2015–2022` x64).
  - `vs18` (PHP 8.6 / Apache VS18) requires an updated VC++ v14.50+ runtime (`VS2026` toolset).
  - Current host already has `v14.51.36247.00` (covers VS16, VS17, and VS18!).
  - Doctor check must detect `HKLM\SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64` (`Major`, `Minor`, `Bld`) and link users to Microsoft's official redistributable page if missing/outdated.
- **CA Certificate Bundle (`cacert.pem`):**
  - Official Windows PHP ZIPs do **not** include a CA bundle.
  - Without `curl.cainfo` and `openssl.cafile`, **Composer and Laravel HTTP client fail with SSL certificate errors**.
  - LocalDev Studio must provision a verified Mozilla CA bundle into `<DataRoot>\runtimes\ca\cacert.pem` and configure both directives in managed `php.ini` files.
- **Licensing:** PHP License v3.01 permits free use and redistribution provided copyright/license notices are retained and "PHP" trademark restrictions are respected (do not imply endorsement or name derivatives "PHP").

---

## 3. MySQL Community Server

### 3.1 Official Source & Formats
- **Official Download Page:** `https://dev.mysql.com/downloads/mysql/`
- **Format:** **Windows (x86, 64-bit), ZIP Archive** (`mysql-<version>-winx64.zip`). Do **not** use the MSI installer (it modifies global registry, services, and `Program Files`).
- **Support Lifecycle (Verified as of 2026-12-28):**

| Branch | Track | GA Date | Premier Support Ends | Extended Support Ends (EOL) | Status for LocalDev Studio |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **MySQL 8.0** | Legacy | Apr 2018 | Apr 2023 | **Apr 2026 (Community EOL)** | **Do not offer** (warn if imported) |
| **MySQL 8.4** | **LTS** | Apr 30, 2024 | Apr 2029 | Apr 2032 | **Recommended Default** |
| **MySQL 9.7** | **LTS** | Apr 21, 2026 | Apr 2031 | Apr 2034 | **Optional Newer LTS** |
| Innovation (`YY.M`) | Innovation | Quarterly | Until next release | N/A | Excluded from default catalog |

- **Stepping-Stone Upgrade Rule:** Oracle prohibits skipping LTS generations (e.g., `8.0 → 8.4 → 9.7`, never `8.0 → 9.7`).

### 3.2 Verification & Security
- Oracle's download page publishes **MD5 checksums** AND **detached GnuPG signatures (`.asc`)**.
- **MD5 alone is NOT acceptable** for authenticity verification (collision-broken).
- LocalDev Studio must verify the **GPG signature (`.asc`)** against Oracle's official `MySQL Release Engineering <mysql-build@oss.oracle.com>` public key (check exact current key fingerprint in the [MySQL 8.4 Reference Manual — Checking Signature](https://dev.mysql.com/doc/refman/8.4/en/checking-signature.html); note newer releases use key ID `B7B3B788A8D3785C`, older 8.0 used `3A79BD29`).

### 3.3 Licensing & Redistribution Reality (Critical!)
- **License:** **GNU General Public License v2 (GPLv2)**, dual-licensed with Oracle's Commercial License.
- **FOSS Exception Misconception:** Oracle's FOSS License Exception applies to **client libraries / connectors**, *not* to bundling **MySQL Community Server binaries** inside a closed-source/proprietary desktop installer.
- **Oracle Infrastructure Policy:** Oracle discourages automated scraping or public hotlinking to `dev.mysql.com/get/Downloads/...` or `cdn.mysql.com/...` from third-party installers.
- **Implications for LocalDev Studio:**
  1. **Never bundle `mysqld.exe`** inside a proprietary installer.
  2. Provide a clean **official-source flow**: either user-initiated download following Oracle's terms OR guided "Open official download page + detect/import downloaded ZIP + verify GPG signature" (finalize exact UX under [OQ-2](./TECHNICAL-DECISIONS.md#open-questions--unresolved-decisions)).
  3. **Alternative worth noting:** If the team ever asks about MariaDB vs MySQL in the future, MySQL remains strictly requested here — do not substitute without approval.

### 3.4 Windows Dependencies
- Requires Microsoft Visual C++ Redistributable (x64, matching compiler toolchain — v14.x).
- Supports `--enable-named-pipe` and loopback TCP (`127.0.0.1`).
- Supports `mysqld.exe --defaults-file=<my.ini> --validate-config` for preflight validation.

---

## 4. Apache HTTP Server for Windows (`httpd` + `mod_fcgid`)

### 4.1 Official Source Reality
- The **Apache Software Foundation (ASF)** publishes source code only and **does not publish official precompiled Windows binaries**.
- The standard, ASF-referenced community Windows binary provider is **Apache Lounge** (`https://www.apachelounge.com/download/`).
- Key packages:
  - Apache 2.4 Win64 ZIP (`httpd-2.4.x-...-Win64-VS17.zip` or `VS18.zip`)
  - Matching `mod_fcgid` module ZIP (`mod_fcgid-2.3.x-win64-VS17.zip` or `VS18.zip`)
  - Note: Observe existing host Laragon already runs `httpd-2.4.71-261112-Win64-VS18`.

### 4.2 PHP Integration Strategy Comparison

| Approach | PHP Build | Concurrent Multi-PHP | Process Lifecycle | Recommendation |
| :--- | :--- | :--- | :--- | :--- |
| `mod_php` (`php8apache2_4.dll`) | TS | **No** | In-process inside `httpd.exe` | **Rejected** |
| **`mod_fcgid` + `php-cgi.exe`** | **NTS** | **Yes (per VirtualHost)** | Managed by Apache over Windows Named Pipes | **Selected (v1.0)** |
| `mod_proxy_fcgi` + external spawner | NTS | Yes | Managed externally by Rust daemon | Deferred fallback |

- **Critical `mod_fcgid` Requirements on Windows:**
  - Compiler toolset matching: match `mod_fcgid` VS tag (`VS17` or `VS18`) to `httpd` VS tag to avoid ABI mismatches.
  - Set `FcgidMaxRequestsPerProcess <= PHP_FCGI_MAX_REQUESTS` (e.g., both `1000`).
  - Set explicit `FcgidInitialEnv PHPRC "C:/LocalDev/config/php/<version-id>"` per VirtualHost.
  - Include `Options +ExecCGI` inside the `<Directory>` block.
  - Prefer **stop + start** over `-k restart` graceful reload when changing VirtualHosts/PHP versions, due to known `mpm_winnt` + `mod_fcgid` named-pipe deadlock edge cases on Windows.

### 4.3 Verification, Licensing & Redistribution
- **License:** **Apache License 2.0** (both `httpd` and `mod_fcgid`). Redistribution is allowed under Apache 2.0 provided `LICENSE`, `NOTICE`, attribution, and modification statements are preserved.
- **Apache Lounge Distribution Policy:** Volunteer/donation-supported community builds. Free for personal/commercial use, **no automated bulk scraping or direct hotlinking** encouraged.
  - Therefore, LocalDev Studio should **not** scrape or hotlink `apachelounge.com` aggressively. Recommended flow: user-initiated download via official page + ZIP import, OR direct verified download only if explicit written permission/compliance is established (track under [OQ-2](./TECHNICAL-DECISIONS.md#open-questions--unresolved-decisions)).
- **Verification:** Apache Lounge provides **PGP detached signatures (`.asc`)** (verify signer key fingerprint directly on `apachelounge.com` before pinning — previously `Steffen Land (Apache Lounge) <info@apachelounge.com>`). Always verify PGP signature or SHA-256 against trusted release notes.

---

## 5. Composer

- **Official Source:** `https://getcomposer.org/download/` and installer `https://getcomposer.org/installer`.
- **License:** **MIT License** (permissive redistribution allowed with copyright/MIT notice).
- **Official Verification Flow:**
  1. Download `composer-setup.php` over HTTPS.
  2. Verify its **SHA-384 hash** against the official published hash (`https://composer.github.io/pubkeys.html` / `getcomposer.org/download/` — **never hardcode a stale hash**; fetch dynamically or update via signed LocalDev catalog!).
  3. Run `<managed_php.exe> composer-setup.php --install-dir=<DataRoot>\runtimes\composer --filename=composer.phar` — the official installer automatically downloads `composer.phar.sig` and verifies the PHAR using PHP's OpenSSL extension against Composer's public keys!
  4. Delete `composer-setup.php` immediately after completion.
- **Version Isolation:** Always execute `<selected_php.exe> <DataRoot>\runtimes\composer\composer.phar <args>`. Never rely on a global `composer.bat` pointing to `c:\xampp\php\php.exe`.
- **No Silent Self-Update:** Only run `composer self-update` when the user clicks Update.

---

## 6. Laravel Requirements (12 & 13)

| Requirement | Laravel 12 | Laravel 13 |
| :--- | :--- | :--- |
| Minimum PHP | **PHP 8.2** (8.2–8.5 supported) | **PHP 8.3** (8.3–8.5 supported) |
| Key Deps | Carbon `^3.0`, PHPUnit `^11.0`, Pest `^3.0` | PHPUnit `^12.0`, Pest `^4.0` |
| Mandatory Extensions | `bcmath`, `ctype`, `curl`, `dom`, `fileinfo`, `json` (core in 8.x), `mbstring`, `openssl`, `pcre`, `pdo`, `tokenizer`, `xml` | Same core matrix |
| Strongly Recommended (Windows/DB/Composer) | `pdo_mysql`, `zip`, `gd`, `intl`, `sqlite3`, `pdo_sqlite`, `exif` | Same |

### Windows-Specific Laravel Caveats
1. **`php artisan serve` concurrency:** `PHP_CLI_SERVER_WORKERS` requires POSIX `fork()` and **does not work on Windows**. The built-in server is single-threaded on Windows — Apache + `mod_fcgid` (`http://<project>.test`) handles concurrent asset/API requests much better!
2. **Symlinks (`php artisan storage:link`):** Creating NTFS symlinks may require **Windows Developer Mode** enabled or elevated privileges (junctions work without admin for directories, though Laravel's `storage:link` uses directory symlinks/junctions depending on PHP version). Surface a clear remediation hint if `storage:link` fails with privilege error.
3. **File permissions / `vendor/` speed:** Windows Defender real-time scanning slows Composer heavily; provide an optional user guide.
4. **Long paths:** Enable Windows Long Paths guidance if a nested `vendor/` path approaches 260 characters.
5. **Out-of-scope reminder:** Laravel starter kits that run `npm install` / `vite` require Node.js installed separately by the developer. LocalDev Studio does **not** install or manage Node.js in v1.0.

---

## 7. Verification Strategy Summary

```mermaid
flowchart LR
    Src["User-Initiated Download or Local ZIP"] --> Stage["cache/staging/uuid"]
    Stage --> TLS["HTTPS (rustls + native roots)"]
    TLS --> Check{"Upstream Verification"}
    Check -->|PHP| SHA["SHA-256 vs releases.json"]
    Check -->|MySQL| GPG1["GPG .asc (Oracle Key) — NOT MD5 alone"]
    Check -->|Apache/fcgid| GPG2["PGP .asc (Apache Lounge Key)"]
    Check -->|Composer| SIG["SHA-384 + OpenSSL .sig"]
    SHA --> Zip["Safe Zip Extract (No Zip Slip / Limit Size)"]
    GPG1 --> Zip
    GPG2 --> Zip
    SIG --> Smoke["Smoke Test (-v / -m / VC++ Check)"]
    Zip --> Smoke
    Smoke --> Promote["Atomic Move -> runtimes/kind/version"]
```

If **any** check fails, delete staging artifacts immediately, log the failure reason, and leave existing installed runtimes untouched.
