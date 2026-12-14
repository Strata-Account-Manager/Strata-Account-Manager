//! Dynamic template variable expander for batch Roblox display name updates.
//!
//! Supported placeholders (case-insensitive, with optional `:N` length / zero-pad width):
//! - `[random_char]` / `[random_char:N]` / `[random character]` — random ASCII letters (`A-Za-z`, default 4)
//! - `[random_upper]` / `[random_upper:N]` — random uppercase letters (`A-Z`, default 4)
//! - `[random_lower]` / `[random_lower:N]` — random lowercase letters (`a-z`, default 4)
//! - `[random_num]` / `[random_num:N]` / `[random number]` — random digits (`0-9`, default 4)
//! - `[random_alnum]` / `[random_alnum:N]` / `[random]` — random alphanumeric (`A-Za-z0-9`, default 4)
//! - `[random_word]` / `[word]` — short Roblox-safe name word
//! - `[username]` / `[user]` — account username sanitized for display names
//! - `[index]` / `[index:N]` / `[i]` — 1-based batch sequence number (optional zero-padding width)
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-14): Initial DisplayNameTemplate expander with Roblox 3..=20 character validation and sanitization.

use crate::error::{SamError, SamResult};
use rand::Rng;

const ALPHA_MIXED: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALPHA_UPPER: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ";
const ALPHA_LOWER: &[u8] = b"abcdefghijklmnopqrstuvwxyz";
const DIGITS: &[u8] = b"0123456789";
const ALNUM: &[u8] = b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";
const SAFE_WORDS: &[&str] = &[
    "Nova", "Vex", "Kiro", "Zyn", "Lux", "Aero", "Nyx", "Echo", "Flux", "Kaze",
    "Sora", "Valk", "Rift", "Onyx", "Pulse", "Apex", "Drift", "Volt", "Cinder", "Zen",
];

/// Expands dynamic `[...]` template variables into a valid Roblox display name (`3..=20` chars).
pub struct DisplayNameTemplate;

impl DisplayNameTemplate {
    /// Returns `true` when `input` contains at least one `[...]` template placeholder.
    pub fn has_variables(input: &str) -> bool {
        if let Some(open) = input.find('[') {
            input[open + 1..].contains(']')
        } else {
            false
        }
    }

    /// Expands `template` for an account with `username` at 1-based `batch_index` and validates
    /// Roblox display name constraints (`3..=20` chars, `A-Za-z0-9_` only, at most 1 underscore).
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
        let trimmed = template.trim();
        if trimmed.is_empty() {
            return Err(SamError::invalid_input(
                "Enter a display name or template (e.g. Strata_[random_num:4])",
            ));
        }

        let used_template = Self::has_variables(trimmed);
        let expanded = expand_tokens(trimmed, username, batch_index.max(1), rng);
        let sanitized = sanitize_roblox_display_name(&expanded, used_template);

        if sanitized.len() < 3 {
            return Err(SamError::invalid_input(format!(
                "Expanded display name '{sanitized}' is shorter than Roblox's 3-character minimum"
            )));
        }
        if sanitized.len() > 20 {
            return Err(SamError::invalid_input(format!(
                "Display name '{sanitized}' exceeds Roblox's 20-character maximum ({} chars)",
                sanitized.len()
            )));
        }
        Ok(sanitized)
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
            // Preserve unrecognized bracket content so literal text isn't silently dropped.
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
    let norm = name_part
        .to_ascii_lowercase()
        .replace(['-', ' '], "_");
    let count = arg_part
        .and_then(|s| s.parse::<usize>().ok())
        .map(|n| n.clamp(1, 16));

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
        let ch = alphabet[rng.gen_range(0..alphabet.len())] as char;
        s.push(ch);
    }
    s
}

/// Keeps only Roblox-valid characters (`A-Za-z0-9_`), enforces at most one non-edge underscore,
/// and truncates to 20 chars automatically when generated from a dynamic template.
fn sanitize_roblox_display_name(raw: &str, clamp_to_20: bool) -> String {
    let mut out = String::with_capacity(raw.len());
    let mut used_underscore = false;

    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
        } else if ch == '_' && !used_underscore && !out.is_empty() {
            out.push('_');
            used_underscore = true;
        }
    }
    while out.ends_with('_') {
        out.pop();
    }
    if clamp_to_20 && out.len() > 20 {
        out.truncate(20);
        while out.ends_with('_') {
            out.pop();
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_all_random_and_sequence_variables_within_roblox_rules()
    -> Result<(), Box<dyn std::error::Error>> {
        let r1 = DisplayNameTemplate::render("Strata_[random character:4][random number:3]", "acc", 1)?;
        assert_eq!(r1.len(), 14);
        assert!(r1.starts_with("Strata_"));
        assert!(r1[7..11].chars().all(|c| c.is_ascii_alphabetic()));
        assert!(r1[11..14].chars().all(|c| c.is_ascii_digit()));

        let r2 = DisplayNameTemplate::render("[random_word]_[index:3]", "acc", 7)?;
        assert!(r2.ends_with("_007"));
        assert!((3..=20).contains(&r2.len()));

        let r3 = DisplayNameTemplate::render("[username]_[random_alnum:4]", "ShirozDev", 2)?;
        assert!(r3.starts_with("ShirozDev_"));
        assert_eq!(r3.len(), 14);

        let r4 = DisplayNameTemplate::render("A_[random_upper:5]_[random_lower:5]_[random_num:10]", "acc", 1)?;
        assert!(r4.len() <= 20);
        assert!(r4.chars().filter(|&c| c == '_').count() <= 1);
        assert!(!r4.ends_with('_'));

        assert!(DisplayNameTemplate::render("ab", "acc", 1).is_err());
        Ok(())
    }
}
