# MyPassKey — Security & Bug Audit Report

Comprehensive defensive review of the **MyPassKey** desktop application (`mypasskey`), Native Messaging host (`mypasskey-native-host`), Chrome/Edge/Firefox browser extension (`browser-extension/`), auto-updater, and GitHub Actions release pipeline.

- **Audited Version:** `v1.1.0` (Build `2`)
- **Audit Date:** 2026-12-17
- **Scope:** Cryptography, OS/Win32 FFI, clipboard/memory hygiene, local IPC bridge, browser extension, auto-updater, desktop UI lifecycle, and CI/CD release automation.

---

## Summary Table

| ID | Severity | Component | Title | Status |
| --- | --- | --- | --- | --- |
| SEC-01 | High | Desktop (`src/browser.rs`) | Arbitrary URI scheme & custom executable launch via saved URLs | Open |
| SEC-02 | High | Desktop (`src/ui/mod.rs`) | Copied passwords leak to Windows Clipboard History (`Win+V`) & Cloud Sync | Open |
| BUG-01 | Critical | Extension (`background.js`, `content.js`, `popup.js`) | Firefox `browser.*` API broken by extra callback arguments | Open |
| SEC-03 | High | CI/CD (`.github/workflows/release.yml`) | `cargo generate-lockfile` upgrades untested dependencies after tests pass | Open |
| SEC-04 | High | CI/CD (`.github/workflows/release.yml`) | PowerShell string interpolation risk & scoped `security(scope):` regex bug | Open |
| SEC-05 | Medium | Extension (`background.js`, `content.js`, `popup.js`) | Cross-site Save banner leak, broad click capture, sender validation & clipboard auto-clear | Open |
| SEC-06 | Medium | Desktop (`src/updater.rs`) | Updater allows arbitrary `https://` download hosts & lacks manifest signature verification | Open |
| SEC-07 | Medium | Desktop (`src/windows_hello.rs`, `src/browser_bridge.rs`) | Same-user local process threat model (DPAPI + local bridge token) & Unix file permissions | Open |
| BUG-02 | Medium | Desktop (`src/browser_bridge.rs`) | Single-threaded loopback accept loop allows 4s local blocking DoS | Open |
| BUG-03 | Medium | Desktop (`src/ui/mod.rs`) | Required Update Gate during blocking crypto task leaves session unlocked; close-to-tray hides gate | Open |
| SEC-08 | Medium | Desktop (`src/breach.rs`, `src/ui/mod.rs`) | Unzeroized temporary password buffers in SHA-1 & UI generator preview | Open |
| BUG-04 | Low | Desktop (`src/ui/mod.rs`, `src/password_gen.rs`) | `VaultHealth::compute` recomputes full `zxcvbn` + linear wordlist scan on every UI frame | Open |
| BUG-05 | Low | Desktop (`src/ui/mod.rs`, `src/storage.rs`) | Clipboard wipe asymmetry, tray heartbeat omission, startup floor persistence & non-atomic `config.json` | Open |
| BUG-06 | Low | Extension (`manifest*.json`, `background.js`) | Unused `storage` permission, ephemeral MV3 `pendingSaves`, unhandled `tabs.sendMessage` promise | Open |

---

## 1. High-Severity Security Risks & Critical Bugs

