# Third-Party Licenses & Redistribution Notice

**LocalDev Studio** itself is licensed under the **MIT License** (see [LICENSE](./LICENSE)).

> **Important:** The MIT License applies **only** to LocalDev Studio's own source code and documentation. It does **not** grant redistribution rights for third-party runtimes, installers, or libraries. Every third-party component remains governed strictly by its own upstream license and distribution terms.

---

## 1. Managed Developer Runtimes

LocalDev Studio pre-bundles **standalone unmodified archives** via `scripts/prepare-runtimes.ps1` (gitignored; SHA-256 verified at build time and first launch) so new users can install once and start building Laravel apps with MySQL and phpMyAdmin immediately:

- **PHP 8.4.29 (NTS x64)** (PHP License v3.01), **Composer 2.11.4** (MIT), and **Mozilla `cacert-2026-12-03.pem`** (MPL-2.0)
- **Nginx for Windows 1.30.9** (BSD-2-Clause), **MySQL 8.4 LTS Community Server** (GPLv2), and **phpMyAdmin 5.2.3** (GPLv2), distributed strictly as **separate standalone archives/scripts (mere aggregation)** — never linked into, compiled into, or modified by LocalDev Studio's MIT-licensed Rust binary.

**Apache HTTP Server 2.4 + `mod_fcgid` (Apache Lounge)** is **not** bundled and uses guided official download & import (see [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md)).

> **GPLv2 Redistribution Note:** For public redistribution of installers that aggregate GPLv2 MySQL 8.4 LTS and phpMyAdmin archives, distributors must comply with GPLv2 §3 (provide corresponding upstream source code or a written offer alongside the binary) and preserve the full upstream `LICENSE` / GPLv2 text (`https://www.gnu.org/licenses/old-licenses/gpl-2.0.html`).

| Component | Bundled? | Upstream Source | License | Key Terms & Restrictions |
| :--- | :---: | :--- | :--- | :--- |
| **PHP for Windows (8.4.29 NTS x64)** | **Yes** *(staged ZIP)* | `https://windows.php.net/downloads/releases/php-8.4.29-nts-Win32-vs17-x64.zip` (The PHP Group) | PHP License v3.01 | Redistributable with copyright/license notices retained. Respect "PHP" trademark rules; do not imply endorsement. |
| **Composer (2.11.4)** | **Yes** *(staged PHAR)* | `https://getcomposer.org/download/2.11.4/composer.phar` | MIT License | Permissive with copyright & MIT notice. SHA-256 verified from `getcomposer.org`. |
| **Mozilla CA Bundle (`cacert.pem`)** | **Yes** *(staged PEM)* | `https://curl.se/ca/cacert-2026-12-03.pem` | MPL-2.0 | Attribution and immutable dated upstream URL retained; SHA-256 `e356a5219f234da64b8589947e3a6f1ed9fc0906358c8d354d804bf3c0ff2f12`. |
| **Nginx for Windows (1.30.9)** | **Yes** *(standalone ZIP — mere aggregation)* | `https://nginx.org/download/nginx-1.30.9.zip` (nginx.org) | BSD-2-Clause | Permissive 2-clause BSD license; unmodified standalone archive unpacked at runtime. SHA-256 `db2abd0f1a9fcee92a07ecaeb929a721fe40efe1171ea8cecb3317297791559a`. |
| **MySQL Community Server (8.4 LTS)** | **Yes** *(standalone ZIP — mere aggregation)* | `https://dev.mysql.com/downloads/mysql/8.4.html` / `cdn.mysql.com` (Oracle) | **GPLv2** (`gnu.org/licenses/old-licenses/gpl-2.0.html`) | Separate unmodified executable archive unpacked at runtime; not linked into MIT Rust binary. Retain GPLv2 text, notices, and corresponding source access per GPLv2 §3. |
| **phpMyAdmin (5.2.3)** | **Yes** *(standalone ZIP — mere aggregation)* | `https://www.phpmyadmin.net/downloads/` / `https://files.phpmyadmin.net/phpMyAdmin/5.2.3/phpMyAdmin-5.2.3-all-languages.zip` | **GPLv2** (`gnu.org/licenses/old-licenses/gpl-2.0.html`) | Separate unmodified PHP script archive served locally on `127.0.0.1` only. Retain GPLv2 text, notices, and corresponding source access. |
| **Apache HTTP Server (Windows) & `mod_fcgid`** | **No** | Apache Lounge (`apachelounge.com`); source by Apache Software Foundation | Apache License 2.0 | Permissive under Apache 2.0. Respect Apache Lounge's policy against redistribution, automated bulk scraping, and hotlinking. |
| **Laravel Framework** | **No** | Packagist (`laravel/framework`) | MIT License | Installed directly into user projects via Composer. |
| **Microsoft Visual C++ Redistributable (x64)** | **No** | Microsoft official downloads | Microsoft Software License Terms | Users install from Microsoft directly when missing; never silently installed or bundled by LocalDev Studio. |
| **Microsoft Visual Studio C++ Build Tools** *(developer/contributor build prerequisite only)* | **No** | `visualstudio.microsoft.com/downloads/` | Microsoft Software License Terms | Required only to compile LocalDev Studio from source with MSVC; never silently installed or bundled. |

---

## 2. Application Build Dependencies (Rust & npm)

When distributing compiled builds of LocalDev Studio, generate and ship a complete license inventory of compiled Rust and frontend crates (e.g., via `cargo about` / `cargo deny` and npm license check) in Phase 7 before public release.

Key direct dependencies are licensed permissively under:
- **Tauri 2, Tokio, Serde, Reqwest, Tracing, `thiserror`, `windows-sys`, `sha2`, `zip`, `uuid`, `chrono`, `rusqlite`:** MIT / Apache-2.0 (SQLite itself is Public Domain).
- **React, TypeScript, Vite, Tailwind CSS, Lucide Icons:** MIT / Apache-2.0.

---

## 3. Compliance Rules for Contributors

1. Do **not** commit PHP, MySQL, Apache, Composer, or Microsoft installer binaries to this repository.
2. Do **not** add automated scraping or unauthorized hotlinking against upstream binary hosts.
3. Keep `LICENSE` and `THIRD-PARTY-LICENSES.md` accurate whenever dependencies or runtime sources change.
4. Before releasing signed installers (Phase 7), run automated license checks (`cargo deny check licenses`).
