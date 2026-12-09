use std::path::PathBuf;
use std::process::Command;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BrowserChoice {
    SystemDefault,
    Chrome,
    Edge,
    Firefox,
    Brave,
    Opera,
    Vivaldi,
    Custom(String),
}

impl Default for BrowserChoice {
    fn default() -> Self {
        Self::SystemDefault
    }
}

impl BrowserChoice {
    pub fn label(&self) -> String {
        match self {
            Self::SystemDefault => "System Default".to_string(),
            Self::Chrome => "Google Chrome".to_string(),
            Self::Edge => "Microsoft Edge".to_string(),
            Self::Firefox => "Mozilla Firefox".to_string(),
            Self::Brave => "Brave".to_string(),
            Self::Opera => "Opera".to_string(),
            Self::Vivaldi => "Vivaldi".to_string(),
            Self::Custom(path) => {
                let name = std::path::Path::new(path)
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
            Self::SystemDefault => "Default".to_string(),
            Self::Chrome => "Chrome".to_string(),
            Self::Edge => "Edge".to_string(),
            Self::Firefox => "Firefox".to_string(),
            Self::Brave => "Brave".to_string(),
            Self::Opera => "Opera".to_string(),
            Self::Vivaldi => "Vivaldi".to_string(),
            Self::Custom(path) => PathBuf::from(path)
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or("Custom")
                .to_string(),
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

/// Normalizes a URL string (prepending `https://` if no scheme is present) and opens it
/// in the selected browser.
pub fn open_url_in_browser(raw_url: &str, choice: &BrowserChoice) -> Result<(), String> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err("URL is empty.".to_string());
    }

    let url = if trimmed.contains("://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };

    match choice {
        BrowserChoice::SystemDefault => {
            open::that(&url).map_err(|e| format!("Could not open URL: {e}"))
        }
        BrowserChoice::Custom(custom_path) => {
            let exe = custom_path.trim().trim_matches('"');
            if exe.is_empty() {
                return Err("Custom browser executable path is empty.".to_string());
            }
            Command::new(exe)
                .arg(&url)
                .spawn()
                .map(|_| ())
                .map_err(|e| format!("Failed to launch custom browser '{exe}': {e}"))
        }
        named => {
            if let Some(exe) = find_browser_executable(named) {
                Command::new(&exe)
                    .arg(&url)
                    .spawn()
                    .map(|_| ())
                    .map_err(|e| format!("Failed to launch {}: {e}", named.label()))
            } else {
                Err(format!(
                    "{} was not found on this PC. Choose another browser in the toolbar or Settings.",
                    named.label()
                ))
            }
        }
    }
}

pub fn find_browser_executable(choice: &BrowserChoice) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let pf = std::env::var("PROGRAMFILES").unwrap_or_else(|_| r"C:\Program Files".into());
        let pf86 = std::env::var("PROGRAMFILES(X86)")
            .unwrap_or_else(|_| r"C:\Program Files (x86)".into());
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
