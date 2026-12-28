# Tauri 2 Desktop Shell (`src-tauri`)

This directory contains the Tauri 2 shell, strict capability ACLs, CSP configuration, single-instance guard, and typed IPC command handlers delegating into `localdev-core` and `localdev-win`.

## Build Prerequisite (Windows — OQ-8)

Per [ADR-001](../TECHNICAL-DECISIONS.md#adr-001), production Windows builds of `src-tauri` require the **MSVC toolchain** (`stable-x86_64-pc-windows-msvc`) so `WebView2LoaderStatic.lib` links statically:

1. Download **Build Tools for Visual Studio 2022** from the official Microsoft page:  
   https://visualstudio.microsoft.com/downloads/#build-tools-for-visual-studio
2. Enable the **Desktop development with C++** workload (MSVC build tools + Windows 10/11 SDK).
3. Switch Rust default toolchain:
   ```powershell
   rustup default stable-x86_64-pc-windows-msvc
   ```
4. Add `"src-tauri"` to the root `Cargo.toml` workspace `members` and run:
   ```powershell
   npm run tauri dev
   ```

> **Current Status (2026-12-28):** `src-tauri` is scaffolded and JSON-validated, but has **not** yet been compiled or launched as a native desktop binary on this host because Visual Studio C++ Build Tools (`cl.exe`, `link.exe`, and Windows SDK `Lib`) are not currently installed. `localdev-core` and `localdev-win` are compiled and tested cleanly via unit/Win32 tests.
