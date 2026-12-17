//! Cross-browser Native Messaging protocol, length-prefixed framing, URL matching,
//! and authenticated local bridge wire types for Chrome, Edge, and Firefox extensions.

use std::io::{self, Read, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use zeroize::Zeroize;

use crate::model::{normalized_url_host, ItemKind, PasswordEntry, VaultData};
use crate::storage::app_data_dir;

/// Registered Native Messaging host identifier shared by Chrome, Edge, and Firefox.
pub const NATIVE_HOST_NAME: &str = "com.mypasskey.native";
/// Deterministic Firefox add-on identifier declared in `manifest.firefox.json`.
pub const FIREFOX_EXTENSION_ID: &str = "mypasskey@udavinwijesundara.com";
/// Native host executable filename deployed beside `mypasskey.exe`.
#[cfg(windows)]
pub const NATIVE_HOST_EXE_NAME: &str = "mypasskey-native-host.exe";
#[cfg(not(windows))]
pub const NATIVE_HOST_EXE_NAME: &str = "mypasskey-native-host";

/// Maximum single Native Messaging payload size per browser specification (1 MiB).
pub const MAX_NATIVE_MESSAGE_BYTES: usize = 1024 * 1024;
/// Current protocol version spoken by the extension, native host, and desktop app.
pub const PROTOCOL_VERSION: u32 = 1;

/// Common two-label public suffixes so `a.co.uk` and `b.co.uk` never collide as the same domain.
const TWO_LABEL_PUBLIC_SUFFIXES: &[&str] = &[
    "co.uk",
    "org.uk",
    "ac.uk",
    "gov.uk",
    "me.uk",
    "net.uk",
    "com.au",
    "net.au",
    "org.au",
    "edu.au",
    "gov.au",
    "co.nz",
    "org.nz",
    "co.jp",
    "ne.jp",
    "or.jp",
    "ac.jp",
    "go.jp",
    "co.kr",
    "or.kr",
    "com.br",
    "org.br",
    "net.br",
    "com.cn",
    "net.cn",
    "org.cn",
    "com.hk",
    "com.tw",
    "com.sg",
    "com.my",
    "co.in",
    "net.in",
    "org.in",
    "co.za",
    "com.mx",
    "com.tr",
    "com.ar",
    "com.ua",
    "co.il",
    "com.pl",
    "com.es",
    "com.fr",
    "co.id",
    "com.vn",
    "com.ph",
    "co.th",
    "com.sa",
    "com.eg",
    "com.ng",
    "co.ke",
    "com.pk",
    "com.bd",
    "com.lk",
    "github.io",
    "pages.dev",
    "vercel.app",
    "netlify.app",
    "herokuapp.com",
    "appspot.com",
    "azurewebsites.net",
    "cloudfront.net",
];

/// Loopback IPC endpoint written to `%APPDATA%\MyPassKey\native_bridge.json` while enabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeEndpoint {
    pub version: u32,
    pub port: u16,
    pub token: String,
    pub pid: u32,
}

impl Zeroize for BridgeEndpoint {
    fn zeroize(&mut self) {
        self.version = 0;
        self.port = 0;
        self.token.zeroize();
        self.pid = 0;
    }
}

/// Returns `%APPDATA%\MyPassKey\native_bridge.json` (or Linux/macOS equivalent).
pub fn bridge_endpoint_path() -> Option<PathBuf> {
    app_data_dir().map(|dir| dir.join("native_bridge.json"))
}

/// Constant-time comparison of two authentication tokens.
pub fn tokens_equal_ct(expected: &str, provided: &str) -> bool {
    let a = expected.as_bytes();
    let b = provided.as_bytes();
    !a.is_empty() && a.len() == b.len() && bool::from(a.ct_eq(b))
}

