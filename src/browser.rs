//! Cross-platform browser detection and URL launching in the user's selected browser.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserError {
    EmptyUrl,
    UnsupportedScheme(String),
    InvalidUrl(String),
    EmptyCustomPath,
    NotInstalled(String),
    LaunchFailed(String),
}

impl std::fmt::Display for BrowserError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyUrl => write!(f, "URL is empty."),
            Self::UnsupportedScheme(scheme) => write!(
                f,
                "Blocked unsupported URL scheme '{scheme}'. Only http:// and https:// URLs can be opened."
            ),
            Self::InvalidUrl(msg) => write!(f, "Invalid URL: {msg}"),
            Self::EmptyCustomPath => write!(f, "Custom browser executable path is empty."),
            Self::NotInstalled(name) => write!(
                f,
                "{name} was not found on this PC. Choose another browser in the toolbar or Settings."
            ),
            Self::LaunchFailed(msg) => write!(f, "{msg}"),
        }
    }
}

impl std::error::Error for BrowserError {}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum BrowserChoice {
    #[default]
    SystemDefault,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
    Custom(String),
}

impl BrowserChoice {
    pub fn label(&self) -> String {
        match self {
            Self::SystemDefault => "System Default".to_owned(),
            Self::Chrome => "Google Chrome".to_owned(),
            Self::Edge => "Microsoft Edge".to_owned(),
            Self::Firefox => "Mozilla Firefox".to_owned(),
            Self::Brave => "Brave".to_owned(),
            Self::Opera => "Opera".to_owned(),
            Self::Vivaldi => "Vivaldi".to_owned(),
            Self::Custom(path) => {
                let name = Path::new(path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Custom Browser");
                format!("Custom ({name})")
            }
        }
    }

    pub fn short_label(&self) -> String {
        match self {
            Self::SystemDefault => "Default".to_owned(),
            Self::Chrome => "Chrome".to_owned(),
            Self::Edge => "Edge".to_owned(),
            Self::Firefox => "Firefox".to_owned(),
            Self::Brave => "Brave".to_owned(),
            Self::Opera => "Opera".to_owned(),
            Self::Vivaldi => "Vivaldi".to_owned(),
            Self::Custom(path) => Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Custom")
                .to_owned(),
        }
    }
}

/// Returns `SystemDefault` plus all detected installed browsers on this machine.
pub fn detect_installed_browsers() -> Vec<BrowserChoice> {
    let mut list = vec![BrowserChoice::SystemDefault];
    let candidates = [
        BrowserChoice::Chrome,
        BrowserChoice::Edge,
        BrowserChoice::Firefox,
        BrowserChoice::Brave,
        BrowserChoice::Opera,
        BrowserChoice::Vivaldi,
    ];
    for browser in candidates {
        if find_browser_executable(&browser).is_some() {
            list.push(browser);
        }
    }
    list
}

/// Validates and normalizes a URL string, allowing strictly `http://` and `https://` URLs.
///
/// Rejects arbitrary OS URI handlers (`file://`, `ms-msdt://`, `javascript:`, `data:`, etc.),
/// control characters, and flag-like strings so opening a saved URL can never invoke shell
/// commands or inject browser CLI arguments.
pub fn sanitize_openable_url(raw_url: &str) -> Result<String, BrowserError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(BrowserError::EmptyUrl);
    }
    if trimmed.chars().any(char::is_control) {
        return Err(BrowserError::InvalidUrl(
            "URL contains control characters.".to_owned(),
        ));
    }

    let normalized = if let Some(idx) = trimmed.find("://") {
        let scheme = trimmed[..idx].to_ascii_lowercase();
        if scheme != "http" && scheme != "https" {
            return Err(BrowserError::UnsupportedScheme(scheme));
        }
        let rest = &trimmed[idx + 3..];
        let host_part = rest.split(['/', '?', '#']).next().unwrap_or("");
        if host_part.is_empty() || host_part.starts_with('-') {
            return Err(BrowserError::InvalidUrl(
                "Missing or invalid host.".to_owned(),
            ));
        }
        trimmed.to_owned()
    } else {
        if trimmed.starts_with('-') || trimmed.starts_with('/') || trimmed.starts_with('\\') {
            return Err(BrowserError::InvalidUrl(
                "Relative paths and CLI flags cannot be opened as web URLs.".to_owned(),
            ));
        }
        // Reject scheme-without-slashes forms such as `javascript:alert(1)`, `mailto:a@b`,
        // `data:text/html,...`, or `file:C:\...` while still allowing `localhost:8080/login`.
        let authority = trimmed.split(['/', '?', '#']).next().unwrap_or("");
        if !authority.starts_with('[') {
            if let Some((before_colon, after_colon)) = authority.split_once(':') {
                let is_numeric_port =
                    !after_colon.is_empty() && after_colon.bytes().all(|b| b.is_ascii_digit());
                if !is_numeric_port {
                    let scheme = before_colon.to_ascii_lowercase();
                    return Err(BrowserError::UnsupportedScheme(if scheme.is_empty() {
                        ":".to_owned()
                    } else {
                        scheme
                    }));
                }
            }
        }
        if authority.is_empty() {
            return Err(BrowserError::InvalidUrl("Missing host.".to_owned()));
        }
        format!("https://{trimmed}")
    };

    Ok(normalized)
}

