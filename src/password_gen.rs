//! CSPRNG password & Diceware passphrase generator, plus Shannon-style strength estimator.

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
}

pub fn evaluate_strength(password: &str) -> PasswordStrength {
    if password.is_empty() {
        return PasswordStrength {
            level: StrengthLevel::Empty,
            label: "Empty",
            score: 0.0,
            entropy_bits: 0.0,
        };
    }

    let mut has_lower = false;
    let mut has_upper = false;
    let mut has_digit = false;
    let mut has_symbol = false;

    for ch in password.chars() {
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

    let char_count = password.chars().count();
    let unique_chars = {
        let mut chars: Vec<char> = password.chars().collect();
        chars.sort_unstable();
        chars.dedup();
        chars.len()
    };

    // Discount repeated characters slightly so "aaaaaaaaaaaa" isn't rated strong
    let effective_len =
        (char_count as f64) * (0.4 + 0.6 * (unique_chars as f64 / char_count as f64));
    let entropy_bits = if charset_size > 1 {
        effective_len * (charset_size as f64).log2()
    } else {
        0.0
    };

    let (level, label, score) = if entropy_bits < 28.0 || char_count < 6 {
        (StrengthLevel::VeryWeak, "Very Weak", 0.18)
    } else if entropy_bits < 45.0 {
        (StrengthLevel::Weak, "Weak", 0.36)
    } else if entropy_bits < 65.0 {
        (StrengthLevel::Fair, "Fair", 0.58)
    } else if entropy_bits < 90.0 {
        (StrengthLevel::Strong, "Strong", 0.82)
    } else {
        (StrengthLevel::VeryStrong, "Very Strong", 1.0)
    };

    PasswordStrength {
        level,
        label,
        score,
        entropy_bits,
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
}
