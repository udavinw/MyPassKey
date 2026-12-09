//! CSPRNG password generator and Shannon-style password strength estimator.

use rand::{rngs::OsRng, seq::SliceRandom, Rng};

const LOWER: &str = "abcdefghijklmnopqrstuvwxyz";
const UPPER: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const DIGITS: &str = "0123456789";
const SYMBOLS: &str = "!@#$%^&*()-_=+[]{}|;:,.<>?";
const AMBIGUOUS: &str = "0O1lI";

#[derive(Debug, Clone)]
pub struct GeneratorOptions {
    pub length: usize,
    pub lowercase: bool,
    pub uppercase: bool,
    pub digits: bool,
    pub symbols: bool,
    pub exclude_ambiguous: bool,
}

impl Default for GeneratorOptions {
    fn default() -> Self {
        Self {
            length: 20,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: false,
        }
    }
}

pub fn generate_password(opts: &GeneratorOptions) -> String {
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
    use super::*;

    #[test]
    fn generator_respects_options_and_length() {
        let opts = GeneratorOptions {
            length: 24,
            lowercase: true,
            uppercase: true,
            digits: true,
            symbols: true,
            exclude_ambiguous: true,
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
