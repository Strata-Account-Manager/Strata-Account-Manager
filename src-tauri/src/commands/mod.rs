//! Typed Tauri IPC command groups for Strata Account Manager (`SAM`).
//!
//! @version 1.0.18
//! Changelog:
//! - 1.0.18 (2026-12-16): Register launcher_batch_commands and mobile_deep_link_commands.
//! - 1.0.17 (2026-12-16): Register extension_import_commands for validated File Picker, Folder Picker, and Drag & Drop imports.
//! - 1.0.16 (2026-12-16): Register extension_profile_commands for profile extension import and custom Chromium picker.
//! - 1.0.15 (2026-12-16): Register extension_commands and external_chromium_commands for full Chromium extension management and Chrome 137+ CDP handling.
//! - 1.0.14 (2026-12-15): Register media_commands and update_and_links_commands for silent avatars/Top 20 charts, GitHub update notices, and 5-OS external URL opening.
//! - 1.0.13 (2026-12-15): Register account_upsert_dedup, email_otp_commands, experience_picker_commands, file_export_dialog, multi_browser_commands, and tool_executor_creator.
//! - 1.0.12 (2026-12-15): Register challenge_dto module for interactive 2FA challenge DTOs.
//! - 1.0.11 (2026-12-15): Wire debug_commands module for opt-in Debug Lab mode.
//! - 1.0.10 (2026-12-14): Wire challenge_commands and maintenance_runtime modules.
//! - 1.0.9 (2026-12-14): Wire mobile_launch_commands for Android Multi-Instance package slots and mobile deep-links.
//! - 1.0.8 (2026-12-14): Wire sync_runtime alongside sync_commands.
//! - 1.0.7 (2026-12-14): Wire sync_commands for Multi-Device E2E Sync.
//! - 1.0.6 (2026-12-14): Wire transfer_commands for 6-format portable account export/import.
//! - 1.0.5 (2026-12-14): Wire outfit_commands and tool_params modules.
//! - 1.0.4 (2026-12-14): Wire quick_login_commands and shared tool_executor modules.
//! - 1.0.3 (2026-12-13): Wire desktop_integration_commands module.
//! - 1.0.2 (2026-12-13): Wire auth_login_commands, servers_commands, and tools_dispatch_commands.
//! - 1.0.1 (2026-12-13): Wire vault_dto and tools_batch_commands submodules.

pub mod account_upsert_dedup;
pub mod auth_commands;
pub mod auth_login_commands;
pub mod challenge_commands;
pub mod challenge_dto;
pub mod debug_commands;
pub mod debug_sim_commands;
pub mod desktop_integration_commands;
pub mod email_otp_commands;
pub mod experience_picker_commands;
pub mod extension_commands;
pub mod extension_import_commands;
pub mod extension_profile_commands;
pub mod external_chromium_commands;
pub mod file_export_dialog;
pub mod launcher_batch_commands;
pub mod launcher_commands;
pub mod launcher_platform_commands;
pub mod maintenance_runtime;
pub mod media_commands;
pub mod mobile_deep_link_commands;
pub mod mobile_launch_commands;
pub mod multi_browser_commands;
pub mod outfit_commands;
pub mod proxy_commands;
pub mod quick_login_commands;
pub mod servers_commands;
pub mod sync_commands;
pub mod sync_runtime;
pub mod system_commands;
pub mod tool_executor;
pub mod tool_executor_creator;
pub mod tool_params;
pub mod tools_batch_commands;
pub mod tools_commands;
pub mod tools_dispatch_commands;
pub mod transfer_commands;
pub mod update_and_links_commands;
pub mod vault_commands;
pub mod vault_dto;
