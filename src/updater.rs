//! Automatic update checker and mandatory minimum-build enforcement.
//!
//! Fetches release metadata strictly over HTTPS (TLS 1.2+) from the hosted `update.json`
//! manifest (with automatic fallback to GitHub Raw and the GitHub Releases API).
//! Supports both optional updates (dismissible popup) and mandatory security/major-fix
//! builds (`min_required_version` / `min_required_build`) that gate app execution until
//! the user updates.

use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use serde::{Deserialize, Serialize};

/// Windows process creation flag to prevent flashing a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Primary GitHub Pages manifest URL.
pub const UPDATE_MANIFEST_PRIMARY_URL: &str = "https://udavinw.github.io/MyPassKey/update.json";
/// Fallback raw GitHub manifest URL.
pub const UPDATE_MANIFEST_FALLBACK_URL: &str =
    "https://raw.githubusercontent.com/udavinw/MyPassKey/main/docs/update.json";
/// Final fallback: official GitHub Releases API.
pub const GITHUB_LATEST_RELEASE_API_URL: &str =
    "https://api.github.com/repos/udavinw/MyPassKey/releases/latest";
/// Default releases landing page when a manifest omits a specific URL.
pub const RELEASES_PAGE_URL: &str = "https://github.com/udavinw/MyPassKey/releases";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct SemVer {
    pub major: u32,
    pub minor: u32,
    pub patch: u32,
}

impl SemVer {
    /// Parses a semantic version string such as `"1.1.0"`, `"v1.2.3"`, or `"1.2.0-beta.1"`.
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim().trim_start_matches(['v', 'V']);
        let core = trimmed.split(['-', '+']).next()?.trim();
        let mut parts = core.split('.');
        let major = parts.next()?.parse::<u32>().ok()?;
        let minor = parts.next().unwrap_or("0").parse::<u32>().ok()?;
        let patch = parts.next().unwrap_or("0").parse::<u32>().ok()?;
        Some(Self {
            major,
            minor,
            patch,
        })
    }
}