/// Validates a Chromium (Chrome / Edge) 32-character extension ID (`a`..=`p`).
pub fn is_valid_chromium_extension_id(id: &str) -> bool {
    let trimmed = id.trim();
    trimmed.len() == 32 && trimmed.bytes().all(|b| matches!(b, b'a'..=b'p'))
}

/// Normalizes and deduplicates a list of valid Chromium extension IDs.
pub fn normalize_chromium_extension_ids(raw: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for item in raw {
        let lower = item.trim().to_ascii_lowercase();
        if is_valid_chromium_extension_id(&lower) && !out.contains(&lower) {
            out.push(lower);
        }
    }
    out
}

/// Wire envelope sent from `mypasskey-native-host` to the local desktop app bridge.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeWireRequest {
    pub token: String,
    pub request: ExtensionRequest,
}

/// Incoming command sent by the browser extension over Native Messaging.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ExtensionRequest {
    /// Checks whether MyPassKey is running and whether the vault is unlocked.
    Ping,
    /// Returns metadata-only login matches for `url` (never includes passwords).
    GetMatches { url: String },
    /// Fetches the full credential for `id` after re-verifying that it matches `url`.
    GetCredential { id: String, url: String },
    /// Checks whether `(url, username, password)` is already saved, needs a password update,
    /// or is a brand-new login, without mutating the vault.
    CheckSaved {
        url: String,
        username: String,
        password: String,
    },
    /// Creates a new Login entry or updates the password of an existing matching Login entry.
    SaveLogin {
        url: String,
        title: String,
        username: String,
        password: String,
    },
    /// Generates a strong password using MyPassKey's CSPRNG generator.
    GeneratePassword,
    /// Copies a matched login's password directly onto the OS clipboard inside the desktop app
    /// (excluding Windows Clipboard History and arming auto-clear) without exposing it to JS.
    CopyCredentialPassword { id: String, url: String },
    /// Copies a freshly generated secret via the desktop app's history-excluded auto-clear clipboard.
    CopySecret { secret: String, label: String },
}

impl Zeroize for ExtensionRequest {
    fn zeroize(&mut self) {
        match self {
            Self::Ping | Self::GeneratePassword => {}
            Self::GetMatches { url } => url.zeroize(),
            Self::GetCredential { id, url } | Self::CopyCredentialPassword { id, url } => {
                id.zeroize();
                url.zeroize();
            }
            Self::CopySecret { secret, label } => {
                secret.zeroize();
                label.zeroize();
            }
            Self::CheckSaved {
                url,
                username,
                password,
            } => {
                url.zeroize();
                username.zeroize();
                password.zeroize();
            }
            Self::SaveLogin {
                url,
                title,
                username,
                password,
            } => {
                url.zeroize();
                title.zeroize();
                username.zeroize();
                password.zeroize();
            }
        }
    }
}

/// Strength of URL match between the active browser tab and a saved vault login.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MatchQuality {
    ExactHost,
    SameDomain,
}

/// Metadata-only match item returned by `get_matches` (contains zero secrets).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchedCredential {
    pub id: String,
    pub title: String,
    pub username: String,
    pub url: String,
    pub category: String,
    pub favorite: bool,
    pub match_quality: MatchQuality,
}

/// Full credential returned by `get_credential` when the user triggers autofill or copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AutofillCredential {
    pub id: String,
    pub title: String,
    pub username: String,
    pub password: String,
    pub url: String,
}

impl Zeroize for AutofillCredential {
    fn zeroize(&mut self) {
        self.id.zeroize();
        self.title.zeroize();
        self.username.zeroize();
        self.password.zeroize();
        self.url.zeroize();
    }
}

/// Status returned by `check_saved` so the extension knows whether to show a Save or Update banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckSavedStatus {
    /// No active login matches this URL host + username — prompt to save new login.
    New,
    /// An active login matches this URL host + username, but with a different password — prompt to update.
    PasswordChanged,
    /// Identical URL host, username, and password are already stored — stay silent.
    AlreadySaved,
}

