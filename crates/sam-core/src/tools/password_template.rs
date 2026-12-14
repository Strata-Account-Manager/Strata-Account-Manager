//! Dynamic template variable expander for batch Roblox password updates.
//!
//! Supports the same `[...]` placeholder grammar as display name templates plus
//! `[random_symbol:N]` for strong randomized passwords (`>= 8` characters).
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial PasswordTemplate expander supporting batch variables and Roblox password validation.

use crate::error::{SamError, SamResult};
use rand::Rng;

const ALPHA_MIXED: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALPHA_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALPHA_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const DIGITS: &[u8] = b"0123456789";
const ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const SYMBOLS: &[u8] = b"!@#$%^&*_-+=?";
const SAFE_WORDS: &[&str] = &[
    "Nova", "Vex", "Kiro", "Zyn", "Lux", "Aero", "Nyx", "Echo", "Flux", "Kaze",
    "Sora", "Valk", "Rift", "Onyx", "Pulse", "Apex", "Drift", "Volt", "Cinder", "Zen",
];

/// Expands dynamic `[...]` template variables into a valid Roblox password (`>= 8` chars).
pub struct PasswordTemplate;

impl PasswordTemplate {
    /// Expands `template` for an account with `username` at 1-based `batch_index`.
    pub fn render(template: &str, username: &str, batch_index: usize) -> SamResult<String> {
        let mut rng = rand::thread_rng();
        Self::render_with_rng(template, username, batch_index, &mut rng)
    }

    /// Deterministic/testable renderer accepting any [`Rng`].
    pub fn render_with_rng<R: Rng + ?Sized>(
        template: &str,
        username: &str,
        batch_index: usize,
        rng: &mut R,
    ) -> SamResult<String> {
        if template.is_empty() {
            return Err(SamError::invalid_input(
                "Enter a new password or template (e.g. Strata![random_alnum:6][random_num:2])",
            ));
        }

        let expanded = expand_tokens(template, username, batch_index.max(1), rng);
        if expanded.len() < 8 {
            return Err(SamError::invalid_input(
                "New password must be at least 8 characters long",
            ));
        }
        if !username.trim().is_empty() && expanded.eq_ignore_ascii_case(username.trim()) {
            return Err(SamError::invalid_input(
                "New password cannot be identical to the account username",
            ));
        }
        if expanded.len() > 200 {
            return Err(SamError::invalid_input(
                "New password exceeds Roblox's 200-character limit",
            ));
        }
        Ok(expanded)
    }
}

fn expand_tokens<R: Rng + ?Sized>(
    input: &str,
    username: &str,
    batch_index: usize,
    rng: &mut R,
) -> String {
    let mut out = String::with_capacity(input.len() + 16);
    let mut rest = input;

    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        let Some(close) = after_open.find(']') else {
            out.push_str(&rest[open..]);
            return out;
        };
        let raw_token = &after_open[..close];
        if let Some(replacement) = resolve_token(raw_token, username, batch_index, rng) {
            out.push_str(&replacement);
        } else {
            out.push('[');
            out.push_str(raw_token);
            out.push(']');
        }
        rest = &after_open[close + 1..];
    }
    out.push_str(rest);
    out
}

fn resolve_token<R: Rng + ?Sized>(
    raw_token: &str,
    username: &str,
    batch_index: usize,
    rng: &mut R,
) -> Option<String> {
    let (name_part, arg_part) = match raw_token.split_once(':') {
        Some((l, r)) => (l.trim(), Some(r.trim())),
        None => (raw_token.trim(), None),
    };
    let norm = name_part.to_ascii_lowercase().replace(['-', ' '], "_");
    let count = arg_part
        .and_then(|s| s.parse::<usize>().ok())
        .map(|n| n.clamp(1, 32));

    match norm.as_str() {
        "random_char" | "random_character" | "random_characters" | "rand_char" | "letter"
        | "letters" | "a_z" => Some(sample_chars(ALPHA_MIXED, count.unwrap_or(4), rng)),
        "random_upper" | "rand_upper" | "upper" => {
            Some(sample_chars(ALPHA_UPPER, count.unwrap_or(4), rng))
        }
        "random_lower" | "rand_lower" | "lower" => {
            Some(sample_chars(ALPHA_LOWER, count.unwrap_or(4), rng))
        }
        "random_num" | "random_number" | "random_numbers" | "rand_num" | "num" | "number"
        | "digits" | "0_9" => Some(sample_chars(DIGITS, count.unwrap_or(4), rng)),
        "random_alnum" | "random_alphanumeric" | "rand_alnum" | "random" | "rand" => {
            Some(sample_chars(ALNUM, count.unwrap_or(4), rng))
        }
        "random_symbol" | "rand_symbol" | "symbol" | "sym" => {
            Some(sample_chars(SYMBOLS, count.unwrap_or(2), rng))
        }
        "random_word" | "rand_word" | "word" => {
            let pick = SAFE_WORDS[rng.gen_range(0..SAFE_WORDS.len())];
            Some(pick.to_owned())
        }
        "username" | "user" => Some(username.to_owned()),
        "index" | "i" | "seq" => {
            if let Some(width) = count {
                Some(format!("{batch_index:0width$}"))
            } else {
                Some(batch_index.to_string())
            }
        }
        _ => None,
    }
}

fn sample_chars<R: Rng + ?Sized>(alphabet: &[u8], len: usize, rng: &mut R) -> String {
    let mut s = String::with_capacity(len);
    for _ in 0..len {
        s.push(alphabet[rng.gen_range(0..alphabet.len())] as char);
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_password_variables_and_enforces_minimum_length()
    -> Result<(), Box<dyn std::error::Error>> {
        let pw = PasswordTemplate::render("Strata![random_char:4][random_num:3]_[index:2]", "alice", 5)?;
        assert_eq!(pw.len(), 17);
        assert!(pw.starts_with("Strata!"));
        assert!(pw.ends_with("_05"));
        assert!(PasswordTemplate::render("short", "alice", 1).is_err());
        assert!(PasswordTemplate::render("alice1234", "alice1234", 1).is_err());
        Ok(())
    }
}
