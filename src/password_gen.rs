//! CSPRNG password & Diceware passphrase generator, plus Shannon-style strength estimator.

use std::collections::HashSet;
use std::sync::OnceLock;

use rand::{rngs::OsRng, seq::SliceRandom, Rng};

use crate::wordlist::WORDLIST;

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{}|;:,.<>?";
const AMBIGUOUS: &str = "0O1lI";

pub const MIN_PASSPHRASE_WORDS: usize = 3;
pub const MAX_PASSPHRASE_WORDS: usize = 10;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GeneratorMode {
    #[default]
    Random,
    Passphrase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PassphraseSeparator {
    #[default]
    Hyphen,
    Space,
    Period,
    Underscore,
    None,
}

impl PassphraseSeparator {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Hyphen => "-",
            Self::Space => " ",
            Self::Period => ".",
            Self::Underscore => "_",
            Self::None => "",
        }
    }

    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Hyphen => "-",
            Self::Space => "Space",
            Self::Period => ".",
            Self::Underscore => "_",
            Self::None => "None",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PassphraseCase {
    Lowercase,
    #[default]
    TitleCase,
    Uppercase,
}

impl PassphraseCase {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Lowercase => "lower",
            Self::TitleCase => "Title",
            Self::Uppercase => "UPPER",
        }
    }
}

#[derive(Debug, Clone)]
pub struct GeneratorOptions {
    pub mode: GeneratorMode,
    // ---- Random password options ----
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
    // ---- Diceware passphrase options ----
    pub word_count: usize,
    pub separator: PassphraseSeparator,
    pub capitalization: PassphraseCase,
    pub include_number: bool,
}

impl Default for GeneratorOptions {
    fn default() -> Self {
        Self {
            mode: GeneratorMode::Random,
            length: 20,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: false,
            word_count: 5,
            separator: PassphraseSeparator::Hyphen,
            capitalization: PassphraseCase::TitleCase,
            include_number: true,
        }
    }
}

/// Generates either a random-character password or a Diceware passphrase depending on `opts.mode`.
pub fn generate_password(opts: &GeneratorOptions) -> String {
    match opts.mode {
        GeneratorMode::Random => generate_random_password(opts),
        GeneratorMode::Passphrase => generate_passphrase(opts),
    }
}

fn generate_random_password(opts: &GeneratorOptions) -> String {
    let filter = |chars: &str| -> Vec<char> {
        chars
            .chars()
            .filter(|c| !opts.exclude_ambiguous || !AMBIGUOUS.contains(*c))
            .collect()
    };

    let mut active_sets: Vec<Vec<char>> = Vec::new();
    if opts.lowercase {
        active_sets.push(filter(LOWER));
    }
    if opts.uppercase {
        active_sets.push(filter(UPPER));
    }
    if opts.digits {
        active_sets.push(filter(DIGITS));
    }
    if opts.symbols {
        active_sets.push(filter(SYMBOLS));
    }

    // Fallback to lowercase if user disabled all sets
    if active_sets.is_empty() {
        active_sets.push(filter(LOWER));
    }

    let pool: Vec<char> = active_sets.iter().flatten().copied().collect();
    let length = opts.length.clamp(6, 128);
    let mut rng = OsRng;
    let mut result = Vec::with_capacity(length);

    // Guarantee at least one character from each enabled set
    for set in &active_sets {
        if result.len() < length && !set.is_empty() {
            let idx = rng.gen_range(0..set.len());
            result.push(set[idx]);
        }
    }

    // Fill the remainder uniformly from the full pool
    while result.len() < length {
        let idx = rng.gen_range(0..pool.len());
        result.push(pool[idx]);
    }

    // Fisher-Yates shuffle with CSPRNG
    result.shuffle(&mut rng);
    result.into_iter().collect()
}

