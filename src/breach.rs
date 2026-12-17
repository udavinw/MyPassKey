//! Opt-in Have I Been Pwned (HIBP) k-Anonymity breach check.
//!
//! Computes SHA-1 locally in pure Rust and sends **only** the 5-character uppercase hex
//! prefix to `https://api.pwnedpasswords.com/range/{PREFIX}` with `Add-Padding: true`.
//! Raw passwords and full password hashes never leave the device.

use std::collections::HashMap;
use std::process::Command;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

use zeroize::Zeroize;

/// Windows process creation flag to prevent flashing a console window.
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const HIBP_RANGE_BASE: &str = "https://api.pwnedpasswords.com/range/";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BreachError {
    InvalidPrefix,
    ToolUnavailable(String),
    Network(String),
}

impl std::fmt::Display for BreachError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPrefix => write!(f, "Invalid SHA-1 prefix for breach lookup."),
            Self::ToolUnavailable(msg) => write!(f, "HTTPS client unavailable: {msg}"),
            Self::Network(msg) => write!(f, "Breach check failed: {msg}"),
        }
    }
}

impl std::error::Error for BreachError {}

/// One entry's local k-Anonymity hash split (never holds the raw password).
#[derive(Debug, Clone)]
pub struct PasswordHashQuery {
    pub entry_id: String,
    pub prefix: String,
    pub suffix: String,
}

impl Drop for PasswordHashQuery {
    fn drop(&mut self) {
        self.prefix.zeroize();
        self.suffix.zeroize();
    }
}

impl PasswordHashQuery {
    pub fn from_password(entry_id: String, password: &str) -> Self {
        let (prefix, suffix) = split_hibp_hash(password);
        Self {
            entry_id,
            prefix,
            suffix,
        }
    }
}

/// Computes the uppercase 40-character hex FIPS 180-4 SHA-1 digest of `input`.
pub fn sha1_hex_upper(input: &str) -> String {
    let mut bytes = sha1_digest(input.as_bytes());
    let mut out = String::with_capacity(40);
    for b in bytes {
        use std::fmt::Write as _;
        let _ = write!(out, "{b:02X}");
    }
    bytes.zeroize();
    out
}

/// Splits a password's SHA-1 hash into `(prefix_5, suffix_35)` uppercase hex strings.
pub fn split_hibp_hash(password: &str) -> (String, String) {
    let mut full = sha1_hex_upper(password);
    let parts = (full[0..5].to_owned(), full[5..40].to_owned());
    full.zeroize();
    parts
}

/// Parses an HIBP `/range/{prefix}` response body (`SUFFIX:COUNT` per line) and returns the
/// exposure count for `suffix_upper` (`0` if absent or if padded with count `0`).
pub fn parse_hibp_range_response(body: &str, suffix_upper: &str) -> u64 {
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some((sfx, count_str)) = trimmed.split_once(':') {
            if sfx.trim().eq_ignore_ascii_case(suffix_upper) {
                return count_str.trim().parse::<u64>().unwrap_or(0);
            }
        }
    }
    0
}

/// Queries the HIBP k-Anonymity range API for a batch of local hash queries,
/// deduplicating prefixes and invoking `on_progress(done_prefixes, total_prefixes)`.
/// Returns a map of `entry_id -> breach_count` containing only breached entries (`count > 0`).
pub fn check_hashes_against_hibp<F>(
    queries: &[PasswordHashQuery],
    mut on_progress: F,
) -> Result<HashMap<String, u64>, BreachError>
where
    F: FnMut(usize, usize),
{
    let mut by_prefix: HashMap<&str, Vec<&PasswordHashQuery>> = HashMap::new();
    for q in queries {
        by_prefix.entry(q.prefix.as_str()).or_default().push(q);
    }

    let total = by_prefix.len();
    let mut breached: HashMap<String, u64> = HashMap::new();
    on_progress(0, total);

    for (idx, (prefix, group)) in by_prefix.into_iter().enumerate() {
        let body = fetch_hibp_range(prefix)?;
        for q in group {
            let count = parse_hibp_range_response(&body, &q.suffix);
            if count > 0 {
                breached.insert(q.entry_id.clone(), count);
            }
        }
        on_progress(idx + 1, total);
    }

    Ok(breached)
}

