# MyPassKey v1.0.0 — Initial Public Release (Windows x64)

A fast, standalone, 100% offline desktop password manager written in pure Rust.

## Downloads
- **Windows Setup Installer (Recommended)**: `MyPassKey-Setup-1.0.0-x64.exe` (`3.86 MB`)
  - Guided setup wizard with Start Menu & Desktop shortcuts, per-user or all-users install, and clean Windows uninstaller.
- **Portable Edition (No Install)**: `MyPassKey-v1.0.0-windows-x64.zip` (`2.32 MB`)
  - Extract anywhere and run `MyPassKey.exe` with zero runtime dependencies.

## Highlights
- **Zero-Knowledge Local Encryption**: App-bound Argon2id (RFC 9106, `64 MiB`, `3 iterations`, `1 lane`) + AES-256-GCM AEAD with authenticated headers and fresh nonces on every save.
- **5-Column Sortable Table**: Title, User Name, Password, URL, and Notes with double-click copy (User Name / Password), double-click URL launch in your preferred browser, and centered View/Edit modals.
- **Auto-Generated Strong Passwords & Vault Health**: Fresh CSPRNG passwords generated automatically on every new entry, plus real-time Weak & Reused password health checks.
- **Encrypted Backups (`.mpkbackup`)**: Export and restore/merge encrypted archives strictly protected by your Master Password and unreadable outside MyPassKey.
- **30-Day Recycle Bin & Delete Confirmations**: Confirmation prompts for records and custom categories, plus 30-day automatic recovery.
- **Light & Dark Themes + Custom Vault Paths**: Save your `.mpk` vault anywhere and switch between Midnight Dark and Soft Daylight Light.

## SHA-256 Checksums
```text
ff04a96e64f6a26e32a6747fe7db0a30dfbe9708a64308fcbc1c8554582b5106  MyPassKey-Setup-1.0.0-x64.exe
e0eb95d841340a553967ef22fd45db41d99840f5dd6e6b920cf6f23c9b9d9757  MyPassKey-v1.0.0-windows-x64.zip
561f98fa82f9d5c1fa47c59bb5f344a193a7a0b5f59618c60c2fcb2d7d71f08b  MyPassKey-v1.0.0-windows-x64/MyPassKey.exe
```

Verify in PowerShell:
```powershell
Get-FileHash .\MyPassKey-Setup-1.0.0-x64.exe -Algorithm SHA256
```

---
Copyright © 2026 Developed by **Udavin Wijesundara** — [udavinwijesundara.com](https://udavinwijesundara.com)