/// Generates a CSPRNG Diceware passphrase from [`WORDLIST`].
pub fn generate_passphrase(opts: &GeneratorOptions) -> String {
    let count = opts
        .word_count
        .clamp(MIN_PASSPHRASE_WORDS, MAX_PASSPHRASE_WORDS);
    let mut rng = OsRng;
    let mut chosen: Vec<&'static str> = Vec::with_capacity(count);

    // Sample uniformly with OsRng, avoiding duplicate words within the same passphrase.
    while chosen.len() < count {
        let word = WORDLIST[rng.gen_range(0..WORDLIST.len())];
        if chosen.len() < WORDLIST.len() && chosen.contains(&word) {
            continue;
        }
        chosen.push(word);
    }

    let mut formatted: Vec<String> = chosen
        .into_iter()
        .map(|w| apply_word_case(w, opts.capitalization))
        .collect();

    if opts.include_number {
        let suffix: u32 = rng.gen_range(10..100);
        if let Some(last) = formatted.last_mut() {
            last.push_str(&suffix.to_string());
        }
    }

    formatted.join(opts.separator.as_str())
}

/// Cryptographic Diceware entropy in bits for the given passphrase configuration.
pub fn passphrase_entropy_bits(opts: &GeneratorOptions) -> f64 {
    let count = opts
        .word_count
        .clamp(MIN_PASSPHRASE_WORDS, MAX_PASSPHRASE_WORDS);
    let bits_per_word = (WORDLIST.len() as f64).log2();
    let suffix_bits = if opts.include_number {
        90.0_f64.log2()
    } else {
        0.0
    };
    (count as f64) * bits_per_word + suffix_bits
}