/// Outcome returned by `save_login`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SaveLoginOutcome {
    Created,
    Updated,
    AlreadySaved,
}

/// Structured response payload returned to the browser extension.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ResponsePayload {
    Pong {
        protocol_version: u32,
        app_version: String,
        unlocked: bool,
        vault_name: String,
    },
    Matches {
        host: String,
        matches: Vec<MatchedCredential>,
    },
    Credential {
        credential: AutofillCredential,
    },
    CheckSavedResult {
        status: CheckSavedStatus,
        host: String,
        existing_id: Option<String>,
        existing_title: Option<String>,
    },
    SaveResult {
        outcome: SaveLoginOutcome,
        id: String,
        title: String,
    },
    GeneratedPassword {
        password: String,
    },
    Copied {
        clear_seconds: u32,
    },
}

impl Zeroize for ResponsePayload {
    fn zeroize(&mut self) {
        match self {
            Self::Credential { credential } => credential.zeroize(),
            Self::GeneratedPassword { password } => password.zeroize(),
            Self::Pong { .. }
            | Self::Matches { .. }
            | Self::CheckSavedResult { .. }
            | Self::SaveResult { .. }
            | Self::Copied { .. } => {}
        }
    }
}

/// Top-level JSON response envelope sent over Native Messaging.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<ResponsePayload>,
}

impl Zeroize for ExtensionResponse {
    fn zeroize(&mut self) {
        if let Some(payload) = &mut self.data {
            payload.zeroize();
        }
    }
}

impl ExtensionResponse {
    pub fn ok(data: ResponsePayload) -> Self {
        Self {
            ok: true,
            code: None,
            error: None,
            data: Some(data),
        }
    }

    pub fn err(code: impl Into<String>, error: impl Into<String>) -> Self {
        Self {
            ok: false,
            code: Some(code.into()),
            error: Some(error.into()),
            data: None,
        }
    }
}

/// Reads a single 4-byte little-endian length-prefixed Native Messaging frame.
/// Returns `Ok(None)` cleanly on EOF before any length bytes are read.
pub fn read_native_message<R: Read>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
    let mut len_buf = [0u8; 4];
    let mut read_so_far = 0;
    while read_so_far < 4 {
        match reader.read(&mut len_buf[read_so_far..]) {
            Ok(0) => {
                if read_so_far == 0 {
                    return Ok(None);
                }
                return Err(io::Error::new(
                    io::ErrorKind::UnexpectedEof,
                    "truncated native message length prefix",
                ));
            }
            Ok(n) => read_so_far += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(e),
        }
    }

    let len = u32::from_le_bytes(len_buf) as usize;
    if len == 0 || len > MAX_NATIVE_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("invalid native message length: {len}"),
        ));
    }

    let mut payload = vec![0u8; len];
    reader.read_exact(&mut payload)?;
    Ok(Some(payload))
}

/// Writes a single 4-byte little-endian length-prefixed Native Messaging frame and flushes.
pub fn write_native_message<W: Write>(writer: &mut W, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_NATIVE_MESSAGE_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "native message exceeds 1 MiB browser limit",
        ));
    }
    let len = (payload.len() as u32).to_le_bytes();
    writer.write_all(&len)?;
    writer.write_all(payload)?;
    writer.flush()
}

/// Extracts the normalized HTTP(S) host from a browser page URL, rejecting unsafe or
/// internal schemes (`chrome://`, `edge://`, `about:`, `file://`, `javascript:`, etc.).
pub fn extract_web_host(page_url: &str) -> Option<String> {
    let trimmed = page_url.trim();
    let lower = trimmed.to_ascii_lowercase();
    if !(lower.starts_with("https://") || lower.starts_with("http://")) {
        return None;
    }
    normalized_url_host(trimmed)
}

