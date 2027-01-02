# Code Signing Policy

Free code signing provided by [SignPath.io](https://signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

---

## 1. Signed Artifacts

When signed releases are enabled for tagged commits on `main`, the following Windows x64 binaries built exclusively by GitHub Actions (`.github/workflows/release-signed-windows.yml`) are submitted for Authenticode signing:

- `localdev-helper.exe` — minimal standalone elevated helper binary (Windows `hosts` updates over authenticated Named Pipe IPC)
- `localdev-studio.exe` — LocalDev Studio desktop application executable
- `LocalDev Studio_*_x64-setup.exe` — per-user NSIS Windows installer

Third-party bundled standalone archives (`php`, `composer`, `cacert.pem`, `nginx`, `mysql`, `phpmyadmin`) are **not** re-signed; they are verified strictly by pinned upstream SHA-256 checksums before packaging and again at first launch.

---

## 2. Build & Release Provenance

- All release artifacts are built reproducibly on GitHub-hosted `windows-latest` runners from tagged commits on `main` (`v*`).
- Every build executes the full automated test gate (`cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace --locked`, `npm run typecheck`, `npm test`) before packaging.
- Each release publishes `SHA256SUMS.txt` and `release-metadata.json` alongside the installer.

---

## 3. Team Roles & Approval Policy

- **Committers:** Core maintainers with push access to `main` (Nasir Yousuf).
- **Reviewers:** All changes to signing workflows, helper code (`crates/localdev-helper`), and release scripts require explicit review and passing CI checks.
- **Approvers:** Release signing requests in SignPath require manual approval by the project maintainer before certificates are applied.

---

## 4. Privacy Policy

**LocalDev Studio** collects **zero telemetry**, includes no analytics or crash-reporting SDKs, and transmits no user files, database contents, credentials, or project metadata to external servers.

All network requests are strictly user-initiated or explicitly documented local/official actions (e.g., Composer installing dependencies, optional read-only runtime update checks, or opening official upstream vendor download pages).

---

## 5. End-User Verification

After downloading `LocalDev Studio_<version>_x64-setup.exe` and `SHA256SUMS.txt` from the GitHub Releases page, verify both integrity and signature in PowerShell:

```powershell
# 1. Verify SHA-256 checksum against SHA256SUMS.txt
Get-FileHash -Algorithm SHA256 ".\LocalDev Studio_0.1.0_x64-setup.exe"

# 2. Verify Windows Authenticode signature (signed releases)
Get-AuthenticodeSignature ".\LocalDev Studio_0.1.0_x64-setup.exe" | Format-List Status, SignerCertificate
```

With the Windows SDK installed, you can also run:

```powershell
signtool verify /pa /v ".\LocalDev Studio_0.1.0_x64-setup.exe"
```
