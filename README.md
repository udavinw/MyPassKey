# MyPassKey — Production Encrypted Password Manager

A fast, standalone, pure-Rust desktop password manager built with `eframe`/`egui`. All credentials, categories, notes, and settings live inside a single encrypted `.mpk` file accessible **only** through MyPassKey with your master password.

## Security Architecture

- **App-Bound Argon2id (RFC 9106 Secret Key `K`)**: Key derivation uses Argon2id (`64 MiB`, `3 iterations`, `1 lane`) bound to MyPassKey's internal 256-bit application domain key and a fresh 16-byte random CSPRNG salt (`OsRng`). Generic Argon2id tools cannot derive the decryption key without MyPassKey.
- **AES-256-GCM Authenticated Encryption (AEAD)**: Every save generates a fresh 12-byte random CSPRNG nonce and authenticates the full binary header (`magic`, Argon2id parameters, and salt) as Associated Data (AAD). Any wrong password or 1-bit tamper fails authentication cleanly.
- **Zero Plaintext Metadata**: Categories, entry titles, URLs, notes, Recycle Bin items, and settings are all encrypted inside the ciphertext blob.
- **Atomic File Saves**: Writes to a sibling `.tmp` file with `sync_all()` before atomically replacing the vault file so power loss or crashes never corrupt your vault.
- **Brute-Force Protection**: Exponential unlock cooldown (`2s → 4s → 8s → 16s → 30s`) after 3 consecutive failed master password attempts.
- **Memory & Clipboard Hygiene**: Automatic zeroization (`zeroize`) of decrypted records, keys, and input buffers on lock or window close, configurable inactivity auto-lock, and automatic clipboard clearing (default `30s`, only if clipboard still holds the copied password).

## Key Features

- **Custom Vault Location & Encrypted Backups**: Choose any folder or filename (`*.mpk`) from the Lock/Setup screen (**Open…** / **Save Path…**), move your vault anytime via **Settings → Save vault as…**, export encrypted `.mpkbackup` backups, or switch between multiple vaults.
- **Full-Width 5-Column Sortable Table**: Sortable `Title | User Name | Password | URL | Notes` table with full-value hover tooltips, double-click to copy username/password, double-click URL to open in your chosen browser, and double-click Title/Notes (or `Enter`) to open the View Details popup.
- **Selectable Browser**: Auto-detects installed browsers (`Chrome`, `Edge`, `Firefox`, `Brave`, `Opera`, `Vivaldi`), `System Default`, or a custom `.exe` path.
- **Global Search**: `Ctrl+K` live results dropdown across all categories with inline `User`, `Pass`, and `Open` buttons.
- **30-Day Recycle Bin & Delete Confirmation**: Confirmation popups before deleting any record or custom category, with 30-day Recycle Bin recovery and automatic expiration purge on unlock.
- **Password Health, Generator & Light/Dark Themes**: Vault health score (weak & reused detection), CSPRNG password generator (8–64 chars), 4-segment strength indicator, and native Light & Dark themes.

## Building & Quality Checks

```powershell
# Verify formatting (rustfmt.toml)
cargo fmt --check

# Run strict Clippy lints across library, binary, and integration tests
cargo clippy --all-targets -- -D warnings

# Run all unit and end-to-end integration tests
cargo test

# Build optimized production executable (target\release\mypasskey.exe)
cargo build --release
```

The resulting `target\release\mypasskey.exe` is a single self-contained native Windows binary with embedded icon resources, LTO optimization, stripped symbols, and zero runtime dependencies.

## Copyright

Copyright © 2026 Developed by **Udavin Wijesundara** — [udavinwijesundara.com](https://udavinwijesundara.com)
