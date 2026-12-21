<!-- build-number: 3 -->
<!-- min-required-version: 1.1.0 -->
<!-- min-required-build: 2 -->
<!-- required-reason: MyPassKey v1.1.0 (Build 2) and newer include critical OS session lock, screen-capture protection, memory hygiene, and security upgrades. Please update to continue using MyPassKey. -->

# MyPassKey v1.2.0 (Build 3) — Windows, macOS & Linux Release

## Downloads
- **Windows Setup Installer (Recommended)**: `MyPassKey-Setup-1.2.0-x64.exe` (`4.20 MB`)
- **Windows Portable Edition (No Install)**: `MyPassKey-v1.2.0-windows-x64.zip` (`3.00 MB`)
- **macOS Apple Silicon (M1–M4)**: `MyPassKey-v1.2.0-macos-arm64.dmg` (`3.63 MB`)
- **macOS Intel (x64)**: `MyPassKey-v1.2.0-macos-x64.dmg` (`3.94 MB`)
- **Linux Debian / Ubuntu (.deb)**: `MyPassKey-1.2.0-amd64.deb` (`4.14 MB`)
- **Linux Portable (.tar.gz)**: `MyPassKey-v1.2.0-linux-x64.tar.gz` (`5.38 MB`)

## Highlights
- Native macOS (Apple Silicon ARM64 & Intel x64 .dmg) and Linux x64 (.deb & .tar.gz) releases
- Native macOS & Linux browser detection and per-user Chrome/Edge/Firefox Native Messaging registration
- Security audit hardening: strict http(s) URL launch protection, Windows Clipboard History exclusion, Firefox extension fix, and concurrent bridge handling
- Cross-platform automatic update checker with platform-aware downloads and mandatory security build gate

## SHA-256 Checksums
```text
98c79902fbdd529ab43323eca28329a4355238d27336070c154e0e2097faf285  MyPassKey-Setup-1.2.0-x64.exe
2b5a4619adb70a4458f3b71d73e4bbcdb7f83b59c7369466490c411fc11bb9c2  MyPassKey-v1.2.0-windows-x64.zip
b23d1b6d88870fcb131b9984f5669f895eecdc766c6810283f4de2c19bb1f4a3  MyPassKey-v1.2.0-macos-arm64.dmg
21d83a2e4c65a7513ebfc1ab9dfd2c2c0141401b0f44d1063e6fc40ec37a84ea  MyPassKey-v1.2.0-macos-x64.dmg
9c7fdc8f1ca87f7e8b3f12d32f8f8370509fb07f3c9d11dffe07c25fc0f98207  MyPassKey-v1.2.0-linux-x64.tar.gz
6bfb46bbf2f0517ddb87b748b0059376094512a9471a624483c421fd72203f7b  MyPassKey-1.2.0-amd64.deb
```

Verify checksums:
- **Windows (PowerShell):** `Get-FileHash .\MyPassKey-Setup-1.2.0-x64.exe -Algorithm SHA256`
- **macOS:** `shasum -a 256 MyPassKey-v1.2.0-macos-arm64.dmg`
- **Linux:** `sha256sum MyPassKey-v1.2.0-linux-x64.tar.gz`

---
Copyright © 2026 Developed by **Udavin Wijesundara** — [udavinwijesundara.com](https://udavinwijesundara.com)
