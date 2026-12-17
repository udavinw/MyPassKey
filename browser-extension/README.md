# MyPassKey Browser Extension (Chrome, Edge & Firefox)

Connects Google Chrome, Microsoft Edge, and Mozilla Firefox directly to your local **MyPassKey** desktop app via **Native Messaging** for:

- **URL Matching** — exact-host and registrable-domain matching (never leaks credentials across unrelated sites or `chrome://` / `file://` pages).
- **One-Click Autofill & Copy** — framework-safe autofill for standard HTML forms and React/Vue/Angular SPAs.
- **Save & Update Login Prompts** — closed Shadow-DOM prompt banner on form submission that saves new logins or updates passwords (archiving the old password in password history).
- **CSPRNG Password Generator** — generates strong passwords directly from MyPassKey.

## Security Model

- `mypasskey-native-host` bridges browser Native Messaging (`stdin`/`stdout`) to MyPassKey's local loopback (`127.0.0.1`) server authenticated with a fresh per-session 256-bit random token verified in constant time.
- **Zero plaintext when locked**: while MyPassKey is locked, the extension cannot read or save any credentials.
- `get_matches` returns metadata only; passwords are only released on explicit `Fill` / `Pass` clicks after re-verifying the active tab URL.

## Setup Instructions

### 1. Build Both Binaries
Make sure both `mypasskey.exe` and `mypasskey-native-host.exe` are built in the same folder:

```powershell
cargo build --release
```

### 2. Install the Extension in Your Browser

#### Google Chrome / Microsoft Edge
1. Open `chrome://extensions` (or `edge://extensions`).
2. Enable **Developer mode**.
3. Click **Load unpacked** and select this `browser-extension/` folder.
4. Copy the 32-letter **Extension ID** shown on the MyPassKey card.

#### Mozilla Firefox
1. In `browser-extension/`, use `manifest.firefox.json` (or copy it over `manifest.json` for a Firefox package — it sets the deterministic gecko ID `mypasskey@udavinwijesundara.com`).
2. Open `about:debugging#/runtime/this-firefox`.
3. Click **Load Temporary Add-on…** and select `manifest.firefox.json` (or `manifest.json` on Firefox 121+).

### 3. Register Native Messaging inside MyPassKey
1. Open **MyPassKey** → **Settings** → **Browser extension (Native Messaging)**.
2. *(Chrome / Edge only)* Paste your 32-letter Extension ID and click **Add**. *(Firefox works automatically.)*
3. Click **Register for Chrome, Edge & Firefox**.

No administrator/UAC elevation is required — manifests are registered under `HKEY_CURRENT_USER`.