/// Strips a `:port` suffix from a normalized host (`localhost:8080` -> `localhost`).
fn host_without_port(host: &str) -> &str {
    if host.starts_with('[') {
        // IPv6 literal like `[::1]:8080`
        host.split(']')
            .next()
            .map_or(host, |prefix| prefix.trim_start_matches('['))
    } else {
        host.split(':').next().unwrap_or(host)
    }
}

/// Extracts an approximate registrable base domain (eTLD+1) for safe subdomain matching
/// (`accounts.github.com` -> `github.com`, `login.bank.co.uk` -> `bank.co.uk`).
/// Returns `None` for IP addresses, `localhost`, single-label hosts, or bare public suffixes.
pub fn registrable_domain(normalized_host: &str) -> Option<String> {
    let bare = host_without_port(normalized_host);
    if bare.is_empty()
        || bare == "localhost"
        || bare.parse::<std::net::IpAddr>().is_ok()
        || !bare.contains('.')
    {
        return None;
    }
    let labels: Vec<&str> = bare.split('.').filter(|s| !s.is_empty()).collect();
    if labels.len() < 2 {
        return None;
    }

    let last_two = format!("{}.{}", labels[labels.len() - 2], labels[labels.len() - 1]);
    if TWO_LABEL_PUBLIC_SUFFIXES.contains(&last_two.as_str()) {
        if labels.len() < 3 {
            return None;
        }
        return Some(format!("{}.{last_two}", labels[labels.len() - 3]));
    }
    Some(last_two)
}

/// Compares a browser page host against a saved entry's URL to determine match quality.
pub fn url_match_quality(page_host: &str, saved_url: &str) -> Option<MatchQuality> {
    let saved_host = normalized_url_host(saved_url)?;
    if page_host == saved_host {
        return Some(MatchQuality::ExactHost);
    }

    // Also match when only port differs on non-localhost? No: keep localhost ports distinct!
    let page_bare = host_without_port(page_host);
    let saved_bare = host_without_port(&saved_host);
    if page_bare == "localhost" || saved_bare == "localhost" {
        return None;
    }

    if let (Some(page_dom), Some(saved_dom)) = (
        registrable_domain(page_host),
        registrable_domain(&saved_host),
    ) {
        if page_dom == saved_dom {
            return Some(MatchQuality::SameDomain);
        }
    }
    None
}

/// Returns ranked metadata-only Login matches for an HTTP(S) `page_url` (never includes secrets).
pub fn match_entries_for_url(
    data: &VaultData,
    page_url: &str,
) -> Option<(String, Vec<MatchedCredential>)> {
    let page_host = extract_web_host(page_url)?;
    let mut matches: Vec<(MatchQuality, bool, String, MatchedCredential)> = data
        .entries
        .iter()
        .filter(|e| !e.is_deleted() && e.item_kind == ItemKind::Login)
        .filter_map(|e| {
            let quality = url_match_quality(&page_host, &e.url)?;
            Some((
                quality,
                e.favorite,
                e.updated_at.clone(),
                MatchedCredential {
                    id: e.id.clone(),
                    title: e.title.clone(),
                    username: e.username.clone(),
                    url: e.url.clone(),
                    category: e.category.clone(),
                    favorite: e.favorite,
                    match_quality: quality,
                },
            ))
        })
        .collect();

    matches.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then_with(|| b.1.cmp(&a.1))
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.title.to_lowercase().cmp(&b.3.title.to_lowercase()))
    });

    Some((
        page_host,
        matches.into_iter().map(|(_, _, _, m)| m).collect(),
    ))
}

/// Resolves a specific login credential by `id`, strictly verifying that it is active and still
/// matches `page_url` before releasing the password.
pub fn resolve_credential_for_url(
    data: &VaultData,
    entry_id: &str,
    page_url: &str,
) -> Option<AutofillCredential> {
    let page_host = extract_web_host(page_url)?;
    let entry = data
        .entries
        .iter()
        .find(|e| e.id == entry_id && !e.is_deleted() && e.item_kind == ItemKind::Login)?;
    url_match_quality(&page_host, &entry.url)?;
    Some(AutofillCredential {
        id: entry.id.clone(),
        title: entry.title.clone(),
        username: entry.username.clone(),
        password: entry.password.clone(),
        url: entry.url.clone(),
    })
}