/// Normalizes a URL string (allowing strictly `http://` / `https://`) and opens it in `choice`.
pub fn open_url_in_browser(raw_url: &str, choice: &BrowserChoice) -> Result<(), BrowserError> {
    let url = sanitize_openable_url(raw_url)?;

    match choice {
        BrowserChoice::SystemDefault => open::that(&url)
            .map_err(|e| BrowserError::LaunchFailed(format!("Could not open URL: {e}"))),
        BrowserChoice::Custom(custom_path) => {
            let exe = custom_path.trim().trim_matches('"');
            if exe.is_empty() {
                return Err(BrowserError::EmptyCustomPath);
            }
            if !Path::new(exe).is_file() {
                return Err(BrowserError::NotInstalled(format!(
                    "Custom browser ({exe})"
                )));
            }
            Command::new(exe)
                .arg(&url)
                .spawn()
                .map(|_| ())
                .map_err(|e| {
                    BrowserError::LaunchFailed(format!(
                        "Failed to launch custom browser '{exe}': {e}"
                    ))
                })
        }
        named => {
            let Some(exe) = find_browser_executable(named) else {
                return Err(BrowserError::NotInstalled(named.label()));
            };
            Command::new(&exe)
                .arg(&url)
                .spawn()
                .map(|_| ())
                .map_err(|e| {
                    BrowserError::LaunchFailed(format!("Failed to launch {}: {e}", named.label()))
                })
        }
    }
}

