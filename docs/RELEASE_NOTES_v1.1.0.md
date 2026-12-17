<!-- build-number: 2 -->
<!-- min-required-version: 1.1.0 -->
<!-- min-required-build: 2 -->
<!-- required-reason: MyPassKey v1.1.0 (Build 2) introduces critical OS session lock, screen-capture protection, and security hygiene upgrades. Please update to continue using MyPassKey. -->

# MyPassKey v1.1.0 (Build 2) — Security, Productivity & Browser Extension Release (Windows x64)

A major release of **MyPassKey**, the fast, local-first encrypted desktop password manager written in pure Rust — 100% backward-compatible with `v1.0.0` `.mpk` vaults and `.mpkbackup` archives.

## Downloads
- **Windows Setup Installer (Recommended)**: `MyPassKey-Setup-1.1.0-x64.exe` (`4.20 MB`)
  - Guided setup wizard with Start Menu & Desktop shortcuts, clean uninstaller, plus `mypasskey-native-host.exe` and the bundled `browser-extension/` folder.
- **Portable Edition (No Install)**: `MyPassKey-v1.1.0-windows-x64.zip` (`3.00 MB`)
  - Extract anywhere and run `MyPassKey.exe` (includes `mypasskey-native-host.exe` and `browser-extension/`).

## Highlights
- **Windows Hello Quick Unlock**: Optional biometric/PIN unlock via WinRT `UserConsentVerifier` + Windows DPAPI (`CryptProtectData`), keeping your master password as the sole root of trust.
- **OS Session Lock & Screen-Capture Protection**: Immediately auto-locks and zeroizes memory on Windows lock (`Win+L`), session disconnect, system sleep/Modern Standby, or minimize, plus `SetWindowDisplayAffinity` (`WDA_EXCLUDEFROMCAPTURE`) screen-capture hiding.
- **System Tray & Global Quick-Search Hotkey (`Ctrl+Shift+Space`)**: Minimize to the Windows system tray and summon a floating Quick-Search & Copy overlay from any app (with inline Quick Unlock when locked).
- **Browser Extension (Chrome, Edge & Firefox via Native Messaging)**: Dedicated `mypasskey-native-host.exe` + opt-in authenticated loopback bridge and Manifest V3 extension supporting URL matching, framework-safe autofill, closed Shadow-DOM Save/Update login prompts, and CSPRNG password generation.
- **Password History & Diceware Passphrases**: Automatically archives up to 20 previous passwords per entry with non-destructive restore, plus a 2,269-word CSPRNG Diceware passphrase generator.
- **Additional Item Types, Custom Fields & Tags**: Store Secure Notes, Payment Cards, Wi-Fi Credentials, and API/SSH Keys alongside Logins, with arbitrary custom fields (with secret masking) and `#tags`.
- **Upgraded Vault Health & Bulk Selection**: Pure-Rust `zxcvbn`-style pattern detection, Stale Password (>1 yr) alerts, opt-in HIBP k-Anonymity breach check, Duplicate URL + username account detection, and multi-select table rows for batch category move, favorite toggle, restore, or delete.
- **Automatic Update Checker & Required Build Gate**: Opt-in/configurable automatic startup update checks with an Update Available popup and a non-dismissible Required Update Gate (`min_required_version` / `min_required_build`) to protect users when a critical security or major fix is published.

## SHA-256 Checksums
```text
960c0fa8d2ed34da1446b066365c751a0dbcda6a000e3fb825c5ee46120fd351  MyPassKey-Setup-1.1.0-x64.exe
3efaa9391b7101a727b160244da25e3e1233fd9c0813b22a3ff6ddab1b3cf9bd  MyPassKey-v1.1.0-windows-x64.zip
79449ebff04bca9e2b9ff177b94bb3ca015709c5c5376a6203f9603456153445  MyPassKey-v1.1.0-windows-x64/MyPassKey.exe
5ab8c078f6fe24a9850a2d37c028a342473fa97229a6c441922b3c557dc97908  MyPassKey-v1.1.0-windows-x64/mypasskey-native-host.exe
```

Verify in PowerShell:
```powershell
Get-FileHash .\MyPassKey-Setup-1.1.0-x64.exe -Algorithm SHA256
```

---
Copyright © 2026 Developed by **Udavin Wijesundara** — [udavinwijesundara.com](https://udavinwijesundara.com)