fn apply_word_case(word: &str, case: PassphraseCase) -> String {
    match case {
        PassphraseCase::Lowercase => word.to_owned(),
        PassphraseCase::Uppercase => word.to_ascii_uppercase(),
        PassphraseCase::TitleCase => {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = String::with_capacity(word.len());
                    out.push(first.to_ascii_uppercase());
                    out.push_str(chars.as_str());
                    out
                }
                None => String::new(),
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StrengthLevel {
    Empty,
    VeryWeak,
    Weak,
    Fair,
    Strong,
    VeryStrong,
}

#[derive(Debug, Clone)]
pub struct PasswordStrength {
    pub level: StrengthLevel,
    pub label: &'static str,
    #[allow(dead_code)]
    pub score: f32,
    pub entropy_bits: f64,
    /// Actionable `zxcvbn`-style pattern warnings (empty when no predictable patterns detected).
    pub warnings: Vec<&'static str>,
}

/// Top notorious breached passwords, seasons, days, months, and common bases.
const COMMON_PASSWORDS: &[&str] = &[
    "password",
    "passw0rd",
    "pass",
    "admin",
    "administrator",
    "root",
    "welcome",
    "letmein",
    "monkey",
    "dragon",
    "master",
    "shadow",
    "sunshine",
    "princess",
    "football",
    "baseball",
    "basketball",
    "soccer",
    "hockey",
    "iloveyou",
    "trustno1",
    "whatever",
    "freedom",
    "secret",
    "changeme",
    "login",
    "guest",
    "test",
    "user",
    "default",
    "superman",
    "batman",
    "pokemon",
    "starwars",
    "killer",
    "hacker",
    "qwerty",
    "qwertyuiop",
    "asdfgh",
    "asdfghjkl",
    "zxcvbn",
    "zxcvbnm",
    "qazwsx",
    "zaq12wsx",
    "1qaz2wsx",
    "summer",
    "winter",
    "spring",
    "autumn",
    "fall",
    "january",
    "february",
    "march",
    "april",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "sunday",
    "hello",
    "world",
    "love",
    "baby",
    "angel",
    "google",
    "facebook",
    "microsoft",
    "windows",
    "apple",
    "amazon",
    "github",
    "company",
    "office",
    "server",
    "system",
    "access",
    "security",
    "private",
    "personal",
    "account",
    "banking",
    "finance",
    "money",
    "computer",
    "internet",
    "network",
    "wireless",
    "router",
    "home",
    "family",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PatternKind {
    CommonPassword,
    Dictionary,
    KeyboardWalk,
    Sequence,
    Repeat,
    DateOrYear,
}

impl PatternKind {
    const fn warning(self) -> &'static str {
        match self {
            Self::CommonPassword => "Contains a very common password",
            Self::Dictionary => "Uses a dictionary word or common substitution",
            Self::KeyboardWalk => "Contains a keyboard pattern (e.g. qwerty)",
            Self::Sequence => "Contains a predictable character sequence",
            Self::Repeat => "Contains repeated characters or substrings",
            Self::DateOrYear => "Contains a year or date",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct PatternMatch {
    start: usize,
    end: usize,
    bits: f64,
    kind: PatternKind,
}

/// Evaluates password strength using `zxcvbn`-style minimum-guess-cost pattern matching
/// (common passwords, dictionary words + l33t substitutions, QWERTY keyboard walks,
/// alphanumeric sequences, repeats, and dates/years) combined with character-space entropy.
pub fn evaluate_strength(password: &str) -> PasswordStrength {
    if password.is_empty() {
        return PasswordStrength {
            level: StrengthLevel::Empty,
            label: "Empty",
            score: 0.0,
            entropy_bits: 0.0,
            warnings: Vec::new(),
        };
    }

    let chars: Vec<char> = password.chars().collect();
    let n = chars.len();

    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;

    for &ch in &chars {
        if ch.is_ascii_lowercase() {
            has_lower = true;
        } else if ch.is_ascii_uppercase() {
            has_upper = true;
        } else if ch.is_ascii_digit() {
            has_digit = true;
        } else {
            has_symbol = true;
        }
    }

    let mut charset_size = 0usize;
    if has_lower {
        charset_size += 26;
    }
    if has_upper {
        charset_size += 26;
    }
    if has_digit {
        charset_size += 10;
    }
    if has_symbol {
        charset_size += 32;
    }

    let unique_chars = {
        let mut sorted = chars.clone();
        sorted.sort_unstable();
        sorted.dedup();
        sorted.len()
    };

    // Baseline brute-force entropy (upper bound).
    let effective_len = (n as f64) * (0.4 + 0.6 * (unique_chars as f64 / n as f64));
    let raw_bits = if charset_size > 1 {
        effective_len * (charset_size as f64).log2()
    } else {
        0.0
    };

    // Find all predictable zxcvbn-style pattern spans.
    let matches = find_pattern_matches(&chars);

    // Viterbi / dynamic programming: find the lowest-entropy (easiest-to-crack) segmentation.
    let per_char_bits = (charset_size.max(2) as f64).log2();
    let mut dp = vec![f64::INFINITY; n + 1];
    let mut back: Vec<Option<(usize, Option<PatternKind>)>> = vec![None; n + 1];
    dp[0] = 0.0;

    let mut by_end: Vec<Vec<PatternMatch>> = vec![Vec::new(); n + 1];
    for m in matches {
        if m.end <= n && m.start < m.end {
            by_end[m.end].push(m);
        }
    }

    for i in 1..=n {
        // Fallback: 1 brute-force character from the password's active charset.
        let ch = chars[i - 1];
        let step_bits = if ch.is_ascii_digit() && !has_lower && !has_upper && !has_symbol {
            10.0_f64.log2()
        } else if matches!(ch, '!' | '@' | '#' | '$' | '-' | '_' | '.' | ' ') {
            // Common single-character separators/suffixes add modest attacker cost.
            per_char_bits.min(4.5)
        } else {
            per_char_bits
        };
        let brute = dp[i - 1] + step_bits;
        dp[i] = brute;
        back[i] = Some((i - 1, None));

        for m in &by_end[i] {
            let cand = dp[m.start] + m.bits;
            if cand < dp[i] {
                dp[i] = cand;
                back[i] = Some((m.start, Some(m.kind)));
            }
        }
    }

    // Collect distinct warnings from the winning attacker parse.
    let mut matched_kinds: Vec<PatternKind> = Vec::new();
    let mut dict_word_count = 0usize;
    let mut cur = n;
    while cur > 0 {
        if let Some((prev, kind_opt)) = back[cur] {
            if let Some(kind) = kind_opt {
                if kind == PatternKind::Dictionary {
                    dict_word_count += 1;
                }
                if !matched_kinds.contains(&kind) {
                    matched_kinds.push(kind);
                }
            }
            cur = prev;
        } else {
            break;
        }
    }

    let entropy_bits = raw_bits.min(dp[n]).max(0.0);

    // Multi-word Diceware passphrases (3+ distinct dictionary words) are intentionally
    // word-based, so don't emit a scary "dictionary word" warning for strong passphrases.
    let mut warnings: Vec<&'static str> = Vec::new();
    for kind in matched_kinds {
        if kind == PatternKind::Dictionary && dict_word_count >= 3 && entropy_bits >= 45.0 {
            continue;
        }
        warnings.push(kind.warning());
    }

    let (level, label, score) = if entropy_bits < 28.0 || n < 6 {
        (StrengthLevel::VeryWeak, "Very Weak", 0.18)
    } else if entropy_bits < 45.0 {
        (StrengthLevel::Weak, "Weak", 0.36)
    } else if entropy_bits < 62.0 {
        (StrengthLevel::Fair, "Fair", 0.58)
    } else if entropy_bits < 84.0 {
        (StrengthLevel::Strong, "Strong", 0.82)
    } else {
        (StrengthLevel::VeryStrong, "Very Strong", 1.0)
    };

    PasswordStrength {
        level,
        label,
        score,
        entropy_bits,
        warnings,
    }
}

fn find_pattern_matches(chars: &[char]) -> Vec<PatternMatch> {
    let mut out = Vec::new();
    find_dictionary_and_leet_matches(chars, &mut out);
    find_keyboard_walks(chars, &mut out);
    find_sequences(chars, &mut out);
    find_repeats(chars, &mut out);
    find_dates_and_years(chars, &mut out);
    out
}

fn find_dictionary_and_leet_matches(chars: &[char], out: &mut Vec<PatternMatch>) {
    let n = chars.len();
    let max_word_len = 14usize;

    // Precompute primary l33t-decoded lowercase char + whether substitution occurred.
    let decoded: Vec<(char, bool)> = chars.iter().map(|&c| unleet_char(c)).collect();

    for start in 0..n {
        let max_end = (start + max_word_len).min(n);
        if max_end < start + 3 {
            continue;
        }
        let mut norm = String::with_capacity(max_end - start);
        let mut leet_subs = 0usize;
        let mut upper_count = 0usize;

        for end in (start + 1)..=max_end {
            let raw = chars[end - 1];
            let (dch, was_leet) = decoded[end - 1];
            if !dch.is_ascii_lowercase() {
                break;
            }
            norm.push(dch);
            if was_leet {
                leet_subs += 1;
            }
            if raw.is_ascii_uppercase() {
                upper_count += 1;
            }

            let len = end - start;
            if len < 3 {
                continue;
            }

            // Extra bits for capitalization & l33t substitutions (zxcvbn style: modest penalty).
            let case_bits = if upper_count == 0
                || upper_count == len
                || (upper_count == 1 && chars[start].is_ascii_uppercase())
            {
                1.0
            } else {
                2.5
            };
            let leet_bits = if leet_subs == 0 {
                0.0
            } else {
                (leet_subs as f64) * 1.5
            };

            if is_common_password(&norm) {
                out.push(PatternMatch {
                    start,
                    end,
                    bits: 7.5 + case_bits + leet_bits,
                    kind: PatternKind::CommonPassword,
                });
                continue;
            }

            if len >= 4 && is_in_wordlist(&norm) {
                let dict_bits = (WORDLIST.len() as f64).log2(); // ~11.15 bits
                out.push(PatternMatch {
                    start,
                    end,
                    bits: dict_bits + case_bits + leet_bits,
                    kind: PatternKind::Dictionary,
                });
                continue;
            }

            // Check reversed common/dictionary words (e.g. "drowssap")
            if len >= 5 {
                let rev: String = norm.chars().rev().collect();
                if is_common_password(&rev) {
                    out.push(PatternMatch {
                        start,
                        end,
                        bits: 8.5 + case_bits + leet_bits,
                        kind: PatternKind::CommonPassword,
                    });
                } else if is_in_wordlist(&rev) {
                    let dict_bits = (WORDLIST.len() as f64).log2() + 1.0;
                    out.push(PatternMatch {
                        start,
                        end,
                        bits: dict_bits + case_bits + leet_bits,
                        kind: PatternKind::Dictionary,
                    });
                }
            }
        }
    }
}

fn is_common_password(word: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| COMMON_PASSWORDS.iter().copied().collect())
        .contains(word)
}

fn is_in_wordlist(word: &str) -> bool {
    static SET: OnceLock<HashSet<&'static str>> = OnceLock::new();
    SET.get_or_init(|| WORDLIST.iter().copied().collect())
        .contains(word)
}

const fn unleet_char(ch: char) -> (char, bool) {
    match ch {
        'a'..='z' => (ch, false),
        'A'..='Z' => (ch.to_ascii_lowercase(), false),
        '@' | '4' => ('a', true),
        '8' => ('b', true),
        '3' => ('e', true),
        '6' | '9' => ('g', true),
        '1' | '!' | '|' => ('i', true),
        '0' => ('o', true),
        '$' | '5' => ('s', true),
        '7' | '+' => ('t', true),
        '2' => ('z', true),
        _ => (ch, false),
    }
}

/// US QWERTY spatial coordinate `(row, col)` for keyboard walk detection.
const fn qwerty_pos(ch: char) -> Option<(i32, i32)> {
    const ROWS: [&str; 4] = [
        "`1234567890-=",
        "qwertyuiop[]\\",
        "asdfghjkl;'",
        "zxcvbnm,./",
    ];
    const SHIFTED: [&str; 4] = [
        "~!@#$%^&*()_+",
        "QWERTYUIOP{}|",
        "ASDFGHJKL:\"",
        "ZXCVBNM<>?",
    ];

    let mut r = 0usize;
    while r < 4 {
        let b1 = ROWS[r].as_bytes();
        let mut c = 0usize;
        while c < b1.len() {
            if b1[c] as char == ch {
                return Some((r as i32, c as i32));
            }
            c += 1;
        }
        let b2 = SHIFTED[r].as_bytes();
        let mut c2 = 0usize;
        while c2 < b2.len() {
            if b2[c2] as char == ch {
                return Some((r as i32, c2 as i32));
            }
            c2 += 1;
        }
        r += 1;
    }
    None
}

fn find_keyboard_walks(chars: &[char], out: &mut Vec<PatternMatch>) {
    let n = chars.len();
    let mut i = 0usize;
    while i + 2 < n {
        let Some(mut prev) = qwerty_pos(chars[i]) else {
            i += 1;
            continue;
        };
        let mut j = i + 1;
        let mut turns = 0usize;
        let mut prev_dir: Option<(i32, i32)> = None;

        while j < n {
            let Some(cur) = qwerty_pos(chars[j]) else {
                break;
            };
            let dr = cur.0 - prev.0;
            let dc = cur.1 - prev.1;
            let adjacent = dr.abs() <= 1 && dc.abs() <= 1 && (dr != 0 || dc != 0);
            if !adjacent {
                break;
            }
            let dir = (dr, dc);
            if let Some(pd) = prev_dir {
                if pd != dir {
                    turns += 1;
                }
            }
            prev_dir = Some(dir);
            prev = cur;
            j += 1;
        }

        let len = j - i;
        if len >= 4 || (len >= 3 && turns == 0) {
            let bits = 6.0 + (turns as f64) * 2.5 + (len as f64) * 1.1;
            out.push(PatternMatch {
                start: i,
                end: j,
                bits,
                kind: PatternKind::KeyboardWalk,
            });
            i = j;
        } else {
            i += 1;
        }
    }
}

fn find_sequences(chars: &[char], out: &mut Vec<PatternMatch>) {
    let n = chars.len();
    let mut i = 0usize;
    while i + 2 < n {
        let mut j = i + 1;
        let d0 = seq_delta(chars[i], chars[i + 1]);
        if matches!(d0, Some(1 | -1)) {
            while j + 1 < n && seq_delta(chars[j], chars[j + 1]) == d0 {
                j += 1;
            }
            let end = j + 1;
            let len = end - i;
            if len >= 3 {
                let bits = 5.5 + (len as f64).log2();
                out.push(PatternMatch {
                    start: i,
                    end,
                    bits,
                    kind: PatternKind::Sequence,
                });
                i = end;
                continue;
            }
        }
        i += 1;
    }
}

fn seq_delta(a: char, b: char) -> Option<i32> {
    if a.is_ascii_digit() && b.is_ascii_digit() {
        Some(i32::from(b as u8) - i32::from(a as u8))
    } else if a.is_ascii_alphabetic() && b.is_ascii_alphabetic() {
        Some(i32::from(b.to_ascii_lowercase() as u8) - i32::from(a.to_ascii_lowercase() as u8))
    } else {
        None
    }
}

fn find_repeats(chars: &[char], out: &mut Vec<PatternMatch>) {
    let n = chars.len();

    // Single-character runs (e.g. "aaaa", "0000")
    let mut i = 0usize;
    while i < n {
        let mut j = i + 1;
        while j < n && chars[j] == chars[i] {
            j += 1;
        }
        let len = j - i;
        if len >= 3 {
            let bits = 5.0 + (len as f64).log2();
            out.push(PatternMatch {
                start: i,
                end: j,
                bits,
                kind: PatternKind::Repeat,
            });
        }
        i = j;
    }

    // Repeated multi-char chunks (e.g. "abcabc", "123123", "passpass")
    for start in 0..n {
        let max_unit = ((n - start) / 2).min(8);
        for unit in 2..=max_unit {
            let mut end = start + unit;
            let mut reps = 1usize;
            while end + unit <= n && chars[start..start + unit] == chars[end..end + unit] {
                end += unit;
                reps += 1;
            }
            if reps >= 2 {
                let bits = (unit as f64) * 3.5 + (reps as f64).log2();
                out.push(PatternMatch {
                    start,
                    end,
                    bits,
                    kind: PatternKind::Repeat,
                });
            }
        }
    }
}

fn find_dates_and_years(chars: &[char], out: &mut Vec<PatternMatch>) {
    let n = chars.len();
    // 4-digit years (1900..=2099)
    for start in 0..n.saturating_sub(3) {
        if chars[start..start + 4].iter().all(char::is_ascii_digit) {
            let s: String = chars[start..start + 4].iter().collect();
            if let Ok(year) = s.parse::<u32>() {
                if (1900..=2099).contains(&year) {
                    out.push(PatternMatch {
                        start,
                        end: start + 4,
                        bits: 7.7, // ~200 plausible years
                        kind: PatternKind::DateOrYear,
                    });
                }
            }
        }
    }

    // 8-digit compact dates (YYYYMMDD or MMDDYYYY or DDMMYYYY)
    for start in 0..n.saturating_sub(7) {
        if chars[start..start + 8].iter().all(char::is_ascii_digit) {
            let s: String = chars[start..start + 8].iter().collect();
            let first4 = s[0..4].parse::<u32>().unwrap_or(0);
            let last4 = s[4..8].parse::<u32>().unwrap_or(0);
            if (1900..=2099).contains(&first4) || (1900..=2099).contains(&last4) {
                out.push(PatternMatch {
                    start,
                    end: start + 8,
                    bits: 15.5, // ~365 * 120 dates
                    kind: PatternKind::DateOrYear,
                });
            }
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn generator_respects_options_and_length() {
        let opts = GeneratorOptions {
            mode: GeneratorMode::Random,
            length: 24,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: true,
            ..GeneratorOptions::default()
        };
        let pwd = generate_password(&opts);
        assert_eq!(pwd.chars().count(), 24);
        assert!(pwd.chars().any(|c| c.is_ascii_lowercase()));
        assert!(pwd.chars().any(|c| c.is_ascii_uppercase()));
        assert!(pwd.chars().any(|c| c.is_ascii_digit()));
        assert!(pwd.chars().any(|c| SYMBOLS.contains(c)));
        assert!(!pwd.chars().any(|c| AMBIGUOUS.contains(c)));
    }

    #[test]
    fn wordlist_is_large_unique_and_clean_ascii() {
        assert!(
            WORDLIST.len() >= 2000,
            "wordlist has {} words",
            WORDLIST.len()
        );
        let mut seen = HashSet::with_capacity(WORDLIST.len());
        for &w in WORDLIST {
            assert!((3..=9).contains(&w.len()), "bad length for '{w}'");
            assert!(
                w.bytes().all(|b| b.is_ascii_lowercase()),
                "non-lowercase word '{w}'"
            );
            assert!(seen.insert(w), "duplicate word '{w}' in wordlist");
        }
    }

    #[test]
    fn passphrase_respects_word_count_separator_case_and_number() {
        let opts = GeneratorOptions {
            mode: GeneratorMode::Passphrase,
            word_count: 6,
            separator: PassphraseSeparator::Hyphen,
            capitalization: PassphraseCase::TitleCase,
            include_number: true,
            ..GeneratorOptions::default()
        };
        let phrase = generate_password(&opts);
        let parts: Vec<&str> = phrase.split('-').collect();
        assert_eq!(parts.len(), 6);
        for part in &parts {
            assert!(part.chars().next().unwrap().is_ascii_uppercase());
        }
        let last = parts[5];
        assert!(last.chars().rev().take(2).all(|c| c.is_ascii_digit()));
        assert!(passphrase_entropy_bits(&opts) > 70.0);

        // Lowercase + space + no numeric suffix
        let lower_opts = GeneratorOptions {
            mode: GeneratorMode::Passphrase,
            word_count: 4,
            separator: PassphraseSeparator::Space,
            capitalization: PassphraseCase::Lowercase,
            include_number: false,
            ..GeneratorOptions::default()
        };
        let lower = generate_password(&lower_opts);
        let words: Vec<&str> = lower.split(' ').collect();
        assert_eq!(words.len(), 4);
        assert!(words
            .iter()
            .all(|w| w.bytes().all(|b| b.is_ascii_lowercase())));

        // Uppercase + no separator
        let upper_opts = GeneratorOptions {
            mode: GeneratorMode::Passphrase,
            word_count: 3,
            separator: PassphraseSeparator::None,
            capitalization: PassphraseCase::Uppercase,
            include_number: false,
            ..GeneratorOptions::default()
        };
        let upper = generate_password(&upper_opts);
        assert!(upper.bytes().all(|b| b.is_ascii_uppercase()));
    }

    #[test]
    fn strength_estimator_distinguishes_weak_and_strong() {
        let weak = evaluate_strength("123456");
        let repeated = evaluate_strength("aaaaaaaaaaaa");
        let strong = evaluate_strength("Tr0ub4dor&3!XyZ#92qL");

        assert!(weak.score < 0.4);
        assert!(repeated.score < strong.score);
        assert!(matches!(
            strong.level,
            StrengthLevel::Strong | StrengthLevel::VeryStrong
        ));
    }

    #[test]
    fn pattern_detector_catches_dictionary_leet_keyboard_sequences_and_years() {
        // Common word + year + symbol (classic weak corporate password)
        let summer = evaluate_strength("Summer2026!");
        assert!(
            matches!(summer.level, StrengthLevel::VeryWeak | StrengthLevel::Weak),
            "Summer2026! should be weak, got {:?} ({:.1} bits)",
            summer.level,
            summer.entropy_bits
        );
        assert!(!summer.warnings.is_empty());

        // l33t substitution of common password
        let leet = evaluate_strength("P@ssw0rd!");
        assert!(
            matches!(leet.level, StrengthLevel::VeryWeak | StrengthLevel::Weak),
            "P@ssw0rd! should be weak, got {:?} ({:.1} bits)",
            leet.level,
            leet.entropy_bits
        );
        assert!(!leet.warnings.is_empty());

        // Keyboard walk + numeric sequence
        let qwerty = evaluate_strength("Qwerty1234!");
        assert!(
            matches!(qwerty.level, StrengthLevel::VeryWeak | StrengthLevel::Weak),
            "Qwerty1234! should be weak, got {:?} ({:.1} bits)",
            qwerty.level,
            qwerty.entropy_bits
        );
        assert!(!qwerty.warnings.is_empty());

        // Multi-word Diceware passphrase should remain strong without false dictionary warning
        let phrase = evaluate_strength("Maple-Harbor-Velvet-Comet-Acorn-Glacier42");
        assert!(
            matches!(
                phrase.level,
                StrengthLevel::Strong | StrengthLevel::VeryStrong
            ),
            "6-word passphrase should be strong, got {:?} ({:.1} bits)",
            phrase.level,
            phrase.entropy_bits
        );
        assert!(phrase.warnings.is_empty());
    }
}