pub fn find_browser_executable(choice: &BrowserChoice) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let pf = std::env::var("PROGRAMFILES").unwrap_or_else(|_| r"C:\Program Files".into());
        let pf86 =
            std::env::var("PROGRAMFILES(X86)").unwrap_or_else(|_| r"C:\Program Files (x86)".into());
        let local = std::env::var("LOCALAPPDATA").unwrap_or_default();

        let candidates: Vec<PathBuf> = match choice {
            BrowserChoice::Chrome => vec![
                PathBuf::from(&pf).join(r"Google\Chrome\Application\chrome.exe"),
                PathBuf::from(&pf86).join(r"Google\Chrome\Application\chrome.exe"),
                PathBuf::from(&local).join(r"Google\Chrome\Application\chrome.exe"),
            ],
            BrowserChoice::Edge => vec![
                PathBuf::from(&pf86).join(r"Microsoft\Edge\Application\msedge.exe"),
                PathBuf::from(&pf).join(r"Microsoft\Edge\Application\msedge.exe"),
                PathBuf::from(&local).join(r"Microsoft\Edge\Application\msedge.exe"),
            ],
            BrowserChoice::Firefox => vec![
                PathBuf::from(&pf).join(r"Mozilla Firefox\firefox.exe"),
                PathBuf::from(&pf86).join(r"Mozilla Firefox\firefox.exe"),
                PathBuf::from(&local).join(r"Mozilla Firefox\firefox.exe"),
            ],
            BrowserChoice::Brave => vec![
                PathBuf::from(&pf).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
                PathBuf::from(&pf86).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
                PathBuf::from(&local).join(r"BraveSoftware\Brave-Browser\Application\brave.exe"),
            ],
            BrowserChoice::Opera => vec![
                PathBuf::from(&local).join(r"Programs\Opera GX\opera.exe"),
                PathBuf::from(&local).join(r"Programs\Opera\opera.exe"),
                PathBuf::from(&pf).join(r"Opera\opera.exe"),
            ],
            BrowserChoice::Vivaldi => vec![
                PathBuf::from(&local).join(r"Vivaldi\Application\vivaldi.exe"),
                PathBuf::from(&pf).join(r"Vivaldi\Application\vivaldi.exe"),
            ],
            BrowserChoice::Custom(p) => vec![PathBuf::from(p.trim().trim_matches('"'))],
            BrowserChoice::SystemDefault => vec![],
        };

        candidates.into_iter().find(|p| p.is_file())
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_default();
        let candidates: Vec<PathBuf> = match choice {
            BrowserChoice::Chrome => vec![
                PathBuf::from("/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
                PathBuf::from(&home)
                    .join("Applications/Google Chrome.app/Contents/MacOS/Google Chrome"),
            ],
            BrowserChoice::Edge => vec![
                PathBuf::from("/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
                PathBuf::from(&home)
                    .join("Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge"),
            ],
            BrowserChoice::Firefox => vec![
                PathBuf::from("/Applications/Firefox.app/Contents/MacOS/firefox"),
                PathBuf::from(&home).join("Applications/Firefox.app/Contents/MacOS/firefox"),
            ],
            BrowserChoice::Brave => vec![
                PathBuf::from("/Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
                PathBuf::from(&home)
                    .join("Applications/Brave Browser.app/Contents/MacOS/Brave Browser"),
            ],
            BrowserChoice::Opera => vec![
                PathBuf::from("/Applications/Opera.app/Contents/MacOS/Opera"),
                PathBuf::from(&home).join("Applications/Opera.app/Contents/MacOS/Opera"),
            ],
            BrowserChoice::Vivaldi => vec![
                PathBuf::from("/Applications/Vivaldi.app/Contents/MacOS/Vivaldi"),
                PathBuf::from(&home).join("Applications/Vivaldi.app/Contents/MacOS/Vivaldi"),
            ],
            BrowserChoice::Custom(p) => vec![PathBuf::from(p.trim().trim_matches('"'))],
            BrowserChoice::SystemDefault => vec![],
        };
        candidates.into_iter().find(|p| p.is_file())
    }

    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        if let BrowserChoice::Custom(p) = choice {
            let candidate = PathBuf::from(p.trim().trim_matches('"'));
            return candidate.is_file().then_some(candidate);
        }
        let bins: &[&str] = match choice {
            BrowserChoice::Chrome => &["google-chrome", "google-chrome-stable", "chromium"],
            BrowserChoice::Edge => &["microsoft-edge", "microsoft-edge-stable"],
            BrowserChoice::Firefox => &["firefox"],
            BrowserChoice::Brave => &["brave-browser", "brave"],
            BrowserChoice::Opera => &["opera"],
            BrowserChoice::Vivaldi => &["vivaldi", "vivaldi-stable"],
            BrowserChoice::Custom(_) | BrowserChoice::SystemDefault => return None,
        };
        let path_var = std::env::var_os("PATH")?;
        for dir in std::env::split_paths(&path_var) {
            for bin in bins {
                let candidate = dir.join(bin);
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        None
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_openable_url_allows_http_https_and_bare_hosts() {
        assert_eq!(
            sanitize_openable_url("https://github.com/login").unwrap(),
            "https://github.com/login"
        );
        assert_eq!(
            sanitize_openable_url("HTTP://example.com:8080/auth").unwrap(),
            "HTTP://example.com:8080/auth"
        );
        assert_eq!(
            sanitize_openable_url("example.com/signin").unwrap(),
            "https://example.com/signin"
        );
        assert_eq!(
            sanitize_openable_url("localhost:3000/login").unwrap(),
            "https://localhost:3000/login"
        );
        assert_eq!(
            sanitize_openable_url("[::1]:8080/app").unwrap(),
            "https://[::1]:8080/app"
        );
    }

    #[test]
    fn sanitize_openable_url_blocks_arbitrary_schemes_and_flags() {
        assert!(matches!(
            sanitize_openable_url("file:///C:/Windows/System32/calc.exe"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("ms-msdt://id/PCWDiagnostic"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("search-ms:query=passwords"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("javascript:alert(1)"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("data:text/html,<script>alert(1)</script>"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("mailto:user@example.com"),
            Err(BrowserError::UnsupportedScheme(_))
        ));
        assert!(matches!(
            sanitize_openable_url("--gpu-launcher=calc.exe"),
            Err(BrowserError::InvalidUrl(_))
        ));
        assert!(matches!(
            sanitize_openable_url("https://example.com/\n--evil"),
            Err(BrowserError::InvalidUrl(_))
        ));
        assert!(matches!(
            sanitize_openable_url("   "),
            Err(BrowserError::EmptyUrl)
        ));
    }
}
