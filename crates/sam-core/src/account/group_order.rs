//! Hidden numeric prefix group sorting (`0..999`, e.g., `"007 Bank"` -> `"Bank"`).
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-13): Remove internal task and legacy references from module docs.
//! - 1.0.0 (2026-12-13): Initial AccountGroupOrder supporting optional numeric prefix ordering.

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;

/// Parsed account group key supporting optional hidden numeric sort prefixes (`0..=999`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountGroupOrder {
    /// Original group string persisted in the vault (e.g., `"007 Bank"`).
    pub raw_group: String,
    /// Optional numeric rank extracted from 1 to 3 leading ASCII digits (`0..=999`).
    pub sort_rank: Option<u16>,
    /// Clean label shown in the sidebar with the leading numeric prefix stripped.
    pub display_name: String,
}

impl AccountGroupOrder {
    /// Parses a raw group label into its numeric sort rank and clean UI display name.
    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self {
                raw_group: "Default".to_owned(),
                sort_rank: None,
                display_name: "Default".to_owned(),
            };
        }

        let digit_count = trimmed
            .bytes()
            .take_while(|b| b.is_ascii_digit())
            .count();

        if (1..=3).contains(&digit_count)
            && digit_count < trimmed.len()
            && let Ok(rank) = trimmed[..digit_count].parse::<u16>()
        {
            let rest = trimmed[digit_count..].trim_start();
            let display = if rest.is_empty() {
                trimmed.to_owned()
            } else {
                rest.to_owned()
            };
            return Self {
                raw_group: trimmed.to_owned(),
                sort_rank: Some(rank),
                display_name: display,
            };
        }

        Self {
            raw_group: trimmed.to_owned(),
            sort_rank: None,
            display_name: trimmed.to_owned(),
        }
    }
}

impl Ord for AccountGroupOrder {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self.sort_rank, other.sort_rank) {
            (Some(a), Some(b)) => a
                .cmp(&b)
                .then_with(|| {
                    self.display_name
                        .to_ascii_lowercase()
                        .cmp(&other.display_name.to_ascii_lowercase())
                })
                .then_with(|| self.raw_group.cmp(&other.raw_group)),
            (Some(_), None) => Ordering::Less,
            (None, Some(_)) => Ordering::Greater,
            (None, None) => self
                .display_name
                .to_ascii_lowercase()
                .cmp(&other.display_name.to_ascii_lowercase())
                .then_with(|| self.raw_group.cmp(&other.raw_group)),
        }
    }
}

impl PartialOrd for AccountGroupOrder {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sorts_numeric_prefixed_groups_before_alphabetical_groups() {
        let mut groups = vec![
            AccountGroupOrder::parse("Default"),
            AccountGroupOrder::parse("67 Dead"),
            AccountGroupOrder::parse("007 Bank"),
            AccountGroupOrder::parse("1Main"),
            AccountGroupOrder::parse("Alpha"),
        ];
        groups.sort();

        let displays: Vec<&str> = groups.iter().map(|g| g.display_name.as_str()).collect();
        assert_eq!(displays, vec!["Main", "Bank", "Dead", "Alpha", "Default"]);
        assert_eq!(groups[0].sort_rank, Some(1));
        assert_eq!(groups[1].sort_rank, Some(7));
        assert_eq!(groups[2].sort_rank, Some(67));
        assert_eq!(groups[3].sort_rank, None);
    }

    #[test]
    fn leaves_four_digit_prefixes_as_plain_group_names() {
        let parsed = AccountGroupOrder::parse("2026 Events");
        assert_eq!(parsed.sort_rank, None);
        assert_eq!(parsed.display_name, "2026 Events");
    }
}
