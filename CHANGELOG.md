# Changelog

All notable changes to **MyPassKey** are documented in this file to prepare release notes for each upcoming release.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

_No unreleased changes yet._

---

## [1.2.0] — 2026-12-17 (Build 3)

### Cross-Platform Releases (Windows, macOS & Linux)
- **macOS Releases (Apple Silicon `arm64` & Intel `x64`)**:
  - Added signed-structure `.app` bundle + `.dmg` disk image packaging (`scripts/package-macos.sh`) bundling `mypasskey`, `mypasskey-native-host`, generated `.icns` icon, and `browser-extension/`.
  - Added native macOS browser detection (`/Applications/*.app`) in `src/browser.rs` and per-user macOS Native Messaging registration (`~/Library/Application Support/...`) in `src/browser_bridge.rs`.
- **Linux x64 Releases (`.tar.gz` & `.deb`)**:
  - Added Linux `.tar.gz` portable archive (with `install.sh`, `.desktop` launcher, icon, and `browser-extension/`) and Debian/Ubuntu `.deb` package (`scripts/package-linux.sh`).
  - Added Linux `PATH` browser detection and per-user Native Messaging registration (`~/.config/...`, `~/.mozilla/native-messaging-hosts/...`) in `src/browser_bridge.rs`.
- **Cross-Platform Updater & Multi-OS CI**:
  - Extended `UpdateManifest` (`src/updater.rs`, `docs/update.json`) with `macos_arm64_url`, `macos_x64_url`, and `linux_x64_url` while remaining 100% backward-compatible with `v1.0.0` and `v1.1.0` Windows installs.
  - Upgraded GitHub Actions CI and Release workflows to verify, build, package, checksum, and publish Windows, macOS (ARM64 + Intel), and Linux (`.tar.gz` + `.deb`) binaries together automatically.

---

## [1.1.0] — 2026-12-17 (Build 2)

See [docs/RELEASE_NOTES_v1.1.0.md](docs/RELEASE_NOTES_v1.1.0.md) for full release notes and SHA-256 checksums.

### New Features
- **Password History per Entry**:
  - Automatically archives previous passwords with timestamps inside each `PasswordEntry` (`src/model.rs`) whenever a password is changed (newest first, up to 20 entries per record).
  - Added a collapsible **Password history** card inside the View Details modal (`src/ui/detail.rs`) with per-row masked reveal toggle, double-click & one-click copy (with clipboard auto-clear), non-destructive **Restore** (archives the current password before restoring), single-item delete, and 2-click **Clear history**.
- **Passphrase (Diceware) Generator**:
  - Extended `src/password_gen.rs` with a CSPRNG (`OsRng`) word-based Diceware generator backed by a curated 2,269-word English wordlist (`src/wordlist.rs`, ~11.15 bits/word).
  - Supports configurable word count (`3–10`), separator (`-`, `Space`, `.`, `_`, `None`), capitalization (`lower`, `Title`, `UPPER`), optional 2-digit numeric suffix, and live Diceware cryptographic entropy readout.
  - Integrated into both the standalone **Password generator** modal (`src/ui/modals.rs`) and the inline **Generator options** drawer inside Add/Edit Item (`src/ui/widgets.rs`).
- **Additional Item Types, Custom Fields & Multi-Label Tags**:
  - Added 4 new encrypted item types alongside Logins (`src/model.rs`, `src/ui/modals.rs`, `src/ui/detail.rs`): **Secure Notes**, **Payment Cards** (cardholder, masked card number with last-4 preview, expiry, masked CVV, brand), **Wi-Fi Credentials** (SSID, security protocol, password), and **API / SSH Keys** (Key ID, secret/private key, optional public key, endpoint).
  - Added arbitrary **Custom Fields** (`label`, `value`, `hidden` secret toggle) per item with per-field reveal and clipboard auto-clear on hidden fields.
  - Added multi-label **Tags** (`#tag`) alongside categories with comma/Enter entry, existing-tag quick suggestions, sidebar **Tags** filter section (`src/ui/sidebar.rs`), toolbar **Item Type** filter (`src/ui/list.rs`), and expanded `Ctrl+K` global search across tags, custom fields, item types, cardholders, and SSIDs.
- **Smarter Password Strength (`zxcvbn`-Style) & Stale Password Alerts**:
  - Upgraded `src/password_gen.rs` with a pure-Rust `zxcvbn`-style minimum-guess-cost pattern analyzer detecting common breached passwords, dictionary words, l33t substitutions (e.g. `P@ssw0rd!`), QWERTY keyboard walks (e.g. `Qwerty1234!`), alphanumeric sequences, repeated characters/substrings, and years/dates (e.g. `Summer2026!`) while keeping strong multi-word Diceware passphrases accurate.
  - Added actionable pattern warnings directly under the strength meter (`src/ui/widgets.rs`) and inside the **View Details → Security** insights card (`src/ui/detail.rs`).
  - Added **Stale Password Alerts (>1 year)**: tracks `password_updated_at` per entry (`src/model.rs`, with fallback to `updated_at` for existing `v1.0.0` vaults), flags stale passwords in **Vault Health** (`Stale (>1 yr)` sidebar filter, `Stale` row pill, health score impact, and password age insight in View Details).