impl std::fmt::Display for SemVer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Hosted JSON update manifest (`docs/update.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct UpdateManifest {
    #[serde(default = "default_schema_version")]
    pub schema_version: u32,
    pub latest_version: String,
    #[serde(default)]
    pub latest_build: u32,
    /// Optional minimum SemVer required to run the app (blocks older builds when set).
    #[serde(default)]
    pub min_required_version: Option<String>,
    /// Optional minimum monotonic build number required to run the app.
    #[serde(default)]
    pub min_required_build: Option<u32>,
    /// Human-readable explanation shown on the mandatory update gate.
    #[serde(default)]
    pub required_reason: Option<String>,
    #[serde(default)]
    pub release_date: Option<String>,
    #[serde(default)]
    pub release_notes_url: Option<String>,
    #[serde(default)]
    pub download_url: Option<String>,
    #[serde(default)]
    pub portable_url: Option<String>,
    #[serde(default)]
    pub macos_arm64_url: Option<String>,
    #[serde(default)]
    pub macos_x64_url: Option<String>,
    #[serde(default)]
    pub linux_x64_url: Option<String>,
    #[serde(default)]
    pub installer_sha256: Option<String>,
    #[serde(default)]
    pub highlights: Vec<String>,
}

const fn default_schema_version() -> u32 {
    1
}

/// Persisted mandatory-update floor saved in `AppConfig` once discovered online so an
/// already-flagged vulnerable build cannot bypass the required update gate offline.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequiredUpdateFloor {
    pub latest_version: String,
    #[serde(default)]
    pub latest_build: u32,
    #[serde(default)]
    pub min_required_version: Option<String>,
    #[serde(default)]
    pub min_required_build: Option<u32>,
    #[serde(default)]
    pub required_reason: Option<String>,
    #[serde(default)]
    pub download_url: String,
    #[serde(default)]
    pub release_notes_url: String,
    #[serde(default)]
    pub highlights: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateUrgency {
    /// New release available; user can update now, remind later, or skip.
    Optional,
    /// Running build is below `min_required_version` or `min_required_build`; update is required to run.
    Required,
}

/// Evaluated update notification presented to the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdateInfo {
    pub latest_version: String,
    pub latest_build: u32,
    pub min_required_version: Option<String>,
    pub min_required_build: Option<u32>,
    pub urgency: UpdateUrgency,
    pub reason: Option<String>,
    pub release_date: Option<String>,
    pub download_url: String,
    pub portable_url: Option<String>,
    pub release_notes_url: String,
    pub installer_sha256: Option<String>,
    pub highlights: Vec<String>,
}

impl UpdateInfo {
    pub fn to_required_floor(&self) -> RequiredUpdateFloor {
        RequiredUpdateFloor {
            latest_version: self.latest_version.clone(),
            latest_build: self.latest_build,
            min_required_version: self.min_required_version.clone(),
            min_required_build: self.min_required_build,
            required_reason: self.reason.clone(),
            download_url: self.download_url.clone(),
            release_notes_url: self.release_notes_url.clone(),
            highlights: self.highlights.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateCheckOutcome {
    UpToDate,
    UpdateAvailable(Box<UpdateInfo>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateError {
    ToolUnavailable(String),
    Network(String),
    InvalidManifest(String),
}

impl std::fmt::Display for UpdateError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ToolUnavailable(msg) => write!(f, "HTTPS client unavailable: {msg}"),
            Self::Network(msg) => write!(f, "Update check failed: {msg}"),
            Self::InvalidManifest(msg) => write!(f, "Invalid update manifest: {msg}"),
        }
    }
}

impl std::error::Error for UpdateError {}

/// Returns `true` only for valid `https://` URLs with no control characters or whitespace.
pub fn is_safe_https_url(url: &str) -> bool {
    let trimmed = url.trim();
    trimmed.starts_with("https://")
        && trimmed.len() > "https://".len()
        && !trimmed.chars().any(|c| c.is_control() || c.is_whitespace())
}

/// Returns `true` only for `https://` URLs pointing to the official MyPassKey GitHub repository,
/// GitHub release asset CDN, or GitHub Pages site.
pub fn is_trusted_release_url(url: &str) -> bool {
    if !is_safe_https_url(url) {
        return false;
    }
    let trimmed = url.trim();
    let rest = &trimmed["https://".len()..];
    let (authority, path) = match rest.split_once('/') {
        Some((a, p)) => (a, p),
        None => (rest, ""),
    };
    if authority.is_empty() || authority.contains('@') || authority.contains('\\') {
        return false;
    }
    let host = authority.to_ascii_lowercase();
    let path_lower = path.to_ascii_lowercase();
    match host.as_str() {
        "github.com" => {
            path_lower == "udavinw/mypasskey" || path_lower.starts_with("udavinw/mypasskey/")
        }
        "objects.githubusercontent.com" | "release-assets.githubusercontent.com" => {
            !path_lower.is_empty()
        }
        "udavinw.github.io" => path_lower.starts_with("mypasskey/"),
        _ => false,
    }
}

fn sanitize_url(url: Option<&str>, fallback: &str) -> String {
    match url.map(str::trim) {
        Some(u) if is_trusted_release_url(u) => u.to_owned(),
        _ => fallback.to_owned(),
    }
}

fn select_platform_download_url(manifest: &UpdateManifest) -> Option<&str> {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        manifest
            .macos_arm64_url
            .as_deref()
            .or(manifest.macos_x64_url.as_deref())
    }
    #[cfg(all(target_os = "macos", not(target_arch = "aarch64")))]
    {
        manifest
            .macos_x64_url
            .as_deref()
            .or(manifest.macos_arm64_url.as_deref())
    }
    #[cfg(target_os = "linux")]
    {
        manifest.linux_x64_url.as_deref()
    }
    #[cfg(windows)]
    {
        manifest.download_url.as_deref()
    }
    #[cfg(not(any(windows, target_os = "macos", target_os = "linux")))]
    {
        let _ = manifest;
        None
    }
}