/// Checks whether a browser-submitted login is new, already saved, or has an updated password.
pub fn check_saved_login(
    data: &VaultData,
    page_url: &str,
    username: &str,
    password: &str,
) -> Option<(CheckSavedStatus, String, Option<String>, Option<String>)> {
    let page_host = extract_web_host(page_url)?;
    let user_norm = username.trim().to_lowercase();
    if password.is_empty() {
        return None;
    }

    let existing = data.entries.iter().find(|e| {
        !e.is_deleted()
            && e.item_kind == ItemKind::Login
            && e.username.trim().to_lowercase() == user_norm
            && url_match_quality(&page_host, &e.url) == Some(MatchQuality::ExactHost)
    });

    if let Some(entry) = existing {
        let same_pw = entry.password.len() == password.len()
            && bool::from(entry.password.as_bytes().ct_eq(password.as_bytes()));
        let status = if same_pw {
            CheckSavedStatus::AlreadySaved
        } else {
            CheckSavedStatus::PasswordChanged
        };
        Some((
            status,
            page_host,
            Some(entry.id.clone()),
            Some(entry.title.clone()),
        ))
    } else {
        Some((CheckSavedStatus::New, page_host, None, None))
    }
}

/// Saves a new browser login or updates the password of an existing matching login (archiving
/// the old password in `password_history` automatically).
pub fn upsert_browser_login(
    data: &mut VaultData,
    page_url: &str,
    raw_title: &str,
    username: &str,
    password: &str,
) -> Result<(SaveLoginOutcome, String, String), &'static str> {
    let Some(page_host) = extract_web_host(page_url) else {
        return Err("Only http:// and https:// URLs can be saved.");
    };
    if password.is_empty() {
        return Err("Password cannot be empty.");
    }
    let user_trimmed = username.trim();
    let user_norm = user_trimmed.to_lowercase();

    if let Some(existing) = data.entries.iter_mut().find(|e| {
        !e.is_deleted()
            && e.item_kind == ItemKind::Login
            && e.username.trim().to_lowercase() == user_norm
            && url_match_quality(&page_host, &e.url) == Some(MatchQuality::ExactHost)
    }) {
        if existing.update_password(password.to_owned()) {
            existing.touch();
            return Ok((
                SaveLoginOutcome::Updated,
                existing.id.clone(),
                existing.title.clone(),
            ));
        }
        return Ok((
            SaveLoginOutcome::AlreadySaved,
            existing.id.clone(),
            existing.title.clone(),
        ));
    }

    let title = if raw_title.trim().is_empty() {
        default_title_from_host(&page_host)
    } else {
        raw_title.trim().to_owned()
    };
    let category = data
        .categories
        .first()
        .cloned()
        .unwrap_or_else(|| "Personal".to_owned());
    let entry = PasswordEntry::new(
        title.clone(),
        user_trimmed.to_owned(),
        password.to_owned(),
        page_url.trim().to_owned(),
        category,
        String::new(),
        false,
    );
    let id = entry.id.clone();
    data.entries.push(entry);
    Ok((SaveLoginOutcome::Created, id, title))
}

fn default_title_from_host(host: &str) -> String {
    let bare = host_without_port(host);
    let primary = registrable_domain(host)
        .and_then(|d| d.split('.').next().map(str::to_owned))
        .unwrap_or_else(|| bare.to_owned());
    let mut chars = primary.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => host.to_owned(),
    }
}

