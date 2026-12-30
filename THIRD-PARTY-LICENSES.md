# Third-Party Licenses & Redistribution Notice

**LocalDev Studio** itself is licensed under the **MIT License** (see [LICENSE](./LICENSE)).

> **Important:** The MIT License applies **only** to LocalDev Studio's own source code and documentation. It does **not** grant redistribution rights for third-party runtimes, installers, or libraries. Every third-party component remains governed strictly by its own upstream license and distribution terms.

---

## 1. Managed Developer Runtimes

LocalDev Studio bundles **only permissive-licensed core runtimes** (`PHP 8.4.29 NTS x64`, `Composer 2.11.4`, and `Mozilla cacert.pem`) via `scripts/prepare-runtimes.ps1` (gitignored; SHA-256 verified at build time and first launch) so new users can create Laravel projects immediately without manual downloads. **MySQL 8.4 LTS (GPLv2)** and **Apache 2.4 + `mod_fcgid`** are **not** bundled and use guided official download & import (see [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md)).

| Component | Bundled? | Upstream Source | License | Key Terms & Restrictions |
| :--- | :---: | :--- | :--- | :--- |
| **PHP for Windows (8.4.29 NTS x64)** | **Yes** *(staged archive)* | `windows.php.net` (The PHP Group) | PHP License v3.01 | Redistributable with copyright/license notices retained. Respect "PHP" trademark rules; do not imply endorsement. |
| **Composer (2.11.4)** | **Yes** *(staged PHAR)* | `getcomposer.org` | MIT License | Permissive with copyright & MIT notice. SHA-256 verified from `getcomposer.org`. |
| **Mozilla CA Bundle (`cacert.pem`)** | **Yes** *(staged PEM)* | `https://curl.se/ca/cacert-2026-12-03.pem` | MPL-2.0 | Attribution and immutable dated upstream URL retained; SHA-256 `e356a5219f234da64b8589947e3a6f1ed9fc0906358c8d354d804bf3c0ff2f12`. |
| **MySQL Community Server (8.4 LTS)** | **No** | `dev.mysql.com/downloads/mysql/` (Oracle) | **GPLv2** (dual-licensed with Oracle Commercial) | Strong copyleft for binary redistribution. Oracle's FOSS Exception covers client connectors, **not** server binaries. Do **not** bundle in non-GPL packages. |
| **Apache HTTP Server (Windows) & `mod_fcgid`** | **No** | Apache Lounge (`apachelounge.com`); source by Apache Software Foundation | Apache License 2.0 | Permissive under Apache 2.0. Respect Apache Lounge's policy against automated bulk scraping and hotlinking. |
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
