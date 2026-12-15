//! Central `ToolRegistry` cataloging all account tools, categories, and credential requirements.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Register OpenMultiBrowserTool (`open_multi_browser`) as the 26th built-in tool.
//! - 1.0.1 (2026-12-14): Register CopyFullCredentialsTool (`copy_full_credentials`) as the 25th built-in tool.
//! - 1.0.0 (2026-12-13): Initial ToolRegistry indexing all built-in account tools by ID and category.

use crate::tools::{
    ADD_MAIL_META, AUTO_AVATAR_BUNDLE_META, AVATAR_INSPECTOR_META, BUY_GAMEPASS_META,
    BUY_PAID_GAME_META, CHANGE_BIRTHDAY_META, CHANGE_DISPLAY_NAME_META, CHANGE_PASSWORD_META,
    CHECK_LIVE_META, CHECK_ROBUX_META, COPY_CREDENTIALS_META, COPY_FULL_CREDENTIALS_META,
    COPY_PASSWORD_META, COPY_USERNAME_META, CREATE_GAMEPASS_META, CredentialRequirement,
    FORMATTED_TEXT_EXPORT_META, GET_COOKIES_META, OPEN_MULTI_BROWSER_META, OUTFIT_EQUIP_META,
    PRIVACY_SOCIAL_META, PUBLISH_GAME_META, READ_MAIL_META, SIGNOUT_OTHER_SESSIONS_META,
    TWO_FACTOR_CONFIG_META, ToolCategory, ToolMetadata, UNIVERSE_PLACES_META, USER_GAMES_META,
};
use std::collections::BTreeMap;

/// Static catalog of all built-in `SAM` account tools exposed to CLI, Tauri IPC, and UI.
pub struct ToolRegistry {
    tools: BTreeMap<&'static str, ToolMetadata>,
}

impl ToolRegistry {
    /// Builds the canonical registry containing all built-in account tools.
    pub fn with_builtin_tools() -> Self {
        let builtins = [
            CHECK_LIVE_META,
            CHECK_ROBUX_META,
            GET_COOKIES_META,
            COPY_PASSWORD_META,
            COPY_CREDENTIALS_META,
            COPY_FULL_CREDENTIALS_META,
            COPY_USERNAME_META,
            FORMATTED_TEXT_EXPORT_META,
            OPEN_MULTI_BROWSER_META,
            READ_MAIL_META,
            ADD_MAIL_META,
            CHANGE_PASSWORD_META,
            SIGNOUT_OTHER_SESSIONS_META,
            CHANGE_BIRTHDAY_META,
            CHANGE_DISPLAY_NAME_META,
            TWO_FACTOR_CONFIG_META,
            PRIVACY_SOCIAL_META,
            AVATAR_INSPECTOR_META,
            AUTO_AVATAR_BUNDLE_META,
            OUTFIT_EQUIP_META,
            UNIVERSE_PLACES_META,
            USER_GAMES_META,
            PUBLISH_GAME_META,
            CREATE_GAMEPASS_META,
            BUY_GAMEPASS_META,
            BUY_PAID_GAME_META,
        ];

        let mut tools = BTreeMap::new();
        for meta in builtins {
            tools.insert(meta.id, meta);
        }
        Self { tools }
    }

    /// Returns total count of registered tools.
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// Returns true if zero tools are registered.
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }

    /// Looks up tool metadata by stable snake_case identifier.
    pub fn get(&self, tool_id: &str) -> Option<&ToolMetadata> {
        self.tools.get(tool_id)
    }

    /// Lists all registered tools in deterministic alphabetical order.
    pub fn list_all(&self) -> Vec<&ToolMetadata> {
        self.tools.values().collect()
    }

    /// Lists all registered tools belonging to `category`.
    pub fn list_by_category(&self, category: ToolCategory) -> Vec<&ToolMetadata> {
        self.tools
            .values()
            .filter(|meta| meta.category == category)
            .collect()
    }

    /// Returns all tools that strictly require `Username & Password` login credentials.
    pub fn list_password_only_tools(&self) -> Vec<&ToolMetadata> {
        self.tools
            .values()
            .filter(|meta| {
                meta.credential_requirement == CredentialRequirement::RequiresUserPassPassword
            })
            .collect()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::with_builtin_tools()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registers_all_26_builtin_tools_and_enforces_password_only_classification() {
        let registry = ToolRegistry::with_builtin_tools();
        assert_eq!(registry.len(), 26);
        assert!(registry.get("copy_password").is_some());
        assert!(registry.get("copy_full_credentials").is_some());
        assert!(registry.get("open_multi_browser").is_some());
        assert!(registry.get("create_gamepass").is_some());
        assert!(registry.get("buy_paid_game").is_some());

        let pw_only: Vec<&str> = registry
            .list_password_only_tools()
            .into_iter()
            .map(|m| m.id)
            .collect();
        assert!(pw_only.contains(&"copy_password"));
        assert!(pw_only.contains(&"copy_credentials"));
        assert!(pw_only.contains(&"copy_full_credentials"));
    }
}
