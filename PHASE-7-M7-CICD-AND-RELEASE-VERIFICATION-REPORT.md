# LocalDev Studio — Phase 7 M7 (Unsigned CI/CD Slice): Windows CI & Release Artifact Verification Report

**Date:** 2026-12-30  
**Branch:** `main`  
**Starting HEAD:** `6a05172661ac08c48147f4fc427440e9b0aec36f` (`6a05172`)  
**Status:** Implemented & locally verified (GitHub Actions cloud execution & M6 code signing remain pending)

---

## 1. Milestone Selection Rationale

According to [PHASE-7-ROADMAP-ASSESSMENT.md](./PHASE-7-ROADMAP-ASSESSMENT.md) §12 and [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md), after M0 (`d79a0e9`) and M1 (`6a05172`, which already bundled `localdev-helper.exe` with `+crt-static`, configured `downloadBootstrapper`, and added safe `hooks.nsh`):

- **M3** (Runtime Provisioning Polish) depends on open Phase 6 M2/M3 items (`HIGH-11`, `HIGH-13`, etc.).
- **M6** (Authenticode Signing) is blocked on `OD-7.2` signing-provider selection/purchase.
- **M7 (unsigned CI/CD & release-artifact verification slice)** is completely independent of `HIGH-10`, `HIGH-8`, `OD-7.1`, and `OD-7.2`, requires zero paid services or new dependencies, and establishes automated Windows x64 verification + reproducible `SHA256SUMS.txt` / `release-metadata.json` output for every future Phase 7 commit.

---

## 2. Actual Implementation Completed

### Files Added or Modified