/// Evaluates an [`UpdateManifest`] against the running `current_version` and `current_build`.
pub fn evaluate_manifest(
    manifest: &UpdateManifest,
    current_version: &str,
    current_build: u32,
) -> Result<UpdateCheckOutcome, UpdateError> {
    let cur_ver = SemVer::parse(current_version)
        .ok_or_else(|| UpdateError::InvalidManifest("Invalid current version".to_owned()))?;
    let latest_ver = SemVer::parse(&manifest.latest_version).ok_or_else(|| {
        UpdateError::InvalidManifest(format!(
            "Invalid latest_version: {}",
            manifest.latest_version
        ))
    })?;

    let req_ver = manifest
        .min_required_version
        .as_deref()
        .and_then(SemVer::parse);
    let below_min_ver = req_ver.is_some_and(|min_v| cur_ver < min_v);
    let below_min_build = manifest
        .min_required_build
        .is_some_and(|min_b| min_b > 0 && current_build < min_b);
    let is_required = below_min_ver || below_min_build;

    let is_newer =
        cur_ver < latest_ver || (cur_ver == latest_ver && manifest.latest_build > current_build);

    if !is_required && !is_newer {
        return Ok(UpdateCheckOutcome::UpToDate);
    }

    let release_notes_url = sanitize_url(manifest.release_notes_url.as_deref(), RELEASES_PAGE_URL);
    let download_url = sanitize_url(select_platform_download_url(manifest), &release_notes_url);
    let portable_url = manifest
        .portable_url
        .as_deref()
        .map(str::trim)
        .filter(|u| is_trusted_release_url(u))
        .map(str::to_owned);

    let urgency = if is_required {
        UpdateUrgency::Required
    } else {
        UpdateUrgency::Optional
    };

    Ok(UpdateCheckOutcome::UpdateAvailable(Box::new(UpdateInfo {
        latest_version: latest_ver.to_string(),
        latest_build: manifest.latest_build,
        min_required_version: req_ver.map(|v| v.to_string()),
        min_required_build: manifest.min_required_build.filter(|&b| b > 0),
        urgency,
        reason: manifest
            .required_reason
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        release_date: manifest
            .release_date
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        download_url,
        portable_url,
        release_notes_url,
        installer_sha256: manifest
            .installer_sha256
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_owned),
        highlights: manifest.highlights.clone(),
    })))
}

/// Checks whether a persisted [`RequiredUpdateFloor`] still requires blocking the current build.
/// Returns `None` automatically once the user has upgraded to a qualifying version and build.
pub fn evaluate_persisted_floor(
    floor: &RequiredUpdateFloor,
    current_version: &str,
    current_build: u32,
) -> Option<UpdateInfo> {
    let manifest = UpdateManifest {
        schema_version: 1,
        latest_version: floor.latest_version.clone(),
        latest_build: floor.latest_build,
        min_required_version: floor.min_required_version.clone(),
        min_required_build: floor.min_required_build,
        required_reason: floor.required_reason.clone(),
        release_date: None,
        release_notes_url: Some(floor.release_notes_url.clone()),
        download_url: Some(floor.download_url.clone()),
        portable_url: None,
        macos_arm64_url: Some(floor.download_url.clone()),
        macos_x64_url: Some(floor.download_url.clone()),
        linux_x64_url: Some(floor.download_url.clone()),
        installer_sha256: None,
        highlights: floor.highlights.clone(),
    };
    match evaluate_manifest(&manifest, current_version, current_build) {
        Ok(UpdateCheckOutcome::UpdateAvailable(info))
            if info.urgency == UpdateUrgency::Required =>
        {
            Some(*info)
        }
        _ => None,
    }
}

#[derive(Debug, Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    published_at: String,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Debug, Deserialize)]
struct GitHubAsset {
    name: String,
    browser_download_url: String,
}

