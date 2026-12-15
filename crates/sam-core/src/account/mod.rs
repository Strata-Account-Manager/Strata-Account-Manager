//! Account models, group sorting, and multi-format input parser exports.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Re-export sanitize_roblosecurity_cookie helper for shared single & bulk cookie cleaning.
//! - 1.0.0 (2026-12-13): Re-export AccountRecord, status enums, group order, and input parser.

mod group_order;
mod input_parser;
mod record;
mod status;

pub use group_order::AccountGroupOrder;
pub use input_parser::{
    AccountInputParser, ParsedAccountBatch, ROBLOSECURITY_WARNING_PREFIX, RejectedInputLine,
    sanitize_roblosecurity_cookie,
};
pub use record::{
    AccountRecord, MAX_ALIAS_CHARS, MAX_DESCRIPTION_CHARS, generate_browser_tracker_id,
};
pub use status::{AccountHealthStatus, AccountLoginSource, CookieAgingStage, SavedWindowRect};