/// Builds the JSON manifest content for Chromium-based browsers (Chrome & Edge).
pub fn chromium_native_manifest_json(host_exe_path: &str, extension_ids: &[String]) -> String {
    let origins: Vec<String> = normalize_chromium_extension_ids(extension_ids)
        .into_iter()
        .map(|id| format!("chrome-extension://{id}/"))
        .collect();
    let doc = serde_json::json!({
        "name": NATIVE_HOST_NAME,
        "description": "MyPassKey Native Messaging Host for Chrome and Edge",
        "path": host_exe_path,
        "type": "stdio",
        "allowed_origins": origins,
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

/// Builds the JSON manifest content for Mozilla Firefox.
pub fn firefox_native_manifest_json(host_exe_path: &str) -> String {
    let doc = serde_json::json!({
        "name": NATIVE_HOST_NAME,
        "description": "MyPassKey Native Messaging Host for Firefox",
        "path": host_exe_path,
        "type": "stdio",
        "allowed_extensions": [FIREFOX_EXTENSION_ID],
    });
    serde_json::to_string_pretty(&doc).unwrap_or_default()
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::io::Cursor;

    use super::*;

    #[test]
    fn native_message_framing_round_trips_and_validates_bounds() {
        let mut buf = Vec::new();
        let payload = br#"{"action":"ping"}"#;
        write_native_message(&mut buf, payload).unwrap();
        assert_eq!(buf.len(), 4 + payload.len());
        assert_eq!(&buf[..4], &(payload.len() as u32).to_le_bytes());

        let mut cursor = Cursor::new(buf);
        let decoded = read_native_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded, payload);
        assert_eq!(read_native_message(&mut cursor).unwrap(), None);

        // Zero-length or oversized frames are rejected
        let mut zero_cursor = Cursor::new(0u32.to_le_bytes());
        assert!(read_native_message(&mut zero_cursor).is_err());
        let mut big_cursor = Cursor::new(((MAX_NATIVE_MESSAGE_BYTES + 1) as u32).to_le_bytes());
        assert!(read_native_message(&mut big_cursor).is_err());
    }

    #[test]
    fn url_matching_ranks_exact_host_over_subdomain_and_blocks_non_http() {
        let mut vault = VaultData::default();
        let exact = PasswordEntry::new(
            "GitHub Main".into(),
            "alice@example.com".into(),
            "ExactPass#1".into(),
            "https://www.github.com/login".into(),
            "Work".into(),
            String::new(),
            false,
        );
        let sub = PasswordEntry::new(
            "GitHub Gist".into(),
            "alice@example.com".into(),
            "SubPass#2".into(),
            "https://gist.github.com".into(),
            "Work".into(),
            String::new(),
            true,
        );
        let other = PasswordEntry::new(
            "GitLab".into(),
            "alice@example.com".into(),
            "OtherPass#3".into(),
            "https://gitlab.com".into(),
            "Work".into(),
            String::new(),
            false,
        );
        let mut note = PasswordEntry::new(
            "GitHub Recovery".into(),
            String::new(),
            String::new(),
            "https://github.com".into(),
            "Work".into(),
            "codes".into(),
            false,
        );
        note.item_kind = ItemKind::SecureNote;

        let exact_id = exact.id.clone();
        let sub_id = sub.id.clone();
        let other_id = other.id.clone();
        vault.entries.extend([sub, exact, other, note]);

        // Non-HTTP(S) schemes never match
        assert!(match_entries_for_url(&vault, "chrome://settings").is_none());
        assert!(match_entries_for_url(&vault, "file:///C:/secrets.html").is_none());
        assert!(match_entries_for_url(&vault, "about:blank").is_none());

        let (host, matches) = match_entries_for_url(&vault, "https://github.com/session").unwrap();
        assert_eq!(host, "github.com");
        assert_eq!(matches.len(), 2);
        assert_eq!(matches[0].id, exact_id);
        assert_eq!(matches[0].match_quality, MatchQuality::ExactHost);
        assert_eq!(matches[1].id, sub_id);
        assert_eq!(matches[1].match_quality, MatchQuality::SameDomain);

        // Credential retrieval enforces URL match verification
        assert!(
            resolve_credential_for_url(&vault, &exact_id, "https://github.com/login").is_some()
        );
        assert!(
            resolve_credential_for_url(&vault, &other_id, "https://github.com/login").is_none()
        );
    }

    #[test]
    fn two_label_public_suffixes_do_not_cross_match() {
        assert_eq!(
            registrable_domain("login.bank.co.uk"),
            Some("bank.co.uk".to_owned())
        );
        assert_eq!(registrable_domain("co.uk"), None);
        assert_eq!(url_match_quality("a.co.uk", "https://b.co.uk"), None);
        assert_eq!(
            url_match_quality("login.bank.co.uk", "https://www.bank.co.uk"),
            Some(MatchQuality::SameDomain)
        );
        assert_eq!(
            url_match_quality("localhost:3000", "http://localhost:8080"),
            None
        );
        assert_eq!(
            url_match_quality("localhost:3000", "http://localhost:3000/login"),
            Some(MatchQuality::ExactHost)
        );
    }

    #[test]
    fn check_saved_and_upsert_browser_login_create_update_and_archive_history() {
        let mut vault = VaultData::default();
        let (st, host, _, _) = check_saved_login(
            &vault,
            "https://example.com/login",
            "user@ex.com",
            "First#123",
        )
        .unwrap();
        assert_eq!(st, CheckSavedStatus::New);
        assert_eq!(host, "example.com");

        let (outcome, id, title) = upsert_browser_login(
            &mut vault,
            "https://example.com/login",
            "",
            "user@ex.com",
            "First#123",
        )
        .unwrap();
        assert_eq!(outcome, SaveLoginOutcome::Created);
        assert_eq!(title, "Example");

        let (st2, _, ex_id, _) = check_saved_login(
            &vault,
            "https://www.example.com/signin",
            "USER@EX.COM",
            "First#123",
        )
        .unwrap();
        assert_eq!(st2, CheckSavedStatus::AlreadySaved);
        assert_eq!(ex_id.as_deref(), Some(id.as_str()));

        let (st3, _, _, _) = check_saved_login(
            &vault,
            "https://example.com/login",
            "user@ex.com",
            "Second#456",
        )
        .unwrap();
        assert_eq!(st3, CheckSavedStatus::PasswordChanged);

        let (outcome2, id2, _) = upsert_browser_login(
            &mut vault,
            "https://example.com/login",
            "Example",
            "user@ex.com",
            "Second#456",
        )
        .unwrap();
        assert_eq!(outcome2, SaveLoginOutcome::Updated);
        assert_eq!(id2, id);
        assert_eq!(vault.entries[0].password, "Second#456");
        assert_eq!(vault.entries[0].password_history.len(), 1);
        assert_eq!(vault.entries[0].password_history[0].password, "First#123");
    }

    #[test]
    fn chromium_extension_id_validation_and_manifests() {
        assert!(is_valid_chromium_extension_id(
            "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"
        ));
        assert!(!is_valid_chromium_extension_id("too-short"));
        assert!(!is_valid_chromium_extension_id(
            "zzzzzzzzzzzzzzzzzzzzzzzzzzzzzzzz"
        ));

        let manifest = chromium_native_manifest_json(
            r"C:\MyPassKey\mypasskey-native-host.exe",
            &[
                "ABCDEFGHIJKLMNOPABCDEFGHIJKLMNOP".to_owned(),
                "invalid".to_owned(),
            ],
        );
        assert!(manifest.contains("chrome-extension://abcdefghijklmnopabcdefghijklmnop/"));
        assert!(!manifest.contains("invalid"));

        let ff = firefox_native_manifest_json(r"C:\MyPassKey\mypasskey-native-host.exe");
        assert!(ff.contains(FIREFOX_EXTENSION_ID));
    }
}
