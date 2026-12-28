# LocalDev Studio

**A lightweight, reliable, data-safe Windows desktop environment for PHP and Laravel developers.**

- **Current Phase:** **Phase 1 — Core Foundation & Safety Skeleton (Core, Win32, UI, Icons & npm Audit Verified; Native MSVC Launch Blocked on VS Build Tools)**
- **Latest Report:** [PHASE-1-VERIFICATION.md](./PHASE-1-VERIFICATION.md)
- **License:** MIT ([LICENSE](./LICENSE)); third-party runtime licenses listed separately in [THIRD-PARTY-LICENSES.md](./THIRD-PARTY-LICENSES.md).

---

## Overview

**LocalDev Studio** is a production-focused alternative to Laragon built with **Rust (Edition 2024)**, **Tauri 2**, **React**, **TypeScript**, **Vite**, **Tailwind CSS**, **Tokio**, **Serde**, **SQLite**, **Reqwest**, and **tracing**.

### Initial Scope (v1.x)
- **In Scope:** PHP (multi-version NTS), MySQL Community Server (8.4 LTS default / 9.7 LTS optional), Apache 2.4 (`mod_fcgid`), Composer, Laravel 12/13 projects, local `.test` domains, logs & diagnostics.
- **Out of Scope:** Python, Node.js, MongoDB, PostgreSQL, Redis, Nginx/Caddy, Docker/WSL2, and unrelated runtimes.

---

## Host Environment Snapshot (2026-12-28)

Key observations from inspecting this workstation before planning:
- **OS:** Windows 11 Pro 64-bit (Build 26300)
- **Rust:** `1.100.0` (`stable-x86_64-pc-windows-gnu` is currently active; **must switch to `stable-x86_64-pc-windows-msvc` and verify VS Build Tools before Phase 1** — see [ADR-001](./TECHNICAL-DECISIONS.md#adr-001))
- **Node / npm / Git:** `v24.21.0` / `11.19.0` / `2.55.0`
- **WebView2 & VC++ Redist:** `159.0.4402.78` and `v14.51.36247.00` (covers VS16, VS17, and VS18 runtimes)
- **Active Local Services Detected:**
  - Port `80`: Laragon Apache (`httpd-2.4.71-261112-Win64-VS18`)
  - Port `3306`: Laragon MySQL (`mysql-8.4.3-winx64`)
  - Port `8000`: XAMPP PHP (`c:\xampp\php\php.exe`)
  - This directly informs our port-conflict detection and non-interference design.

---

## Documentation Index

| Document | Purpose |
| :--- | :--- |
| [REQUIREMENTS.md](./REQUIREMENTS.md) | Product vision, strict scope boundaries, functional modules A–H, NFRs, host baseline, acceptance criteria |
| [ARCHITECTURE.md](./ARCHITECTURE.md) | System diagram, Cargo workspace layout, storage separation, SQLite schema, dependencies, process lifecycle, IPC |
| [SECURITY.md](./SECURITY.md) | Threat model, Tauri 2 ACLs, zero-shell policy, credential protection, UAC helper contract, download/zip safety |
| [DATA-SAFETY.md](./DATA-SAFETY.md) | Mandatory safety invariants, MySQL protection, graceful shutdown, config rollback, hosts safety, upgrade/crash recovery |
| [RUNTIME-DISTRIBUTIONS.md](./RUNTIME-DISTRIBUTIONS.md) | Verified sources, support/EOL dates, TS vs NTS, `mod_fcgid`, licensing & redistribution findings, signature verification |
| [TESTING-STRATEGY.md](./TESTING-STRATEGY.md) | Unit, contract, process-fixture, real-binary integration, UAC/hosts, and upgrade/uninstall data-preservation QA |
| [PHASE-1-VERIFICATION.md](./PHASE-1-VERIFICATION.md) | Phase 1 final verification report, npm audit remediation, and MSVC blocker status |
| [ROADMAP.md](./ROADMAP.md) | Phased implementation plan (Phases 0–7) with exit gates and post-v1.0 backlog |
| [TECHNICAL-DECISIONS.md](./TECHNICAL-DECISIONS.md) | Formal Architecture Decision Records (ADRs 001–012) and unresolved open questions |

---

## Key Architectural Highlights

- **Strict Data Separation:** App binaries (`%LOCALAPPDATA%\Programs\LocalDev Studio\`), replaceable metadata (`%LOCALAPPDATA%\LocalDevStudio\`), and **all user runtimes, MySQL data, configs, backups, logs, and projects** (`C:\LocalDev\`, user-selectable) are physically isolated — preventing data loss even on full uninstall.
- **Multi-PHP Apache Stack:** Apache 2.4 + `mod_fcgid` + **NTS PHP** (`php-cgi.exe`) enables concurrent per-project PHP versions without `mod_php` lock-in.
- **Unelevated by Default:** Main app, Apache, MySQL, PHP, and Composer run without Administrator rights; only a tiny, single-purpose `localdev-helper.exe` elevates on demand for user-confirmed `hosts` edits.
- **Real Readiness Checks:** Services transition to `Healthy` only after protocol-level probes pass (`SELECT 1` + `@@datadir` for MySQL; HTTP loopback probe for Apache).
- **Compliant Distribution:** Lean installer with verified download-on-demand and offline ZIP import — respects MySQL GPLv2 and Apache Lounge upstream terms.

---

## Next Step (Pending Your Review)

1. Review the architecture documents and resolve the key open questions in [TECHNICAL-DECISIONS.md](./TECHNICAL-DECISIONS.md#open-questions--unresolved-decisions) (especially **OQ-1** licensing, **OQ-2** MySQL/Apache Lounge download UX, and **OQ-8** MSVC Build Tools setup).
2. Confirm approval to begin **Phase 1: Core Foundation & Safety Skeleton**.