| File | Purpose |
| :--- | :--- |
| [scripts/verify-release-artifacts.ps1](./scripts/verify-release-artifacts.ps1) | Verifies manifest version parity (`Cargo.toml` / `tauri.conf.json` / `package.json`), Studio `FileVersion`/`ProductName`, installer `FileVersion`, Helper `--version`, PE imports (`dumpbin /DEPENDENTS`, refusing `VCRUNTIME140`/`MSVCP140`), zero `.map` files in `dist/`, NSIS bundle boundaries (`localdev-helper.exe` staged beside Studio, `downloadBootstrapper`, zero PHP/Apache/MySQL/Composer/PDBs), and generates `SHA256SUMS.txt` + `release-metadata.json` (`all_artifacts_signed: false`, `production_release_ready: false`). |
| [.github/workflows/ci.yml](./.github/workflows/ci.yml) | Automated `windows-latest` (x64) PR & `main` CI running pinned Rust stable (`rustfmt`, `clippy`, `x86_64-pc-windows-msvc`), Cargo cache, Node 24, `npm ci`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace --locked`, `npm run typecheck`, `npm test`, `npm run build`, and zero-`.map` check. Read-only `contents: read` permissions; zero secrets. |
| [.github/workflows/build-windows.yml](./.github/workflows/build-windows.yml) | Manual (`workflow_dispatch`) **unsigned** Windows x64 NSIS preview artifact builder (does **NOT** publish GitHub Releases or mark builds production-ready). Runs full quality/test gates as separate steps, builds `localdev-studio` + static-CRT `localdev-helper` + NSIS installer while teeing `target\build-windows-nsis.log`, executes `verify-release-artifacts.ps1`, and uploads installer + checksums + metadata + `installer.nsi` (14-day retention) + build log (`if: always()`). Includes commented Phase 7 M6 (`OD-7.2`) signing hook placeholder. |
| [PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md](./PHASE-7-RELEASE-REQUIREMENTS-MATRIX.md) | Updated rows #14 and #15 only (keeping M6 signing, license audit tooling `cargo-audit`/`cargo-deny`, and all other gates open). |

---

## 3. Verification Results

| Check | Status | Exact Result |
| :--- | :---: | :--- |
| `scripts/verify-release-artifacts.ps1` (executed locally against M1 build) | **PASS** | Exit `0` — version parity `0.1.0`, helper `localdev-helper 0.1.0`, zero `VCRUNTIME140`/`MSVCP140`, `0` `.map` files, NSIS boundary clean, `signed=False`, `production_release_ready=false` |
| `SHA256SUMS.txt` generated | **PASS** | `target\release\bundle\nsis\SHA256SUMS.txt` (gitignored) |
| `release-metadata.json` generated | **PASS** | `target\release\bundle\nsis\release-metadata.json` (gitignored) |
| Workflow YAML check | **Partial** | `0` tab chars verified; full YAML schema lint pending GitHub Actions push (Python/yamllint not installed locally) |
| GitHub Actions cloud runner execution | **NOT RUN** | Requires push to GitHub repository |
| Real Windows `hosts` integrity | **PASS** | `880` B, SHA-256 `73EE88852E5E134A5A2B5836170F0BD244BDA6B48B011377A96575BE331E9F65` (untouched) |
| Full Rust/frontend test suite | *Not re-run (0 `.rs`/`.ts` changes)* | Prior baseline: `246/0/1` (`d46a55f`), `18/18` Vitest (`6a05172`), `fmt`/`clippy` 0 (`6a05172`) |
| Gated `OQ-4.4` & OTS UAC tests | **NOT RUN** | Prohibited without separate explicit approval |

### Generated Verification Artifacts (Gitignored)
- `D:\local-dev\target\release\bundle\nsis\LocalDev Studio_0.1.0_x64-setup.exe` (`6,022,094` B, SHA-256 `a81c7d47dedbff839ddeb05fdabe092c2159ce419384f335b55da8ddaf9e4b79`)
- `D:\local-dev\target\release\bundle\nsis\SHA256SUMS.txt`
- `D:\local-dev\target\release\bundle\nsis\release-metadata.json`

---

## 4. Compatibility & Path Preservation Notes

- **Install directory deviation preserved intentionally:** M1 installs under `%LOCALAPPDATA%\LocalDev Studio\` (Tauri 2.13 default `currentUser` NSIS path), distinct from `%LOCALAPPDATA%\LocalDevStudio\` and `C:\LocalDev\`. Changing it to `%LOCALAPPDATA%\Programs\LocalDev Studio\` requires a custom `.nsi` template override and upgrade-migration handling — left unchanged to avoid breaking existing installations or prematurely forking Tauri's template.
- **Bundle ID:** Preserved as `"com.localdevstudio.app"` (`OD-7.1` pending).

---

## 5. Remaining Limitations & Open Security / Production-Release Gates

**NOT production-release ready.** All existing gates remain open and visible:

- **`HIGH-10`:** M0.3.6 independent reassessment (`bf83e55`) returned **`FAIL`** (3 High: `NEW-1` O(n²) `trim_ascii_end()`, `NEW-2` `S3-H10-ORDER` suffix-leak regression, `NEW-3` >64 KiB CLI split leak; 5 Medium: `M036-LIVE-1`, `M036-LIVE-2`, `M036-LIVE-3`, `NEW-4`, `NEW-5`). Must be remediated before public release.
- **`HIGH-8`:** `PASS WITH TARGETED FOLLOW-UPS`; dangling file symlink & physical disk-full VHDX VM tests pending.
- **`M2-SEC-3`:** Same-user `OQ-4.4` & cross-user Over-the-Shoulder UAC tests (`NOT RUN`, hard v1.0 blocker).
- **Phase 6 carry-forwards:** `M2.1-R1`, `HIGH-5`, `HIGH4-R3`, `H8-I1`, plus remaining open Phase 6 `HIGH` items (`HIGH-9`, `HIGH-11`–`HIGH-15`, `HIGH-17`, `HIGH-23`).
- **Phase 7 remaining work:** `OD-7.1` (bundle ID), `OD-7.2` (Authenticode signing provider + M6 signing workflow), `cargo-audit`/`cargo-deny`/`cargo-about` license bundle (`OD-7.10`), M4 onboarding/`.localdev-root.json`/helper version check, M5 active-service uninstall gate, and M8 14-scenario clean Win10 22H2 / Win11 VM matrix.