- **Opt-In Breach Check (HIBP k-Anonymity)**:
  - Added pure-Rust SHA-1 k-Anonymity breach lookup (`src/breach.rs`) that runs strictly on demand when the user clicks **Check for breaches** in **Vault health** (zero automatic network activity).
  - Sends only the 5-character SHA-1 prefix over TLS 1.2+ with `Add-Padding: true` to `api.pwnedpasswords.com/range/{PREFIX}` on a background worker thread with live progress; raw passwords and full hashes never leave the device.
  - Added **Breached** sidebar filter, `Breached` table pills, breach exposure counts in **View Details → Security**, Vault Health score integration, and automatic clearing of a record's breach flag when its password is updated or the vault is locked.
- **OS Session Lock & Screen-Capture Protection**:
  - Added dedicated Windows session & power monitor (`src/os_security.rs`) registered with `WTSRegisterSessionNotification` (`WM_WTSSESSION_CHANGE`) and `RegisterSuspendResumeNotification` (`WM_POWERBROADCAST`) to immediately auto-lock, zeroize session memory, and wipe copied secrets on Windows lock (`Win+L`), session disconnect, or system sleep/Modern Standby.
  - Added immediate auto-lock on window minimize (using both `egui` viewport state and Win32 `IsIconic`), safely deferring only if an in-flight rekey/export/import crypto save is finishing.
  - Added **Screen-capture protection** (`SetWindowDisplayAffinity` with `WDA_EXCLUDEFROMCAPTURE` and automatic `WDA_MONITOR` fallback on older Windows 10 builds) to hide revealed secrets during screen sharing and screenshots, persisted in `VaultSettings` and `AppConfig` (active from startup & lock screen).
  - Added **Security** toggle switches in **Settings** (`Lock on Windows lock & sleep`, `Lock on minimize`, `Screen-capture protection`), one-click status-bar and lock-screen capture-protection toggles, and a clear lock-screen notice explaining why the vault auto-locked.
