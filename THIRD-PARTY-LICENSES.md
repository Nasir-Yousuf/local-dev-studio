# Third-Party Licenses & Redistribution Notice

**LocalDev Studio** itself is licensed under the **MIT License** (see [LICENSE](./LICENSE)).

> **Important:** The MIT License applies **only** to LocalDev Studio's own source code and documentation. It does **not** grant redistribution rights for third-party runtimes, installers, or libraries. Every third-party component remains governed strictly by its own upstream license and distribution terms.

---

## 1. Managed Developer Runtimes (Not Bundled in v1.0)

LocalDev Studio v1.0 does **not** bundle, mirror, or redistribute third-party runtime binaries. Users install them via the **guided official download & import workflow** (see [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md)).

| Component | Upstream Source | License | Key Terms & Restrictions |
| :--- | :--- | :--- | :--- |
| **PHP for Windows** | `windows.php.net` (The PHP Group) | PHP License v3.01 | Redistributable with copyright/license notices retained. Respect "PHP" trademark rules; do not imply endorsement. |
| **MySQL Community Server** | `dev.mysql.com/downloads/mysql/` (Oracle) | **GPLv2** (dual-licensed with Oracle Commercial) | Strong copyleft for binary redistribution. Oracle's FOSS Exception covers client connectors, **not** server binaries. Do **not** bundle in non-GPL packages. Avoid automated CDN scraping/hotlinking. |
| **Apache HTTP Server (Windows) & `mod_fcgid`** | Apache Lounge (`apachelounge.com`); source by Apache Software Foundation | Apache License 2.0 | Permissive under Apache 2.0 (include `LICENSE`, `NOTICE`, attribution, modification notes). Respect Apache Lounge's policy against automated bulk scraping and hotlinking. |
| **Composer** | `getcomposer.org` | MIT License | Permissive with copyright & MIT notice. Verify installer SHA-384 and `composer.phar.sig`. |
| **Laravel Framework** | Packagist (`laravel/framework`) | MIT License | Installed directly into user projects via Composer. |
| **Microsoft Visual C++ Redistributable (x64)** | Microsoft official downloads | Microsoft Software License Terms | Users install from Microsoft directly when missing; never silently installed or bundled by LocalDev Studio. |
| **Microsoft Visual Studio C++ Build Tools** *(developer/contributor build prerequisite only)* | `visualstudio.microsoft.com/downloads/` | Microsoft Software License Terms | Required only to compile LocalDev Studio from source with MSVC; never silently installed or bundled. |
| **Mozilla CA Bundle (`cacert.pem`)** *(planned Phase 3)* | `curl.se/docs/caextract.html` | MPL-2.0 | Maintain attribution and upstream URL; check terms before bundling vs downloading. |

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