/// Parses a GitHub Releases API JSON response into an [`UpdateManifest`], including optional
/// `min-required-version: X.Y.Z`, `min-required-build: N`, and `build-number: N` directives
/// embedded in the release notes body.
pub fn parse_github_release_manifest(body_json: &str) -> Result<UpdateManifest, UpdateError> {
    let gh: GitHubRelease = serde_json::from_str(body_json)
        .map_err(|e| UpdateError::InvalidManifest(format!("GitHub release JSON: {e}")))?;

    let latest_version = SemVer::parse(&gh.tag_name)
        .ok_or_else(|| {
            UpdateError::InvalidManifest(format!("Unrecognized release tag: {}", gh.tag_name))
        })?
        .to_string();

    let mut download_url: Option<String> = None;
    let mut portable_url: Option<String> = None;
    let mut macos_arm64_url: Option<String> = None;
    let mut macos_x64_url: Option<String> = None;
    let mut linux_x64_url: Option<String> = None;
    for asset in &gh.assets {
        let lower = asset.name.to_ascii_lowercase();
        if lower.ends_with(".exe") && download_url.is_none() {
            download_url = Some(asset.browser_download_url.clone());
        } else if lower.contains("windows") && lower.ends_with(".zip") && portable_url.is_none() {
            portable_url = Some(asset.browser_download_url.clone());
        } else if lower.contains("macos") && lower.contains("arm64") && macos_arm64_url.is_none() {
            macos_arm64_url = Some(asset.browser_download_url.clone());
        } else if lower.contains("macos") && lower.contains("x64") && macos_x64_url.is_none() {
            macos_x64_url = Some(asset.browser_download_url.clone());
        } else if lower.contains("linux")
            && (lower.ends_with(".tar.gz") || lower.ends_with(".deb"))
            && linux_x64_url.is_none()
        {
            linux_x64_url = Some(asset.browser_download_url.clone());
        } else if lower.ends_with(".zip") && portable_url.is_none() {
            portable_url = Some(asset.browser_download_url.clone());
        }
    }

    let min_required_version = extract_directive(&gh.body, "min-required-version");
    let min_required_build =
        extract_directive(&gh.body, "min-required-build").and_then(|s| s.parse::<u32>().ok());
    let latest_build = extract_directive(&gh.body, "build-number")
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);
    let required_reason = extract_directive(&gh.body, "required-reason");

    let highlights: Vec<String> = gh
        .body
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("- ") || line.starts_with("* "))
        .map(|line| {
            line[2..]
                .trim()
                .replace("**", "")
                .chars()
                .take(140)
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .take(5)
        .collect();

    let release_date = gh.published_at.split('T').next().map(str::to_owned);

    Ok(UpdateManifest {
        schema_version: 1,
        latest_version,
        latest_build,
        min_required_version,
        min_required_build,
        required_reason,
        release_date,
        release_notes_url: Some(gh.html_url),
        download_url,
        portable_url,
        macos_arm64_url,
        macos_x64_url,
        linux_x64_url,
        installer_sha256: None,
        highlights,
    })
}

fn extract_directive(body: &str, key: &str) -> Option<String> {
    let needle = format!("{key}:");
    let lower_needle = needle.to_ascii_lowercase();
    for line in body.lines() {
        let cleaned = line
            .trim()
            .trim_start_matches("<!--")
            .trim_end_matches("-->")
            .trim();
        let lower = cleaned.to_ascii_lowercase();
        if let Some(pos) = lower.find(&lower_needle) {
            let val = cleaned[pos + needle.len()..].trim();
            if !val.is_empty() {
                return Some(val.to_owned());
            }
        }
    }
    None
}

/// Parses a JSON [`UpdateManifest`], stripping an optional leading UTF-8 BOM.
pub fn parse_update_manifest_json(raw_json: &str) -> Result<UpdateManifest, UpdateError> {
    let cleaned = raw_json.trim_start_matches('\u{feff}');
    serde_json::from_str::<UpdateManifest>(cleaned)
        .map_err(|e| UpdateError::InvalidManifest(e.to_string()))
}

/// Checks for MyPassKey updates over HTTPS (TLS 1.2+), trying the hosted `update.json` manifest
/// first and falling back cleanly to the GitHub Releases API.
pub fn check_for_updates(
    current_version: &str,
    current_build: u32,
) -> Result<UpdateCheckOutcome, UpdateError> {
    let mut last_err: Option<UpdateError> = None;

    for url in [UPDATE_MANIFEST_PRIMARY_URL, UPDATE_MANIFEST_FALLBACK_URL] {
        match fetch_https_json(url) {
            Ok(body) => match parse_update_manifest_json(&body) {
                Ok(manifest) => {
                    return evaluate_manifest(&manifest, current_version, current_build)
                }
                Err(e) => {
                    last_err = Some(e);
                }
            },
            Err(err) => {
                last_err = Some(err);
            }
        }
    }

    match fetch_https_json(GITHUB_LATEST_RELEASE_API_URL) {
        Ok(body) => {
            let manifest = parse_github_release_manifest(&body)?;
            evaluate_manifest(&manifest, current_version, current_build)
        }
        Err(err) => Err(last_err.unwrap_or(err)),
    }
}

fn fetch_https_json(url: &str) -> Result<String, UpdateError> {
    if !is_safe_https_url(url) {
        return Err(UpdateError::InvalidManifest(
            "Update URL must use https://".to_owned(),
        ));
    }

    #[cfg(windows)]
    let binary = "curl.exe";
    #[cfg(not(windows))]
    let binary = "curl";

    let mut cmd = Command::new(binary);
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--location",
        "--max-redirs",
        "3",
        "--max-time",
        "10",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--tlsv1.2",
        "-H",
        "Accept: application/vnd.github+json, application/json",
        "-H",
        "User-Agent: MyPassKey-Updater",
        url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| UpdateError::ToolUnavailable(format!("{binary}: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("HTTPS request exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(UpdateError::Network(detail));
    }

    String::from_utf8(output.stdout)
        .map_err(|e| UpdateError::InvalidManifest(format!("Non-UTF-8 response: {e}")))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn sample_manifest() -> UpdateManifest {
        UpdateManifest {
            schema_version: 1,
            latest_version: "1.2.0".to_owned(),
            latest_build: 3,
            min_required_version: Some("1.1.0".to_owned()),
            min_required_build: Some(2),
            required_reason: Some("Critical encryption fix required.".to_owned()),
            release_date: Some("2026-12-20".to_owned()),
            release_notes_url: Some("https://github.com/udavinw/MyPassKey/releases/tag/v1.2.0".to_owned()),
            download_url: Some(
                "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-Setup-1.2.0-x64.exe"
                    .to_owned(),
            ),
            portable_url: None,
            macos_arm64_url: Some(
                "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-v1.2.0-macos-arm64.dmg"
                    .to_owned(),
            ),
            macos_x64_url: Some(
                "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-v1.2.0-macos-x64.dmg"
                    .to_owned(),
            ),
            linux_x64_url: Some(
                "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-v1.2.0-linux-x64.tar.gz"
                    .to_owned(),
            ),
            installer_sha256: Some("abc123".to_owned()),
            highlights: vec!["Feature A".to_owned()],
        }
    }

    #[test]
    fn semver_parsing_and_ordering() {
        let v100 = SemVer::parse("1.0.0").unwrap();
        let v110 = SemVer::parse("v1.1.0").unwrap();
        let v111 = SemVer::parse("V1.1.1-beta.1").unwrap();
        let v200 = SemVer::parse("2.0.0").unwrap();
        assert!(v100 < v110);
        assert!(v110 < v111);
        assert!(v111 < v200);
        assert!(SemVer::parse("not-a-version").is_none());
    }

    #[test]
    fn evaluates_up_to_date_optional_and_required_updates() {
        let manifest = sample_manifest();

        // Running 1.2.0 build 3 -> up to date
        assert_eq!(
            evaluate_manifest(&manifest, "1.2.0", 3).unwrap(),
            UpdateCheckOutcome::UpToDate
        );

        // Running 1.1.0 build 2 -> meets min_required (1.1.0 / 2) -> Optional update to 1.2.0
        let opt = evaluate_manifest(&manifest, "1.1.0", 2).unwrap();
        assert!(matches!(
            opt,
            UpdateCheckOutcome::UpdateAvailable(ref info)
                if info.urgency == UpdateUrgency::Optional
                    && info.latest_version == "1.2.0"
                    && info.latest_build == 3
        ));

        // Running 1.0.0 build 1 -> below min_required_version & min_required_build -> Required!
        let req = evaluate_manifest(&manifest, "1.0.0", 1).unwrap();
        assert!(matches!(
            req,
            UpdateCheckOutcome::UpdateAvailable(ref info)
                if info.urgency == UpdateUrgency::Required
                    && info.min_required_version.as_deref() == Some("1.1.0")
                    && info.min_required_build == Some(2)
        ));

        // Running 1.1.0 build 1 -> same version as min_required_version, but build < min_required_build -> Required!
        let req_build = evaluate_manifest(&manifest, "1.1.0", 1).unwrap();
        assert!(matches!(
            req_build,
            UpdateCheckOutcome::UpdateAvailable(info) if info.urgency == UpdateUrgency::Required
        ));
    }

    #[test]
    fn persisted_required_floor_blocks_old_build_and_clears_after_upgrade() {
        let mut manifest = sample_manifest();
        manifest.min_required_version = Some("1.2.0".to_owned());
        manifest.min_required_build = Some(3);
        let outcome = evaluate_manifest(&manifest, "1.1.0", 2).unwrap();
        let info = match outcome {
            UpdateCheckOutcome::UpdateAvailable(info) => info,
            UpdateCheckOutcome::UpToDate => unreachable!(),
        };
        let floor = info.to_required_floor();

        // Old build remains blocked even offline
        assert!(evaluate_persisted_floor(&floor, "1.1.0", 2).is_some());
        // Upgraded build clears the block automatically
        assert!(evaluate_persisted_floor(&floor, "1.2.0", 3).is_none());
    }

    #[test]
    fn github_release_parser_extracts_required_build_directives_and_rejects_unsafe_urls() {
        let gh_json = r#"{
            "tag_name": "v1.2.0",
            "html_url": "https://github.com/udavinw/MyPassKey/releases/tag/v1.2.0",
            "published_at": "2026-12-20T10:00:00Z",
            "body": "<!-- build-number: 3 -->\n<!-- min-required-version: 1.2.0 -->\n<!-- min-required-build: 3 -->\n<!-- required-reason: Critical crypto patch -->\n- **Security**: Hardened key derivation\n- Fixed crash",
            "assets": [
                {"name": "MyPassKey-Setup-1.2.0-x64.exe", "browser_download_url": "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-Setup-1.2.0-x64.exe"}
            ]
        }"#;
        let parsed = parse_github_release_manifest(gh_json).unwrap();
        assert_eq!(parsed.latest_version, "1.2.0");
        assert_eq!(parsed.latest_build, 3);
        assert_eq!(parsed.min_required_version.as_deref(), Some("1.2.0"));
        assert_eq!(parsed.min_required_build, Some(3));
        assert_eq!(
            parsed.required_reason.as_deref(),
            Some("Critical crypto patch")
        );
        assert_eq!(parsed.highlights.len(), 2);

        // Non-HTTPS and untrusted third-party HTTPS URLs are rejected
        assert!(!is_safe_https_url("http://evil.example/app.exe"));
        assert!(!is_safe_https_url("file:///C:/Windows/cmd.exe"));
        assert!(is_safe_https_url("https://github.com/udavinw/MyPassKey"));
        assert!(is_trusted_release_url(
            "https://github.com/udavinw/MyPassKey/releases/download/v1.2.0/MyPassKey-Setup-1.2.0-x64.exe"
        ));
        assert!(is_trusted_release_url(
            "https://objects.githubusercontent.com/github-production-release-asset/asset.exe"
        ));
        assert!(!is_trusted_release_url(
            "https://evil.example/MyPassKey.exe"
        ));
        assert!(!is_trusted_release_url(
            "https://github.com/otheruser/MyPassKey/releases/download/v1.2.0/evil.exe"
        ));
        assert!(!is_trusted_release_url(
            "https://github.com@evil.example/udavinw/MyPassKey/releases"
        ));

        // Untrusted manifest download_url falls back to official GitHub releases page
        let mut untrusted = sample_manifest();
        untrusted.download_url = Some("https://evil.example/dropper.exe".to_owned());
        untrusted.portable_url = Some("https://evil.example/dropper.zip".to_owned());
        untrusted.macos_arm64_url = Some("https://evil.example/dropper.dmg".to_owned());
        untrusted.macos_x64_url = Some("https://evil.example/dropper.dmg".to_owned());
        untrusted.linux_x64_url = Some("https://evil.example/dropper.tar.gz".to_owned());
        let outcome = evaluate_manifest(&untrusted, "1.1.0", 2).unwrap();
        let info = match outcome {
            UpdateCheckOutcome::UpdateAvailable(i) => i,
            UpdateCheckOutcome::UpToDate => unreachable!(),
        };
        assert_eq!(
            info.download_url,
            "https://github.com/udavinw/MyPassKey/releases/tag/v1.2.0"
        );
        assert!(info.portable_url.is_none());

        // Leading UTF-8 BOM in update.json is stripped cleanly
        let bom_json =
            "\u{feff}{\"schema_version\":1,\"latest_version\":\"1.2.0\",\"latest_build\":3}";
        let parsed_bom = parse_update_manifest_json(bom_json).unwrap();
        assert_eq!(parsed_bom.latest_version, "1.2.0");
        assert_eq!(parsed_bom.latest_build, 3);
    }
}
