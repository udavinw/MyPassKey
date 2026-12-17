<!-- build-number: 2 -->
<!-- min-required-version: 1.1.0 -->
<!-- min-required-build: 2 -->
<!-- required-reason: MyPassKey v1.1.0 (Build 2) introduces critical OS session lock, screen-capture protection, and security hygiene upgrades. Please update to continue using MyPassKey. -->

# MyPassKey v1.1.0 (Build 2) â€” Security, Productivity & Browser Extension Release (Windows x64)

A major release of **MyPassKey**, the fast, local-first encrypted desktop password manager written in pure Rust â€” 100% backward-compatible with `v1.0.0` `.mpk` vaults and `.mpkbackup` archives.

## Downloads
- **Windows Setup Installer (Recommended)**: `MyPassKey-Setup-1.1.0-x64.exe` (`4.19 MB`)
  - Guided setup wizard with Start Menu & Desktop shortcuts, clean uninstaller, plus `mypasskey-native-host.exe` and the bundled `browser-extension/` folder.
- **Portable Edition (No Install)**: `MyPassKey-v1.1.0-windows-x64.zip` (`2.92 MB`)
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
4863e3b6554538d277be66de6241bb6fe39981dbc06fa572532f1b018a01c1c6  MyPassKey-Setup-1.1.0-x64.exe
d4454e4ffb559947dc03c2c0f67ff25ce5af180bed29230dacf25506bbbf8e1f  MyPassKey-v1.1.0-windows-x64.zip
2140124d883db7406b680b96ff04867a34988f4885098adbef430ac4615617f4  MyPassKey-v1.1.0-windows-x64/MyPassKey.exe
2f6e98e3a5e551d729d4dda0816dfb75eb0c7f02bddbccf40fc7241449e81605  MyPassKey-v1.1.0-windows-x64/mypasskey-native-host.exe
```

Verify in PowerShell:
```powershell
Get-FileHash .\MyPassKey-Setup-1.1.0-x64.exe -Algorithm SHA256
```

---
Copyright Â© 2026 Developed by **Udavin Wijesundara** â€” [udavinwijesundara.com](https://udavinwijesundara.com)
