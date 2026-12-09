//! Cross-platform browser detection and URL launching in the user's selected browser.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BrowserError {
    EmptyUrl,
    EmptyCustomPath,
    NotInstalled(String),
    LaunchFailed(String),
}

impl std::fmt::Display for BrowserError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::EmptyUrl => write!(f, "URL is empty."),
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

/// Normalizes a URL string (prepending `https://` if missing) and opens it in `choice`.
pub fn open_url_in_browser(raw_url: &str, choice: &BrowserChoice) -> Result<(), BrowserError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(BrowserError::EmptyUrl);
    }

    let url = if trimmed.contains("://") {
        trimmed.to_owned()
    } else {
        format!("https://{trimmed}")
    };

    match choice {
        BrowserChoice::SystemDefault => open::that(&url)
            .map_err(|e| BrowserError::LaunchFailed(format!("Could not open URL: {e}"))),
        BrowserChoice::Custom(custom_path) => {
            let exe = custom_path.trim().trim_matches('"');
            if exe.is_empty() {
                return Err(BrowserError::EmptyCustomPath);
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

    #[cfg(not(windows))]
    {
        let bin = match choice {
            BrowserChoice::Chrome => "google-chrome",
            BrowserChoice::Edge => "microsoft-edge",
            BrowserChoice::Firefox => "firefox",
            BrowserChoice::Brave => "brave-browser",
            BrowserChoice::Opera => "opera",
            BrowserChoice::Vivaldi => "vivaldi",
            BrowserChoice::Custom(p) => return Some(PathBuf::from(p)),
            BrowserChoice::SystemDefault => return None,
        };
        Some(PathBuf::from(bin))
    }
}