/// Fetches `https://api.pwnedpasswords.com/range/{prefix}` over HTTPS using the OS `curl`
/// binary with TLS 1.2+ enforcement, `Add-Padding: true`, and zero shell interpolation.
pub fn fetch_hibp_range(prefix: &str) -> Result<String, BreachError> {
    if prefix.len() != 5 || !prefix.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(BreachError::InvalidPrefix);
    }
    let url = format!("{HIBP_RANGE_BASE}{}", prefix.to_ascii_uppercase());

    #[cfg(windows)]
    let binary = "curl.exe";
    #[cfg(not(windows))]
    let binary = "curl";

    let mut cmd = Command::new(binary);
    cmd.args([
        "--silent",
        "--show-error",
        "--fail",
        "--max-time",
        "12",
        "--proto",
        "=https",
        "--tlsv1.2",
        "-H",
        "Add-Padding: true",
        "-H",
        "User-Agent: MyPassKey",
        &url,
    ]);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);

    let output = cmd
        .output()
        .map_err(|e| BreachError::ToolUnavailable(format!("{binary}: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        let detail = if stderr.is_empty() {
            format!("HTTP request exited with status {}", output.status)
        } else {
            stderr
        };
        return Err(BreachError::Network(detail));
    }

    String::from_utf8(output.stdout)
        .map_err(|e| BreachError::Network(format!("Invalid UTF-8 response from HIBP: {e}")))
}

/// Pure-Rust FIPS 180-4 SHA-1 (used strictly for HIBP k-Anonymity lookup, never for encryption).
fn sha1_digest(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [
        0x6745_2301,
        0xEFCD_AB89,
        0x98BA_DCFE,
        0x1032_5476,
        0xC3D2_E1F0,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    let mut w = [0u32; 80];
    for chunk in padded.chunks_exact(64) {
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }

        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, &wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A82_7999_u32),
                20..=39 => (b ^ c ^ d, 0x6ED9_EBA1_u32),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1B_BCDC_u32),
                _ => (b ^ c ^ d, 0xCA62_C1D6_u32),
            };
            let temp = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = temp;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }

    let mut out = [0u8; 20];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..(i + 1) * 4].copy_from_slice(&word.to_be_bytes());
    }
    padded.zeroize();
    w.zeroize();
    h.zeroize();
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha1_matches_fips_and_hibp_known_vectors() {
        // FIPS 180-4 standard vector
        assert_eq!(
            sha1_hex_upper("abc"),
            "A9993E364706816ABA3E25717850C26C9CD0D89D"
        );
        // Official HIBP documentation example: "password"
        let (prefix, suffix) = split_hibp_hash("password");
        assert_eq!(prefix, "5BAA6");
        assert_eq!(suffix, "1E4C9B93F3F0682250B6CF8331B7EE68FD8");
    }

    #[test]
    fn parses_hibp_range_response_and_ignores_zero_padding() {
        let sample = "\
003D68EB55068C33ACE09247EE4C639306B:3\r\n\
1E4C9B93F3F0682250B6CF8331B7EE68FD8:3861493\r\n\
FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF:0\r\n";

        assert_eq!(
            parse_hibp_range_response(sample, "1E4C9B93F3F0682250B6CF8331B7EE68FD8"),
            3_861_493
        );
        // Padded entry with count 0 must not trigger a false positive
        assert_eq!(
            parse_hibp_range_response(sample, "FFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFFF"),
            0
        );
        assert_eq!(
            parse_hibp_range_response(sample, "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"),
            0
        );
    }

    #[test]
    fn rejects_invalid_prefix_before_network_call() {
        assert_eq!(fetch_hibp_range("1234"), Err(BreachError::InvalidPrefix));
        assert_eq!(fetch_hibp_range("ZZZZZ"), Err(BreachError::InvalidPrefix));
        assert_eq!(
            fetch_hibp_range("5BAA6;calc"),
            Err(BreachError::InvalidPrefix)
        );
    }
}