- **Windows Hello Quick Unlock**:
  - Added optional biometric/PIN quick unlock via WinRT `UserConsentVerifier` (`IUserConsentVerifierInterop::RequestVerificationForWindowAsync`) paired with Windows DPAPI (`CryptProtectData` / `CryptUnprotectData` with `CRYPTPROTECT_UI_FORBIDDEN`, per-vault canonical path + salt entropy, and in-place heap zeroization before `LocalFree`) in `src/windows_hello.rs`.
  - Keeps the master password as the sole root of trust: `.mpk` / `.mpkbackup` formats are unchanged, the master password is never stored, quick-unlock envelopes stay strictly device-local (`%APPDATA%\MyPassKey\hello\`), master-password changes automatically re-seal or invalidate stale tokens, and master-password unlock is always available as fallback.
  - Added **Windows Hello Quick Unlock** toggle in **Settings → Security** (with live availability diagnostics and immediate enrollment verification) and an **Unlock with Windows Hello** action on the Lock Screen (`src/ui/lock_screen.rs`).
- **System Tray & Global Quick-Search Hotkey**:
  - Added native Windows system tray host (`src/system_tray.rs`) using `Shell_NotifyIconW` with an alpha-blended icon built from the embedded app logo, Explorer restart recovery (`TaskbarCreated`), dynamic lock-state tooltip, single-click restore, and right-click context menu (**Quick Search**, **Show / Hide to Tray**, **Lock Vault**, **Clear Clipboard**, **Quit**).
  - Added **Minimize to system tray** (default on) and optional **Close button hides to tray** (`×`) while keeping background inactivity auto-lock, clipboard auto-clear, and OS session lock/sleep (`Win+L`) active while hidden in the tray with zero CPU usage when locked.
  - Added native Win32 global hotkey (`RegisterHotKey`, default `Ctrl+Shift+Space`, configurable across 5 conflict-free presets with live OS conflict detection in **Settings → System tray & Quick Search**) that summons a lightweight, always-on-top, borderless **Quick-Search & Copy overlay** (`src/ui/quick_search.rs`) centered on the active monitor.
  - Supports keyboard-first copy workflows (`↑`/`↓` navigate, `Enter` copy primary secret with clipboard auto-clear, `Ctrl+Enter` copy username/SSID/Key ID/cardholder, `Ctrl+O` open URL, `Esc` or click-outside dismiss restoring focus to the previous app) as well as inline **Quick Unlock** (Master Password & Windows Hello) when summoned while locked.
- **Bulk Selection & Duplicate Detection**:
  - Added multi-select rows in `src/ui/list.rs` with a leading checkbox column, tri-state Select All header checkbox, `Ctrl+Click` toggle, `Shift+Click` range select, `Ctrl+A` select all, `Delete` bulk delete, `Esc` clear selection, a contextual **Bulk Action Bar** (batch **Move to category**, smart **Favorite / Unfavorite** toggle, **Move to bin** / **Restore** / **Delete forever** with multi-item confirmation modal), and a bulk right-click context menu.
  - Added **Duplicate Account Detection** (`src/model.rs`, `src/ui/sidebar.rs`, `src/ui/list.rs`, `src/ui/detail.rs`): detects active entries sharing the same normalized URL host (ignoring scheme, `www.`, casing, path, and default ports `:80`/`:443`) and case-insensitive username, surfacing a **Duplicates** filter inside **Vault health**, `Duplicate` row pills, Vault Health score impact, and duplicate-account warnings in **View Details → Security**.
- **Browser Extension (Chrome, Edge & Firefox via Native Messaging)**:
  - Added pure-Rust Native Messaging protocol, 4-byte length-prefixed framing, registrable-domain URL matching (with two-label public-suffix protection and non-HTTP(S) blocking), credential URL verification, and save/update upsert logic in `src/native_messaging.rs`.
  - Added dedicated lightweight `mypasskey-native-host` binary (`src/bin/native_host.rs`) and opt-in authenticated local loopback bridge (`127.0.0.1:0` + per-session CSPRNG 256-bit token verified in constant time) plus per-user Windows `HKCU` registry/manifest installer (`src/browser_bridge.rs`) for Chrome, Edge, and Firefox with zero UAC required.
  - Added **Settings → Browser extension (Native Messaging)** (`src/ui/modals.rs`) with bridge toggle, live Chrome/Edge/Firefox registration badges, Chromium Extension ID authorization list, and one-click Register/Unregister controls.
  - Added Manifest V3 cross-browser extension in `browser-extension/` (`manifest.json` for Chrome/Edge, `manifest.firefox.json` for Firefox, `background.js`, `content.js`, `popup.html`/`popup.css`/`popup.js`, and icons) supporting URL-matched autofill for standard & SPA forms, one-click username/password copy, closed Shadow-DOM Save/Update login prompt banners, and on-demand CSPRNG password generation.
- **Automatic Update Checker & Mandatory Required-Build Gate**:
  - Added pure-Rust HTTPS (TLS 1.2+) update checker (`src/updater.rs`) fetching the hosted `docs/update.json` manifest (with automatic fallback to GitHub Raw and the GitHub Releases API) and evaluating both SemVer versions and monotonic build numbers (`APP_BUILD_NUMBER = 2`).
  - Added an **Automatic update check** toggle and manual **Check now** action in **Settings → Updates** (`src/ui/modals.rs`), displaying a sleek **Update Available** popup modal (with highlights, installer SHA-256, Release Notes, Skip Version, and Download actions) when a new release is detected.
  - Added a **non-dismissible Required Update Gate**: when a release specifies `min_required_version` or `min_required_build` above the installed build (e.g. a critical security or major stability fix), MyPassKey locks any open session, persists the required-build floor in `AppConfig` so outdated builds cannot bypass it offline, and requires updating before running the app.

### Improvements & Changes
- Scoped Vault Health (weak, reused, stale, and breach checks) to Login and Wi-Fi entries so Secure Notes, Payment Cards, and API/SSH keys are not falsely flagged.
- Added unit and integration tests covering password archiving, history retention cap, non-destructive restore, Diceware wordlist integrity and passphrase options, multi-type items, custom fields, tags, `zxcvbn`-style pattern detection, stale password age checks, HIBP k-Anonymity SHA-1/prefix/padding parsing, encrypted `.mpk` / `.mpkbackup` zero-plaintext verification, and legacy `v1.0.0` vault backward compatibility.

### Bug Fixes
- _No bug fixes recorded yet for this release cycle._

### Security & Compatibility
- **100% Backward-Compatible**: Existing `v1.0.0` `.mpk` vaults and `.mpkbackup` archives load cleanly (`password_history` defaults to empty).
- **Zero Plaintext Leakage & Memory Hygiene**: Historical passwords are encrypted inside the AES-256-GCM vault payload, zeroized (`zeroize`) on lock/eviction/deletion/close, and honor clipboard auto-clear when copied.

---

## [1.0.0] — Initial Public Release

See [docs/RELEASE_NOTES_v1.0.0.md](docs/RELEASE_NOTES_v1.0.0.md) for full release notes and SHA-256 checksums.

### Highlights
- App-bound Argon2id (RFC 9106) + AES-256-GCM AEAD encrypted `.mpk` vaults with zero plaintext metadata and atomic file saves.
- Full-width 5-column sortable table, global `Ctrl+K` search dropdown, selectable browser launcher, and Light/Dark themes.
- CSPRNG password generator, Vault Health (weak & reused detection), custom categories, 30-day Recycle Bin, and encrypted `.mpkbackup` export/import.
- Windows x64 Setup Installer (`MyPassKey-Setup-1.0.0-x64.exe`) and Portable Edition (`MyPassKey-v1.0.0-windows-x64.zip`).
