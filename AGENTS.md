---
description: Mandatory engineering, security, testing, and automated public release rules for AI agents working on MyPassKey.
---

# MyPassKey — Required Rules for AI Agents

Every AI coding agent working in this repository **MUST** follow all rules below without exception.

---

## 1. Security & Memory-Safety Invariants (Non-Negotiable)

- **Zero `unsafe` in the Core Library**: `src/lib.rs` enforces `#![forbid(unsafe_code)]`. Never weaken or bypass it.
- **Strictly Isolated Win32 / WinRT FFI**: The desktop binary (`src/main.rs`) sets `unsafe_code = "deny"` in `Cargo.toml`. All OS FFI must live inside dedicated `#[cfg(windows)] #[allow(unsafe_code)] mod win_*` submodules (e.g., `src/os_security.rs`, `src/windows_hello.rs`, `src/system_tray.rs`, `src/browser_bridge.rs`) with a `// SAFETY:` comment above every `unsafe` block and safe `#[cfg(not(windows))]` fallbacks.
- **Zero Panics in Production Code**: Never use `unwrap()`, `expect()`, `panic!()`, `dbg!()`, `todo!()`, or `unimplemented!()` outside `#[cfg(test)]` modules (enforced as deny lints in `Cargo.toml`).
- **Master Password as Root of Trust**: Never persist the master password on disk or transmit it over any network or IPC channel. Device-local quick unlock (Windows Hello + DPAPI) must remain strictly opt-in and local to `%APPDATA%\MyPassKey\hello\`.
- **Zero Plaintext Leakage & Memory Hygiene**:
  - Zeroize all in-memory secrets, passwords, keys, and buffers on drop/lock/close/delete (`zeroize::Zeroize` / `Zeroizing`).
  - Use constant-time comparisons (`subtle::ConstantTimeEq`) for key, password, and bridge token checks.
  - Persist vault files atomically (`atomic_write_bytes`) with zero plaintext metadata.
- **Strict HTTPS Only for Network Features**: Any network feature (opt-in HIBP k-Anonymity breach check in `src/breach.rs`, update checker in `src/updater.rs`) must enforce `https://` and TLS 1.2+, reject non-HTTPS URLs, and never send raw secrets.
- **100% Backward Compatibility**: Existing `v1.0.0` `.mpk` vaults, `.mpkbackup` archives, and `config.json` files must always deserialize cleanly. Every new field added to `VaultData`, `PasswordEntry`, `VaultSettings`, or `AppConfig` **must** carry `#[serde(default)]` (or `#[serde(default = "...")]`).

---

## 2. Dual-Binary & Browser Extension Rules

- **Keep Both Binaries Building**: This crate defines two binaries in `Cargo.toml`:
  1. `mypasskey` (`src/main.rs`) — desktop GUI application.
  2. `mypasskey-native-host` (`src/bin/native_host.rs`, `#![forbid(unsafe_code)]`) — lightweight Native Messaging host for Chrome, Edge, and Firefox.
- **Shared Protocol**: All Native Messaging framing, URL matching, and wire types live in `src/native_messaging.rs`. Never return passwords from bulk URL listing (`get_matches`); always re-verify the active tab URL before releasing a secret (`get_credential`).
- **Extension XSS & Isolation Hygiene**: In `browser-extension/`, never inject vault data or page text via `innerHTML` (always use `textContent` and DOM element APIs), keep in-page Save/Update banners inside a `closed` Shadow DOM, and keep `manifest.json` (Chrome/Edge) and `manifest.firefox.json` (Firefox) valid Manifest V3 JSON.

---

## 3. Mandatory Verification Before Every Commit

Before finishing any change or creating a commit, **always** run and pass all checks with zero warnings:

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --bins
```

- Every new feature, security control, or bug fix **must** include unit tests and/or an end-to-end encrypted integration test in `tests/vault_lifecycle.rs`.
- Never commit generated build artifacts or private user files (`target/`, `dist/`, `*.mpk`, `*.mpkbackup`, `*.tmp`).

---

## 4. Automated Public Release & Required-Build Rules (GitHub Actions)

Pushes to `main` trigger [`.github/workflows/release.yml`](.github/workflows/release.yml), which automatically verifies, builds, packages (`scripts/package-release.ps1`), updates `docs/update.json` + `docs/index.html`, tags `v<version>`, and publishes a **public GitHub Release** with the Windows Setup Installer, Portable ZIP, and `SHA256SUMS.txt`.

### Commit Message & Version Contract
Agents **must** use Conventional Commits on `main`:

| Commit Prefix / Marker | Release Action on Push to `main` |
| --- | --- |
| `fix:` / `perf:` / `refactor:` | Auto-bumps **patch** version + increments `APP_BUILD_NUMBER` (+1) and publishes a public release |
| `feat:` | Auto-bumps **minor** version + increments `APP_BUILD_NUMBER` (+1) and publishes a public release |
| `feat!:` / `fix!:` / `BREAKING CHANGE:` | Auto-bumps **major** version + increments `APP_BUILD_NUMBER` (+1), **marks as Required Build**, and publishes a public release |
| `security:` or `[required-update]` in commit body | Publishes a public release **and raises `min_required_version` & `min_required_build`** in `docs/update.json` so older installs are blocked by the Required Update Gate |
| `docs:` / `chore:` / `ci:` / `test:` / `style:` / `[no-release]` | Runs full CI verification **without** cutting a new public release |

### Rules for Manual Version Bumps & Mandatory Fixes
- If you bump the version manually before pushing (instead of letting CI auto-bump), keep all of the following in sync:
  1. `Cargo.toml` — `version = "X.Y.Z"`
  2. `src/lib.rs` — `pub const APP_BUILD_NUMBER: u32 = N;` (strictly monotonic `+1` per release)
  3. `installer/MyPassKey.iss` — `#define MyAppVersion "X.Y.Z"`
  4. `CHANGELOG.md` — move entries under `## [X.Y.Z] — YYYY-MM-DD (Build N)`
- **When fixing a critical vulnerability, crypto bug, or breaking vault/security issue**:
  - Always include `security:` or `[required-update]` in the commit message (or raise `min_required_version` and `min_required_build` with a clear `required_reason` in `docs/update.json`) so older builds cannot run until updated.
- Never alter `chore(release):` / `[skip ci]` anti-loop guards in `.github/workflows/release.yml`.
- Never manually push broken tags or force-push `main`.
