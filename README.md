# RustVault — Portable Desktop Password Manager

A fast, lightweight, pure-Rust desktop password manager built with `eframe`/`egui`. It protects your credentials behind a single master password using **Argon2id** key derivation and **AES-256-GCM** authenticated encryption, stored in a portable `vault.enc` file next to the executable.

## Features

- **Master Password Protection** — Creates or unlocks an encrypted `vault.enc` file using Argon2id (64 MiB, 3 iterations) and AES-256-GCM with authenticated headers (AAD) and atomic saves.
- **Category-Wise Organization** — Comes with default categories (`Personal`, `Work`, `Social`, `Finance`), supports adding/removing custom categories, plus **All Passwords** and **Favorites** views.
- **Full Credential Storage** — Save Title, Username/Email, Password, Website URL (with one-click open in browser), Category, Favorite flag, and multi-line Notes.
- **Light & Dark Theme** — Instant switch between custom Light and Dark palettes (available both on the lock screen and inside the app, persisted in your vault settings).
- **Built-in Password Generator & Strength Meter** — CSPRNG-backed generator (configurable length 8–64, character classes, exclude ambiguous characters) and real-time entropy-based strength indicator.
- **One-Click Copy & Search** — Instant search across titles, usernames, URLs, categories, and notes, plus one-click Copy buttons for usernames, passwords, and URLs.
- **Inactivity Auto-Lock & Memory Hygiene** — Configurable auto-lock timeout (`1`, `5`, `10`, `15`, `30` minutes, or `Never`), automatic memory zeroization (`zeroize`) of decrypted data and keys on lock, and clipboard clearing on lock when a password was copied.
- **Responsive Layout & Keyboard Shortcuts** — Adapts cleanly from wide 3-pane desktop layouts down to narrow compact windows (`460px` wide) with a collapsible sidebar drawer, plus `Ctrl+K` (Search), `Ctrl+N` (New Item), `Ctrl+S` (Save), `Ctrl+L` (Lock), `Up/Down` (Navigate), and `Esc` (Cancel/Close).

## Running & Building

```powershell
# Run in development mode
cargo run

# Build optimized standalone executable (target\release\rust-vault.exe)
cargo build --release

# Run unit tests
cargo test
```

## Portable Vault Storage

RustVault stores all encrypted data in `vault.enc` in the **same directory as the executable** (e.g. next to `target\release\rust-vault.exe`). You can move both `rust-vault.exe` and `vault.enc` together to a USB drive or another folder.