### - [ ] SEC-01 — Arbitrary URI Scheme & Command Launch via Saved URLs (Desktop · High)
- **Location:** [`src/browser.rs`](src/browser.rs#L105-L148) (`open_url_in_browser`)
- **Finding:** Any URL containing `://` is passed directly to `open::that(&url)` (Win32 `ShellExecuteW`) or a browser executable without enforcing `http://` / `https://`. A crafted entry (for example, inside an untrusted `.mpk` vault or imported backup) containing `file://`, `ms-msdt://`, `search-ms://`, or another OS URI handler can invoke local shell handlers when clicked. In addition, `BrowserChoice::Custom(custom_path)` executes whatever binary path is stored inside `VaultSettings.preferred_browser` when opening an untrusted `.mpk` file.
- **Recommended Fix:**
  - Allow only `http://` and `https://` schemes (case-insensitive) in `open_url_in_browser`, rejecting all other schemes and control characters.
  - Move `Custom` browser paths strictly into local `AppConfig` (not synced/loaded from untrusted `.mpk` vault settings) or require explicit user confirmation before launching a custom binary path from a newly opened vault.

### - [ ] SEC-02 — Copied Passwords Leak to Windows Clipboard History (`Win+V`) & Cloud Clipboard (Desktop · High)
- **Location:** [`src/ui/mod.rs`](src/ui/mod.rs#L1133-L1191) (`copy_to_clipboard`)
- **Finding:** Copying via `arboard::Clipboard::set_text` sets only plain text and omits Windows privacy clipboard formats (`ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory = 0`, `CanUploadToCloudClipboard = 0`). On Windows 10/11 systems with Clipboard History or Cloud Sync enabled, Windows persists copied secrets even after MyPassKey wipes the clipboard after 30 seconds.
- **Recommended Fix:**
  - Add an isolated Win32 clipboard helper (inside `src/os_security.rs` `#[cfg(windows)] mod win_ffi`) that sets `CF_UNICODETEXT` together with `ExcludeClipboardContentFromMonitorProcessing`, `CanIncludeInClipboardHistory` (`DWORD = 0`), and `CanUploadToCloudClipboard` (`DWORD = 0`) whenever `is_secret == true`.

### - [ ] BUG-01 — Firefox Extension Broken on All WebExtension API Calls (Extension · Critical)
- **Location:**
  - [`browser-extension/background.js`](browser-extension/background.js#L6-L33) (`sendNative`)
  - [`browser-extension/content.js`](browser-extension/content.js#L108-L118) (`sendRuntimeMessage`)
  - [`browser-extension/popup.js`](browser-extension/popup.js#L54-L86) (`sendBg`, `sendTab`, `queryActiveTab`)
- **Finding:** All three scripts select `const api = globalThis.browser ?? globalThis.chrome;` and then pass callback arguments to `runtime.sendNativeMessage(host, payload, cb)`, `runtime.sendMessage(msg, cb)`, `tabs.sendMessage(tabId, msg, cb)`, and `tabs.query(q, cb)`. Firefox's Promise-based `browser.*` API rejects extra callback arguments with `TypeError: Incorrect argument types`, causing every native messaging call and popup action to fail on Firefox.
- **Recommended Fix:**
  - Detect the Promise-based namespace explicitly (`const usePromises = typeof globalThis.browser !== "undefined";`) and call the 1-arg/2-arg Promise signatures on Firefox, reserving callback wrappers strictly for Chromium's `chrome.*` namespace.

### - [ ] SEC-03 — CI Runs `cargo generate-lockfile` After Tests, Pulling Untested Crate Versions (CI/CD · High)
- **Location:** [`.github/workflows/release.yml`](.github/workflows/release.yml#L168-L174)
- **Finding:** During auto-bumped releases, `cargo generate-lockfile` runs **after** `cargo clippy` and `cargo test`, right before `cargo build --release --bins`. `cargo generate-lockfile` re-resolves and upgrades all third-party crates in `Cargo.lock` to the latest semver-compatible versions on crates.io, so the published binary can ship with untested or compromised dependency updates.
- **Recommended Fix:**
  - Replace `cargo generate-lockfile` with `cargo update --workspace` (or `cargo metadata --format-version 1 > $null`) so only `mypasskey`'s own version entry in `Cargo.lock` updates, and build with `cargo build --release --locked --bins`.

### - [ ] SEC-04 — CI PowerShell Interpolation Risk & Scoped `security(scope):` Regex Bug (CI/CD · High)
- **Location:** [`.github/workflows/release.yml`](.github/workflows/release.yml#L106), [L156](.github/workflows/release.yml#L156), [L202-L204](.github/workflows/release.yml#L202-L204)
- **Finding:**
  1. `${{ inputs.required_reason }}` and `${{ steps.plan.outputs.required_reason }}` are interpolated directly into double-quoted PowerShell strings in a `contents: write` job. Quotes, backticks, or `$()` subexpressions in manual dispatch inputs can break the workflow or execute unintended PowerShell expressions.
  2. Line 156 checks `$commitSubject -match '^(security|[a-z]+(\([^)]+\))?!):'`, which fails to match scoped security commits such as `security(crypto): ...`, silently skipping the mandatory Required Build flag.
- **Recommended Fix:**
  - Pass `required_reason` exclusively via step `env:` blocks (`$env:REQUIRED_REASON`) instead of `${{ ... }}` inside script bodies.
  - Update the regex to `^(security(\([^)]+\))?|[a-z]+(\([^)]+\))?!):`.

---

## 2. Medium-Severity Security Risks & Bugs

### - [ ] SEC-05 — Extension Cross-Site Banner Leak, Broad Click Capture, Sender Trust & Clipboard Auto-Clear (Extension · Medium)
- **Location:**
  - [`browser-extension/background.js`](browser-extension/background.js#L108-L131), [L144-L289](browser-extension/background.js#L144-L289)
  - [`browser-extension/content.js`](browser-extension/content.js#L372-L386)
  - [`browser-extension/popup.js`](browser-extension/popup.js#L88-L95), [L179-L191](browser-extension/popup.js#L179-L191)
- **Findings:**
  1. **Cross-site banner leak:** `tabs.onUpdated` re-displays the "Save login?" banner for up to 2 minutes without checking whether the tab's new URL matches `pending.host` (or its registrable domain). Navigating from `siteA.com` to `siteB.com` in the same tab renders `siteA`'s username banner on `siteB`.
  2. **Overly broad click capture:** Clicking *any* `button` or `[role="button"]` near a non-empty password input (e.g., a "Show password" eye toggle or "Generate" button) prematurely triggers `captureLoginAttempt`.
  3. **Message sender & URL validation:** `background.js` accepts `get_credential`, `get_matches`, and `save_login_direct` from any sender without verifying `!sender.tab` (only the popup needs them), and prefers `msg.url` over browser-trusted `sender.tab.url` in `login_submitted`.
  4. **No clipboard auto-clear on extension copy:** Clicking `Pass` or `Copy` in `popup.js` writes to the clipboard via `navigator.clipboard.writeText` with no 30-second auto-clear.
- **Recommended Fix:**
  - Verify same-host/same-domain on `tabs.onUpdated` and clear `pendingSaves` on cross-site navigation.
  - Ignore non-submit buttons (`type="button"` / toggle / visibility controls) unless they match login/submit semantics or the form submits/navigates.
  - Reject `get_credential`, `get_matches`, and `save_login_direct` when `sender.tab` is defined, and prefer `sender.tab.url` in `login_submitted`.
  - Add a timed clipboard clear (or route secret copy through the desktop app's auto-clearing clipboard helper).

### - [ ] SEC-06 — Updater Allows Arbitrary `https://` Download Hosts & Lacks Manifest Signature Verification (Desktop · Medium)
- **Location:** [`src/updater.rs`](src/updater.rs#L183-L195), [L420-L435](src/updater.rs#L420-L435)
- **Finding:**
  1. `is_safe_https_url` accepts *any* `https://` domain for `download_url`, `portable_url`, and `release_notes_url`.
  2. `update.json` integrity relies solely on TLS to GitHub Pages / GitHub Raw without cryptographic signature verification.
  3. `check_for_updates` does not strip an optional UTF-8 BOM (`\u{feff}`) before calling `serde_json::from_str`.
- **Recommended Fix:**
  - Restrict `download_url`, `portable_url`, and `release_notes_url` to an explicit origin/path allowlist (`https://github.com/udavinw/MyPassKey/` and `https://objects.githubusercontent.com/`).
  - Strip leading `\u{feff}` before JSON deserialization.
  - Consider signing `update.json` with an offline Ed25519 key and verifying the signature inside `src/updater.rs`.

### - [ ] SEC-07 — Same-User Local Process Threat Model (Windows Hello DPAPI & Local Bridge) + Unix Permissions (Desktop · Medium)
- **Location:** [`src/windows_hello.rs`](src/windows_hello.rs#L542-L660), [`src/browser_bridge.rs`](src/browser_bridge.rs#L63-L86)
- **Finding:**
  1. **Windows Hello DPAPI:** The `.mpkhello` envelope uses `CRYPTPROTECT_UI_FORBIDDEN` with entropy computed from the vault path + a plaintext `salt_hex` stored in the same JSON file. Because Windows Hello (`UserConsentVerifier`) is enforced in-process rather than binding the key to a TPM-backed CNG / `KeyCredentialManager` key, another process running as the same Windows user can invoke `CryptUnprotectData` directly without passing through Windows Hello.
  2. **Local IPC bridge token:** Similarly, any same-user local process can read `%APPDATA%\MyPassKey\native_bridge.json` and query the unlocked vault over `127.0.0.1`.
  3. **Unix file modes:** On non-Windows targets, `fs::write` uses the process umask (typically `0644`), which would make `native_bridge.json`'s 256-bit bearer token readable by other local users.
- **Recommended Fix:**
  - Clearly document the same-user local-process threat model in the Settings UI and security documentation.
  - Set `0600` permissions on Unix for `native_bridge.json`, `config.json`, and `.mpkhello`.
  - For future hardening, evaluate WinRT `KeyCredentialManager` / TPM-bound keys for Windows Hello and a per-session challenge-response pairing flow for the browser extension.

### - [ ] BUG-02 — Single-Threaded Local Loopback Bridge Blocking DoS (Desktop · Medium)
- **Location:** [`src/browser_bridge.rs`](src/browser_bridge.rs#L156-L180)
- **Finding:** `run_bridge_loop` processes accepted TCP connections sequentially on a single thread with a 4-second read/write timeout. Any slow or stalled local connection blocks all other extension requests for up to 4 seconds.
- **Recommended Fix:**
  - Dispatch each accepted loopback connection to a bounded thread/worker pool (e.g., max 4 concurrent handlers with strict timeouts).

### - [ ] BUG-03 — Required Update Gate Edge Cases (Session Lock & Close-to-Tray) (Desktop · Medium)
- **Location:** [`src/ui/mod.rs`](src/ui/mod.rs#L2831-L2841), [L2350-L2361](src/ui/mod.rs#L2350-L2361)
- **Finding:**
  1. If `UpdateUrgency::Required` arrives while `has_blocking_crypto_task()` is `true` (e.g., export/rekey in progress), `self.lock_vault(None)` is skipped and `self.deferred_os_lock` is never set—leaving the decrypted session in RAM behind the Required Update Gate once the task completes.
  2. When `close_to_tray` is enabled and `required_update_block` is active, clicking the window `×` button hides the blocked app to the tray instead of exiting.
- **Recommended Fix:**
  - Set `self.deferred_os_lock = Some("Auto-locked for required security update")` when a required update arrives during a blocking crypto task.
  - Skip close-to-tray interception whenever `self.required_update_block.is_some()`.

### - [ ] SEC-08 — Unzeroized Temporary Password Buffers in SHA-1 & UI State (Desktop · Medium)
- **Location:** [`src/breach.rs`](src/breach.rs#L171-L229), [`src/ui/mod.rs`](src/ui/mod.rs#L2549-L2600), [L3649-L3666](src/ui/mod.rs#L3649-L3666)
- **Finding:**
  1. `sha1_digest` allocates `let mut padded = data.to_vec();` (raw password bytes) and expands them into `w: [u32; 80]` without zeroizing `padded`, `w`, or `out` before returning.
  2. `PasswordHashQuery` does not implement `ZeroizeOnDrop`.
  3. `PasswordManagerApp::generated_preview` is never zeroized in `lock_vault` or `Drop`.
- **Recommended Fix:**
  - Call `.zeroize()` on `padded`, `w`, and `out` before returning from `sha1_digest`.
  - Implement `Drop` / `ZeroizeOnDrop` on `PasswordHashQuery`.
  - Zeroize `generated_preview` in both `lock_vault` and `Drop`.

---

## 3. Low-Severity Bugs, Performance & Polish

### - [ ] BUG-04 — `VaultHealth::compute` Recomputes Full `zxcvbn` Analysis on Every UI Frame (Desktop · Low / Perf)
- **Location:** [`src/ui/mod.rs`](src/ui/mod.rs#L3481-L3483), [`src/password_gen.rs`](src/password_gen.rs#L648-L650)
- **Finding:** `VaultHealth::compute` executes inside `render_main_workspace` on every single frame (up to 60 FPS during animations/hovers), performing full Viterbi DP pattern matching and linear `WORDLIST.contains(&word)` scans across every entry in the vault. On large vaults (200+ entries), this causes avoidable CPU spikes and UI frame drops.
- **Recommended Fix:**
  - Cache `VaultHealth` behind a vault revision counter (recomputing only when entries or `breach_counts` mutate).
  - Keep `WORDLIST` sorted and use `WORDLIST.binary_search(&word).is_ok()` instead of linear `.contains()`.

### - [ ] BUG-05 — Minor Desktop Lifecycle & Persistence Gaps (Desktop · Low)
- **Locations:**
  - **Clipboard wipe asymmetry ([`src/ui/mod.rs`](src/ui/mod.rs#L2592-L2595), [L3658-L3664](src/ui/mod.rs#L3658-L3664)):** `lock_vault` unconditionally clears the clipboard even if the user already copied unrelated text, while `Drop` skips clearing if `clipboard_clear_seconds == 0`. Track `last_copied_secret: Option<Zeroizing<String>>` independently of the timer so both `lock_vault` and `Drop` clear only when the clipboard still contains the copied secret.
  - **Tray heartbeat omits `pending_update_check` ([`src/ui/mod.rs`](src/ui/mod.rs#L2412-L2422)):** Add `self.pending_update_check.is_some()` to `needs_background_tick` so update checks complete even if the window is minimized to the tray.
  - **Cleared `required_update_floor` not persisted at startup ([`src/ui/mod.rs`](src/ui/mod.rs#L702-L705)):** Persist `AppConfig` immediately after clearing an outdated floor on upgrade.
  - **Non-atomic `config.json` writes ([`src/storage.rs`](src/storage.rs#L156-L166)):** Switch `save_app_config` from `fs::write` to `atomic_write_bytes`.
  - **Crypto pepper documentation note ([`src/crypto.rs`](src/crypto.rs)):** `APP_SECRET_PEPPER` and `BACKUP_SECRET_PEPPER` provide domain separation (good), not secrecy in an open-source binary—cryptographic strength properly derives from the user's master password + Argon2id + AES-256-GCM.

### - [ ] BUG-06 — Minor Browser Extension Hygiene & MV3 Resilience (Extension · Low)
- **Locations:**
  - **Unused `"storage"` permission** in [`browser-extension/manifest.json`](browser-extension/manifest.json#L16) and [`browser-extension/manifest.firefox.json`](browser-extension/manifest.firefox.json#L16) — remove for least privilege (unless migrating `pendingSaves` to `chrome.storage.session`).
  - **MV3 ephemeral `pendingSaves`** in [`browser-extension/background.js`](browser-extension/background.js#L11) — if the MV3 service worker suspends during a slow SSO redirect, in-memory `pendingSaves` entries are lost.
  - **Unhandled promise rejection** on `api.tabs.sendMessage(...)` in [`browser-extension/background.js`](browser-extension/background.js#L115) when a tab has no content script — attach `.catch(() => {})`.

---

## 4. Verified Strong Controls (Passed Audit)

- **Core Vault Cryptography ([`src/crypto.rs`](src/crypto.rs)):** Argon2id (`64 MiB`, `t=3`, `p=1`) + AES-256-GCM with the full binary header bound as AAD, fresh OS CSPRNG salts and nonces, strict version/length checks, and `#![forbid(unsafe_code)]` across the entire library crate and `mypasskey-native-host`.
- **Atomic Vault Persistence ([`src/storage.rs`](src/storage.rs#L435-L478)):** Write-to-temp, `sync_all`, and backup-and-rename swap prevents partial/corrupt `.mpk` writes on crash.
- **Extension XSS & Credential Isolation:** Zero `innerHTML` usage, `closed` Shadow DOM for in-page Save/Update banners, metadata-only `get_matches`, and strict active-tab URL re-verification + two-label public suffix matching on `get_credential`.
- **Win32 FFI Isolation:** All `unsafe` blocks are confined to dedicated `#[cfg(windows)]` submodules with `// SAFETY:` comments, DPAPI plaintext buffer zeroing (`write_bytes(0)`) before `LocalFree`, and `catch_unwind` guards inside Win32 `WndProc` callbacks.
