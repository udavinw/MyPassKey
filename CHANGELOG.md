# Changelog

All notable changes to **MyPassKey** are documented in this file to prepare release notes for each upcoming release.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased] — Next Release (`v1.1.0`)

### New Features
- **Password History per Entry**:
  - Automatically archives previous passwords with timestamps inside each `PasswordEntry` (`src/model.rs`) whenever a password is changed (newest first, up to 20 entries per record).
  - Added a collapsible **Password history** card inside the View Details modal (`src/ui/detail.rs`) with per-row masked reveal toggle, double-click & one-click copy (with clipboard auto-clear), non-destructive **Restore** (archives the current password before restoring), single-item delete, and 2-click **Clear history**.
- **Passphrase (Diceware) Generator**:
  - Extended `src/password_gen.rs` with a CSPRNG (`OsRng`) word-based Diceware generator backed by a curated 2,269-word English wordlist (`src/wordlist.rs`, ~11.15 bits/word).
  - Supports configurable word count (`3–10`), separator (`-`, `Space`, `.`, `_`, `None`), capitalization (`lower`, `Title`, `UPPER`), optional 2-digit numeric suffix, and live Diceware cryptographic entropy readout.
  - Integrated into both the standalone **Password generator** modal (`src/ui/modals.rs`) and the inline **Generator options** drawer inside Add/Edit Item (`src/ui/widgets.rs`).

### Improvements & Changes
- Added unit and integration tests covering password archiving, history retention cap, non-destructive restore, encrypted `.mpk` / `.mpkbackup` zero-plaintext verification, legacy `v1.0.0` vault backward compatibility, Diceware wordlist integrity/uniqueness, and passphrase generation options.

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
