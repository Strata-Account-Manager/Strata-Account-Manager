/**
 * Strictly typed Tauri v2 IPC client for Strata Account Manager (SAM).
 *
 * @version 1.0.22
 * Changelog:
 * - 1.0.22 (2026-12-16): Add sequential batch game launch/cancel, OS protocol handler diagnostics, macOS APFS slot cleanup, Linux Sober profile management, per-account Android package override, and native Android/iOS deep-link & package detection IPC bindings.
 * - 1.0.21 (2026-12-16): Add ExtensionErrorCategory, ExtensionFailureDetailDto, ExtensionImportResultDto, manifest icon/disabled/storage-sync fields, and 6 Desktop extension import/mutation IPC bindings.
 * - 1.0.20 (2026-12-16): Add typed DTOs and IPC bindings for Chromium discovery, Chrome 137+ external browser launch outcome, multi-format extension sync, link pasting, and profile extension import.
 * - 1.0.19 (2026-12-15): Add typed IPC bindings for silent account avatars, Top 20 playing experiences, 4-tier 1-field Join Link resolver, 5-OS deep-link dispatch, GitHub update notice, and safe external URL opening.
 * - 1.0.18 (2026-12-15): Add email_one_time_code & passkey login sources, VietnamLoginAdvisory.provider, Email OTP / Multi-Browser / 5-OS Export / ExperiencePicker / Birthdate IPC bindings.
 * - 1.0.17 (2026-12-15): Expose has_hba_key and session_ip_country on AccountViewDto and add optional rebindHba flag on authOpenIsolatedWebview.
 * - 1.0.16 (2026-12-15): Add live_session_connected, live_transport_label, challenge_kind to PendingChallengeDto, add challengeRefresh IPC binding, and allow optional password/totp_secret in vaultUpdateAccountMeta.
 * - 1.0.15 (2026-12-15): Add vaultImportAccountsBytes IPC binding for native iOS/Android 6-format account import.
 * - 1.0.14 (2026-12-15): Add PeerConnectionStatus, RevokedPeerNotice, syncConfirmPeerDisconnect, syncDismissDisconnectNotice, Debug Lab IPC bindings, and lightweight opt-in IPC latency telemetry.
 * - 1.0.13 (2026-12-14): Add optional batch uses parameter to authIssueVnContinueOnce and fix serversListUniversePlaces field name (`id` matching Rust UniverseSubPlace).
 * - 1.0.12 (2026-12-14): Add typed bindings for multi-account batch copy (tools_run_copy_batch) and global 7-method interactive 2FA challenge queue (challenge_list_pending, challenge_send_code, challenge_submit_and_replay, challenge_dismiss).
 * - 1.0.11 (2026-12-14): Add `policy_updated_utc` and `last_sync_error` to `PairedPeerView` and make `pin` optional in `syncJoinPairingOffer` for automatic PIN extraction.
 * - 1.0.10 (2026-12-14): Add Android Multi-Instance package slot & mobile deep-link IPC bindings (`mobileListAndroidSlots`, `mobileUpsertAndroidSlot`, `mobileDeleteAndroidSlot`, `mobileBuildLaunchUri`).
 * - 1.0.9 (2026-12-14): Add `iroh_node_id`, `host_iroh_id`, `p2p_ready`, and `p2p_endpoint_id` to Multi-Device Sync DTOs.
 * - 1.0.8 (2026-12-14): Add Multi-Device E2E Sync types and IPC methods (`syncGetState`, `syncUpdateSettings`, `syncCreatePairingOffer`, `syncJoinPairingOffer`, `syncSetPeerMode`, `syncRunNow`, `syncUnpairDevice`, `syncUnpairAll`).
 * - 1.0.7 (2026-12-14): Switch 6-format export/import IPC bindings to native OS Save As / Open File dialogs (`vaultExportAccountsWithDialog`, `vaultImportAccountsWithDialog`).
 * - 1.0.6 (2026-12-14): Add 6-format portable account export/import IPC bindings (vaultExportAccountsFormat, vaultImportAccountsFormat, systemOpenExportsFolder).
 * - 1.0.5 (2026-12-14): Add created_utc, is_banned, BatchUserInspectItemDto, and serversInspectUsersBatch IPC binding.
 * - 1.0.4 (2026-12-14): Add ExplorerStateDto persistence IPC, resolved username fields on UserOutfitsLookupDto, and username-or-ID queries for Outfit Viewer & Player Finder.
 * - 1.0.3 (2026-12-14): Align ToolCategory, CredentialRequirement, ToolOutcome, AuditEntry, BatchExecutionReport, QuickLogin QR/poll, and UserOutfitsLookupDto with Rust backend.
 * - 1.0.2 (2026-12-13): Add direct credential/cookie login, external Chromium + CRX sync, Server Explorer, full 24-tool dispatcher, and Start with Windows IPC bindings.
 * - 1.0.1 (2026-12-13): Match ToolWarningPopup JSON keys (account_id, actual_login_source) with sam-core.
 */

import { invoke } from '@tauri-apps/api/core';

export interface DetectedChromiumBrowserDto {
  path: string;
  display_name: string;
  brand: 'chrome_for_testing' | 'chromium' | 'brave' | 'edge' | 'google_chrome' | 'custom';
  version: string | null;
  major_version: number | null;
  load_support: 'cli_flags_supported' | 'chrome137_cdp_fallback' | 'custom_unverified';
  support_note: string;
  priority_rank: number;
  is_custom: boolean;
}

export type ExtensionErrorCategory =
  | 'corrupted_archive'
  | 'missing_manifest'
  | 'invalid_extension'
  | 'download_failed'
  | 'unsupported_file'
  | 'load_blocked'
  | 'io_error';

export interface ExtensionFailureDetailDto {
  source_label: string;
  category: ExtensionErrorCategory;
  message: string;
  hint: string;
}

export interface InstalledExtensionRecordDto {
  key: string;
  name: string;
  version: string;
  manifest_version: number;
  source_kind: 'archive_crx' | 'archive_zip' | 'store_link' | 'direct_crx_link' | 'unpacked_folder';
  source_label: string;
  store_id: string | null;
  content_hash: string | null;
  unpacked_dir: string | null;
  description: string | null;
  icon_data_uri: string | null;
  enabled: boolean;
  status: 'active' | 'disabled' | 'duplicate' | 'error';
  detail: string | null;
}

export interface ExtensionSyncSummaryDto {
  active_dirs: string[];
  active_launch_paths: string[];
  items: InstalledExtensionRecordDto[];
  downloaded_count: number;
  unpacked_count: number;
  removed_count: number;
  disabled_count: number;
  skipped_duplicates: string[];
  errors: string[];
  failure_details: ExtensionFailureDetailDto[];
  logs: Array<{ level: string; message: string }>;
}

export interface ProfileExtensionCandidateDto {
  extension_id: string;
  name: string;
  version: string;
  manifest_version: number;
  profile_name: string;
  source_dir: string;
  store_url: string;
  icon_data_uri: string | null;
}

export interface ExtensionsStatusDto {
  extensions_dir: string;
  browsers: DetectedChromiumBrowserDto[];
  custom_browser_path: string;
  auto_import_profile_extensions: boolean;
  storage_sync_enabled: boolean;
  summary: ExtensionSyncSummaryDto;
  profile_candidates: ProfileExtensionCandidateDto[];
}

export interface ExtensionImportResultDto {
  imported_count: number;
  skipped_duplicates: number;
  failures: ExtensionFailureDetailDto[];
  status: ExtensionsStatusDto;
}

export type ExternalBrowserLaunchOutcomeDto =
  | { outcome: 'vietnam_warning'; advisory: VietnamLoginAdvisory }
  | {
      outcome: 'launched';
      pid: number;
      browser_name: string;
      browser_path: string;
      load_mode: 'none' | 'cli_flags' | 'cdp_loaded' | 'cdp_blocked' | string;
      loaded_extensions: string[];
      extension_warning: string | null;
      pre_sync_files: number;
    };

export interface SerializableError {
  code: string;
  message: string;
  retryable: boolean;
}

export interface SamCommandResponse<T> {
  ok: boolean;
  data: T | null;
  error: SerializableError | null;
}

export type AccountLoginSource =
  | 'user_pass'
  | 'email_one_time_code'
  | 'passkey'
  | 'quick_login'
  | 'cookie'
  | 'browser_interactive';

export type AccountHealthStatus =
  | 'pending'
  | 'checking'
  | 'valid'
  | 'invalid_credentials'
  | 'captcha_required'
  | 'security_check'
  | 'banned_temporary'
  | 'banned_permanent'
  | 'rate_limited'
  | 'error';

export type CookieAgingStage = string | Record<string, unknown>;

export interface AccountViewDto {
  account_id: string;
  user_id: number | null;
  username: string;
  display_name: string | null;
  alias: string;
  description: string;
  group: string;
  display_group: string;
  sort_order: number;
  login_source: AccountLoginSource;
  has_password: boolean;
  has_cookie: boolean;
  has_totp: boolean;
  has_hba_key: boolean;
  session_ip_country: string | null;
  status: AccountHealthStatus;
  status_detail: string;
  robux_balance: number | null;
  pending_robux: number | null;
  email_masked: string | null;
  browser_tracker_id: string;
  cookie_aging_stage: CookieAgingStage;
  saved_place_id: number | null;
  saved_job_id: string | null;
  preferred_android_package: string | null;
  no_cookie_refresh: boolean;
  custom_fields: Record<string, string>;
}

export interface ExportTransferResultDto {
  file_path: string;
  file_name: string;
  account_count: number;
  size_bytes: number;
}

export interface ImportTransferResultDto {
  imported_count: number;
  format: string;
  file_name: string;
}

export interface VaultStatusDto {
  vault_exists: boolean;
  unlocked: boolean;
  account_count: number;
}

export interface VietnamLoginAdvisory {
  title: string;
  body: string;
  touchpoint: string;
  connection_mode: string;
  country_code: string;
  detected_country_label: string;
  exit_ip: string;
  masked_exit_ip: string;
  provider?: string;
}

export interface EmailOtpChallengeDto {
  email: string;
  session_token: string;
}

export interface MultiBrowserAccountResultDto {
  account_id: string;
  username: string;
  status: string;
  detail: string;
}

export interface MultiBrowserLaunchDto {
  requested: number;
  opened: number;
  skipped_or_failed: number;
  mode: string;
  vietnam_advisory: VietnamLoginAdvisory | null;
  items: MultiBrowserAccountResultDto[];
}

export interface CreatorExperienceDto {
  universe_id: number;
  root_place_id: number | null;
  name: string;
  privacy_type: string;
  is_public: boolean;
}

export interface CurrentBirthdateDto {
  birthYear: number;
  birthMonth: number;
  birthDay: number;
}

export type RegionVerdict =
  | {
      verdict: 'allowed';
      observation: { exit_ip: string; country_code: string; country_name: string | null; provider: string };
      used_one_time_override: boolean;
    }
  | ({ verdict: 'vietnam_warning' } & VietnamLoginAdvisory);

export interface ToolWarningPopup {
  tool_id: string;
  title: string;
  message: string;
  account_id: string;
  account_label: string;
  actual_login_source: AccountLoginSource;
}

export interface ToolMetadata {
  id: string;
  name: string;
  description: string;
  category: 'inspection_and_export' | 'account_security' | 'social_and_avatar' | 'creator_and_economy';
  supports_batch: boolean;
  credential_requirement: 'any_account' | 'requires_cookie' | 'requires_user_pass_password';
}

export type ToolOutcome =
  | { kind: 'success'; summary: string; data?: Record<string, unknown> | null }
  | ({ kind: 'warning_popup' } & ToolWarningPopup)
  | { kind: 'interactive_challenge_required'; reason: string; fallback_url?: string | null }
  | { kind: 'failed'; reason: string }
  | { kind: 'cancelled' };

export interface BatchAccountResult {
  account_id: string;
  account_label: string;
  outcome: ToolOutcome;
}

export interface BatchProgressEvent {
  tool_id: string;
  total: number;
  completed: number;
  latest: BatchAccountResult;
}

export interface BatchWarningPopupSummary {
  title: string;
  message: string;
  warnings: ToolWarningPopup[];
}

export interface BatchExecutionReport {
  tool_id: string;
  total: number;
  succeeded: number;
  failed: number;
  cancelled: number;
  interactive_queue: string[];
  warning_popup_summary: BatchWarningPopupSummary | null;
  results: BatchAccountResult[];
}

export interface AvatarSnapshotDto {
  avatar_type: string;
  wearing_asset_ids: number[];
  headshot_url: string | null;
}

export interface UserOutfitsLookupDto {
  resolved_user_id: number;
  resolved_username: string;
  resolved_display_name: string;
  created_utc: string | null;
  is_banned: boolean;
  outfits: Array<{ id: number; name: string; isEditable?: boolean; is_editable?: boolean }>;
  current_avatar: AvatarSnapshotDto | null;
}

export interface BatchUserInspectItemDto {
  query: string;
  ok: boolean;
  error: string | null;
  resolved_user_id: number;
  resolved_username: string;
  resolved_display_name: string;
  created_utc: string | null;
  is_banned: boolean;
  outfits: Array<{ id: number; name: string; isEditable?: boolean; is_editable?: boolean }>;
  current_avatar: AvatarSnapshotDto | null;
}

export interface ExplorerStateDto {
  sub_tab: string;
  place_id: string;
  target_user_query: string;
  vip_link: string;
  universe_id: string;
  outfit_query: string;
}

export interface QuickLoginStartDto {
  code: string;
  expiration_time: string | null;
  status: string;
  qr_png_base64: string | null;
}

export interface QuickLoginPollDto {
  status: string;
  account_name: string | null;
  account: AccountViewDto | null;
  detail: string;
}

export type ClipboardToolResultDto =
  | { kind: 'copied'; clipboard_text: string; summary: string }
  | { kind: 'warning_popup'; popup: ToolWarningPopup };

export interface BatchCopyResultDto {
  clipboard_text: string;
  copied_count: number;
  warnings: ToolWarningPopup[];
  summary: string;
}

export type TwoStepMediaType =
  | 'authenticator'
  | 'email'
  | 'sms'
  | 'recovery_code'
  | 'cross_device'
  | 'passkey'
  | 'security_key'
  | 'unknown';

export interface ChallengeMethodOption {
  media_type: TwoStepMediaType;
  label: string;
  requires_code_input: boolean;
  supports_send_code: boolean;
  requires_browser: boolean;
  is_primary: boolean;
}

export interface PendingChallengeDto {
  pending_id: string;
  account_id: string;
  username: string;
  display_name: string;
  tool_id: string;
  reason: string;
  challenge_kind: string | Record<string, string>;
  action_type: string;
  live_session_connected: boolean;
  live_transport_label: string;
  fallback_url: string | null;
  available_methods: ChallengeMethodOption[];
}

export interface ChallengeReplayResultDto {
  account_id: string;
  username: string;
  tool_id: string;
  outcome: ToolOutcome;
}

export interface ProxyViewDto {
  id: string;
  name: string;
  scheme: string;
  host: string;
  port: number;
  display_endpoint: string;
  has_auth: boolean;
  health_state: 'untested' | 'online' | 'offline' | 'auth_failed' | 'timeout';
  exit_ip: string | null;
  country_code: string | null;
  latency_ms: number | null;
  notes: string;
}

export interface ClientChannelInfo {
  id: string;
  display_name: string;
  executable_path: string;
  client_settings_dir: string | null;
  available: boolean;
}

export interface MultiInstanceStatus {
  supported: boolean;
  enabled: boolean;
  singleton_guard_active: boolean;
  closed_remote_handles: number;
  cookies_773_locked?: boolean;
  active_handler?: string | null;
  warning?: string | null;
}

export interface BatchLaunchItemInput {
  account_id: string;
  target: Record<string, unknown>;
}

export interface BatchLaunchProgressEvent {
  index: number;
  total: number;
  account_id: string;
  username: string;
  stage: 'launching' | 'launched' | 'failed' | 'waiting' | 'cancelled';
  pid: number;
  channel_label: string | null;
  error: string | null;
  delay_ms: number;
}

export interface BatchLaunchItemOutcome {
  account_id: string;
  username: string;
  handle: {
    pid: number;
    account_id: string;
    browser_tracker_id: string;
    channel_label: string;
    redacted_uri_preview: string;
  } | null;
  error: string | null;
}

export interface BatchLaunchSummary {
  total: number;
  succeeded: number;
  failed: number;
  cancelled: boolean;
  items: BatchLaunchItemOutcome[];
}

export interface ProtocolHandlerDto {
  os_platform: string;
  kind: string;
  display_name: string;
  executable_path: string | null;
  launch_mode: string;
  cloned_slots: number;
}

export interface LinuxSoberProfileDto {
  profile_id: string;
  path: string;
  size_kb: number;
  has_shared_assets: boolean;
}

export interface DetectedAndroidPackageDto {
  package_name: string;
  label: string;
  installed: boolean;
}

export interface AndroidInstalledScanDto {
  packages: DetectedAndroidPackageDto[];
  has_multiple_user_profiles: boolean;
  user_profile_count: number;
}

export interface MobileNativeLaunchResultDto {
  launched: boolean;
  used_fallback: boolean;
  method: string;
  resolved_package: string | null;
  error_detail: string | null;
  primary_uri: string;
  fallback_uri: string;
}

export interface RunningSessionInfo {
  pid: number;
  browser_tracker_id: string | null;
  log_file_path: string | null;
  memory_mb: number | null;
}

export interface RuntimeSummaryDto {
  app_name: string;
  app_abbreviation: string;
  version: string;
  os_platform: string;
  data_dir: string;
  loopback_api_running: boolean;
  loopback_api_addr: string | null;
  notch_visible: boolean;
}

export interface ConfigItemDto {
  key: string;
  description: string;
  value: boolean | number | string;
  immutable: boolean;
}

export interface QrPairingPayload {
  version: number;
  desktop_endpoint: string;
  offer_id: string;
  desktop_public_key_b64: string;
  one_time_pin: string;
  expires_at_utc: string;
}

export interface AuditEntry {
  timestamp_utc: string;
  level: string;
  category: string;
  message: string;
  account_id?: string | null;
}

export type DeviceKind = 'desktop' | 'mobile';

export type SyncMode = 'two_way' | 'one_way_local_to_peer' | 'one_way_peer_to_local' | 'paused';

export type PeerConnectionStatus = 'active' | 'disconnected_by_peer';

export interface RevokedPeerNotice {
  session_id: string;
  peer_device_id: string;
  peer_name: string;
  peer_iroh_id: string | null;
  disconnected_by_name: string;
  disconnected_at_utc: string;
}

export interface PairedPeerView {
  session_id: string;
  peer_device_id: string;
  peer_name: string;
  peer_kind: DeviceKind;
  lan_endpoint: string;
  iroh_node_id: string | null;
  relay_url: string | null;
  sync_mode: SyncMode;
  policy_updated_utc: string | null;
  paired_at_utc: string;
  last_sync_utc: string | null;
  last_sync_transport: string | null;
  last_sync_error: string | null;
  peer_status: PeerConnectionStatus;
  disconnected_by_name: string | null;
  disconnected_at_utc: string | null;
}

export interface DevicePairingOffer {
  version: number;
  offer_id: string;
  host_device_id: string;
  host_name: string;
  host_kind: DeviceKind;
  lan_endpoint: string;
  host_iroh_id: string | null;
  relay_url: string | null;
  host_public_key_b64: string;
  one_time_pin: string;
  expires_at_utc: string;
}

export interface DeviceSyncStateDto {
  device_id: string;
  device_name: string;
  device_kind: DeviceKind;
  lan_ip: string;
  listen_port: number;
  listener_running: boolean;
  p2p_ready: boolean;
  p2p_endpoint_id: string | null;
  auto_sync_enabled: boolean;
  sync_interval_secs: number;
  default_relay_url: string | null;
  peers: PairedPeerView[];
  recent_disconnects: RevokedPeerNotice[];
}

export interface SyncMergeStatsDto {
  added_locally: number;
  updated_locally: number;
  deleted_locally: number;
  pushed_to_peer: number;
}

export interface SyncPeerOutcomeDto {
  session_id: string;
  peer_name: string;
  transport: string;
  local_modified: boolean;
  stats: SyncMergeStatsDto;
  error: string | null;
  peer_disconnected: boolean;
}

export interface DebugModeStatusDto {
  enabled: boolean;
  has_vault_snapshot: boolean;
  snapshot_account_count: number;
  os_platform: string;
}

export interface DebugAssertionDto {
  label: string;
  passed: boolean;
  detail: string;
}

export interface LiveDieRoundTripReportDto {
  username: string;
  all_passed: boolean;
  assertions: DebugAssertionDto[];
}

export interface IpcTimingSample {
  cmd: string;
  ok: boolean;
  ms: number;
  at: string;
}

export const ipcTelemetrySamples: IpcTimingSample[] = [];
let ipcTelemetryEnabled = false;
export function setIpcTelemetryEnabled(enabled: boolean): void {
  ipcTelemetryEnabled = enabled;
}

export interface AndroidPackageSlotDto {
  slot_id: string;
  label: string;
  package_name: string;
  notes: string;
  builtin: boolean;
}

export type JoinLinkKind = 'vip_private_server' | 'experience_invite' | 'experience_details';

export interface ResolvedJoinLinkDto {
  kind: JoinLinkKind;
  place_id: number | null;
  instance_id: string | null;
  private_server_link_code: string | null;
  access_code: string | null;
  share_code: string | null;
  share_type: string | null;
  share_deep_link_fallback: string | null;
}

export interface TopPlayingExperienceDto {
  rank: number;
  universe_id: number;
  root_place_id: number;
  name: string;
  player_count: number;
  genre: string;
  icon_data_uri: string | null;
}

export interface TopPlayingResponseDto {
  fetched_at_utc: string | null;
  from_cache: boolean;
  items: TopPlayingExperienceDto[];
}

export interface LaunchOutcomeDto {
  account_id: string;
  username: string;
  pid: number;
  channel_label: string;
  redacted_uri_preview: string;
  dispatch_uri?: string | null;
  fallback_uri?: string | null;
}

export interface MobileDeepLinkDispatchDto {
  target_os: string;
  primary_uri: string;
  fallback_uri: string;
  android_package: string | null;
}

export interface UpdateNoticeDto {
  update_available: boolean;
  current_version: string;
  latest_version: string;
  release_url: string;
  summary: string;
  etag: string | null;
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

async function callCommand<T>(cmd: string, args?: Record<string, unknown>): Promise<SamCommandResponse<T>> {
  if (!isTauriRuntime()) {
    return {
      ok: false,
      data: null,
      error: {
        code: 'platform_unsupported',
        message: 'Desktop Tauri runtime is not active in browser-only preview mode.',
        retryable: false,
      },
    };
  }
  if (!ipcTelemetryEnabled) {
    return invoke<SamCommandResponse<T>>(cmd, args);
  }
  const t0 = performance.now();
  const res = await invoke<SamCommandResponse<T>>(cmd, args);
  ipcTelemetrySamples.unshift({
    cmd,
    ok: Boolean(res?.ok),
    ms: Math.round((performance.now() - t0) * 10) / 10,
    at: new Date().toLocaleTimeString(),
  });
  if (ipcTelemetrySamples.length > 40) ipcTelemetrySamples.length = 40;
  return res;
}

export const samApi = {
  // Vault & Importers
  vaultStatus: () => callCommand<VaultStatusDto>('vault_status'),
  vaultUnlockOrCreate: (masterPassword?: string) =>
    callCommand<VaultStatusDto>('vault_unlock_or_create', { masterPassword: masterPassword ?? null }),
  vaultListAccounts: () => callCommand<AccountViewDto[]>('vault_list_accounts'),
  vaultAddAccountsBulk: (rawLines: string, defaultGroup?: string) =>
    callCommand<number>('vault_add_accounts_bulk', { rawLines, defaultGroup: defaultGroup ?? null }),
  vaultUpdateAccountMeta: (input: {
    account_id: string;
    alias?: string;
    description?: string;
    group?: string;
    no_cookie_refresh?: boolean;
    saved_place_id?: number;
    saved_job_id?: string;
    password?: string;
    totp_secret?: string;
    preferred_android_package?: string;
  }) => callCommand<AccountViewDto>('vault_update_account_meta', { input }),
  vaultDeleteAccounts: (accountIds: string[]) =>
    callCommand<number>('vault_delete_accounts', { accountIds }),
  vaultImportLegacyRam: (accountDataPath: string, password?: string) =>
    callCommand<number>('vault_import_legacy_ram', { accountDataPath, password: password ?? null }),
  vaultImportExternalBundle: (accountsJsonPath: string, proxiesJsonPath?: string) =>
    callCommand<[number, number]>('vault_import_external_bundle', {
      accountsJsonPath,
      proxiesJsonPath: proxiesJsonPath ?? null,
    }),
  vaultExportAccountsWithDialog: (
    format: string,
    includePasswords: boolean,
    includeCookies: boolean,
  ) =>
    callCommand<ExportTransferResultDto | null>('vault_export_accounts_with_dialog', {
      format,
      includePasswords,
      includeCookies,
    }),
  vaultImportAccountsWithDialog: (format: string) =>
    callCommand<ImportTransferResultDto | null>('vault_import_accounts_with_dialog', {
      format,
    }),
  vaultImportAccountsBytes: (format: string, fileName: string, bytes: number[]) =>
    callCommand<ImportTransferResultDto>('vault_import_accounts_bytes', {
      format,
      fileName,
      bytes,
    }),
  systemOpenExportsFolder: () => callCommand<string>('system_open_exports_folder'),

  // Auth, VietnamLoginGuard & Isolated WebView
  authCheckVietnamGuard: (touchpoint: string, proxyId?: string) =>
    callCommand<RegionVerdict>('auth_check_vietnam_guard', { touchpoint, proxyId: proxyId ?? null }),
  authRecheckVietnamGuard: (touchpoint: string, proxyId?: string) =>
    callCommand<RegionVerdict>('auth_recheck_vietnam_guard', { touchpoint, proxyId: proxyId ?? null }),
  authIssueVnContinueOnce: (touchpoint: string, proxyId?: string, uses?: number) =>
    callCommand<{ token_id: string }>('auth_issue_vn_continue_once', {
      touchpoint,
      proxyId: proxyId ?? null,
      uses: uses ?? null,
    }),
  authOpenIsolatedWebview: (
    accountId: string,
    targetUrl?: string,
    proxyId?: string,
    overrideTokenId?: string,
    rebindHba?: boolean,
    expectedLoginSource?: AccountLoginSource,
  ) =>
    callCommand<unknown>('auth_open_isolated_webview', {
      accountId,
      targetUrl: targetUrl ?? null,
      proxyId: proxyId ?? null,
      overrideTokenId: overrideTokenId ?? null,
      rebindHba: rebindHba ?? null,
      expectedLoginSource: expectedLoginSource ?? null,
    }),
  authOpenMultiBrowser: (
    accountIds: string[],
    targetUrl?: string,
    overrideTokenId?: string,
  ) =>
    callCommand<MultiBrowserLaunchDto>('auth_open_multi_browser', {
      accountIds,
      targetUrl: targetUrl ?? null,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authSendEmailOtp: (email: string, overrideTokenId?: string) =>
    callCommand<EmailOtpChallengeDto>('auth_send_email_otp', {
      email,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authVerifyEmailOtp: (code: string, group?: string, overrideTokenId?: string) =>
    callCommand<{ account: AccountViewDto; detail: string }>('auth_verify_email_otp', {
      code,
      group: group ?? null,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authStartQuickLogin: (overrideTokenId?: string) =>
    callCommand<QuickLoginStartDto>('auth_start_quick_login', {
      overrideTokenId: overrideTokenId ?? null,
    }),
  authPollQuickLogin: (group?: string, overrideTokenId?: string) =>
    callCommand<QuickLoginPollDto>('auth_poll_quick_login', {
      group: group ?? null,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authCancelQuickLogin: () => callCommand<boolean>('auth_cancel_quick_login'),
  authApproveQuickLogin: (accountId: string, code: string, overrideTokenId?: string) =>
    callCommand<string>('auth_approve_quick_login', {
      accountId,
      code,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authLoginCredentials: (args: {
    username: string;
    password: string;
    totpSecret?: string;
    group?: string;
    savePassword?: boolean;
    overrideTokenId?: string;
  }) =>
    callCommand<{ account: AccountViewDto; detail: string }>('auth_login_credentials', {
      username: args.username,
      password: args.password,
      totpSecret: args.totpSecret ?? null,
      group: args.group ?? null,
      savePassword: args.savePassword ?? true,
      overrideTokenId: args.overrideTokenId ?? null,
    }),
  authLoginCookie: (args: {
    cookie: string;
    group?: string;
    alias?: string;
    overrideTokenId?: string;
  }) =>
    callCommand<{ account: AccountViewDto; detail: string }>('auth_login_cookie', {
      cookie: args.cookie,
      group: args.group ?? null,
      alias: args.alias ?? null,
      overrideTokenId: args.overrideTokenId ?? null,
    }),
  authLaunchExternalChromium: (
    accountId: string,
    browserExe?: string,
    startUrl?: string,
    proxyId?: string,
    overrideTokenId?: string,
  ) =>
    callCommand<ExternalBrowserLaunchOutcomeDto>('auth_launch_external_chromium', {
      accountId,
      browserExe: browserExe ?? null,
      startUrl: startUrl ?? null,
      proxyId: proxyId ?? null,
      overrideTokenId: overrideTokenId ?? null,
    }),
  authSyncExtensionsFolder: () =>
    callCommand<ExtensionSyncSummaryDto>('auth_sync_extensions_folder'),
  extensionsGetStatus: () =>
    callCommand<ExtensionsStatusDto>('extensions_get_status'),
  extensionsAddLinks: (rawText: string) =>
    callCommand<ExtensionsStatusDto>('extensions_add_links', { rawText }),
  extensionsOpenFolder: () =>
    callCommand<string>('extensions_open_folder'),
  extensionsSetEnabled: (key: string, enabled: boolean) =>
    callCommand<ExtensionsStatusDto>('extensions_set_enabled', { key, enabled }),
  extensionsRemove: (key: string) =>
    callCommand<ExtensionsStatusDto>('extensions_remove', { key }),
  extensionsOpenItemFolder: (path: string) =>
    callCommand<string>('extensions_open_item_folder', { path }),
  extensionsPickAndImportFiles: () =>
    callCommand<ExtensionImportResultDto | null>('extensions_pick_and_import_files'),
  extensionsPickAndImportFolder: () =>
    callCommand<ExtensionImportResultDto | null>('extensions_pick_and_import_folder'),
  extensionsImportDroppedPaths: (paths: string[]) =>
    callCommand<ExtensionImportResultDto>('extensions_import_dropped_paths', { paths }),
  extensionsScanProfileInstalled: () =>
    callCommand<ProfileExtensionCandidateDto[]>('extensions_scan_profile_installed'),
  extensionsImportFromProfile: (extensionIds?: string[]) =>
    callCommand<ExtensionsStatusDto>('extensions_import_from_profile', {
      extensionIds: extensionIds ?? null,
    }),
  extensionsPickCustomBrowser: () =>
    callCommand<DetectedChromiumBrowserDto | null>('extensions_pick_custom_browser'),
  extensionsClearCustomBrowser: () =>
    callCommand<ExtensionsStatusDto>('extensions_clear_custom_browser'),

  // Servers, VIP, Player Finder, Universe & Outfits
  serversFetchList: (args: {
    placeId: number;
    vip: boolean;
    ascending: boolean;
    excludeFull: boolean;
    cursor?: string;
    accountId?: string;
  }) =>
    callCommand<{
      nextPageCursor?: string | null;
      data: Array<{
        id: string;
        maxPlayers: number;
        playing: number;
        fps?: number | null;
        ping?: number | null;
        accessCode?: string | null;
        name?: string | null;
      }>;
    }>('servers_fetch_list', {
      placeId: args.placeId,
      vip: args.vip,
      ascending: args.ascending,
      excludeFull: args.excludeFull,
      cursor: args.cursor ?? null,
      accountId: args.accountId ?? null,
    }),
  serversProbeRegionPing: (accountId: string, placeId: number, jobId: string, isTeleport = false) =>
    callCommand<{ job_id: string; machine_address: string; server_port: number; tcp_ping_ms: number | null }>(
      'servers_probe_region_ping',
      { accountId, placeId, jobId, isTeleport },
    ),
  serversResolveVipLink: (rawUrl: string) =>
    callCommand<{
      place_id: number | null;
      private_server_link_code: string | null;
      access_code: string | null;
    }>('servers_resolve_vip_link', { rawUrl }),
  serversResolveJoinLink: (rawUrl: string, accountId?: string) =>
    callCommand<ResolvedJoinLinkDto>('servers_resolve_join_link', {
      rawUrl,
      accountId: accountId ?? null,
    }),
  serversGetTopPlayingExperiences: (forceRefresh = false) =>
    callCommand<TopPlayingResponseDto>('servers_get_top_playing_experiences', {
      forceRefresh,
    }),
  mediaGetAccountAvatars: (userIds: number[], forceRefresh = false) =>
    callCommand<Record<string, string>>('media_get_account_avatars', {
      userIds,
      forceRefresh,
    }),
  mediaPruneUnusedAvatars: (activeUserIds: number[]) =>
    callCommand<number>('media_prune_unused_avatars', { activeUserIds }),
  serversPlayerFinderScan: (placeId: number, targetQuery: string) =>
    callCommand<{
      job_id: string;
      matched_token: string;
      avatar_url: string;
      servers_scanned: number;
    } | null>('servers_player_finder_scan', { placeId, targetQuery }),
  serversListUniversePlaces: (universeId: number, accountId?: string) =>
    callCommand<Array<{ id: number; universeId?: number; name: string; description: string }>>(
      'servers_list_universe_places',
      {
        universeId,
        accountId: accountId ?? null,
      },
    ),
  serversFetchUserOutfits: (userQuery: string, accountId?: string) =>
    callCommand<UserOutfitsLookupDto>('servers_fetch_user_outfits', {
      userQuery,
      accountId: accountId ?? null,
    }),
  serversInspectUsersBatch: (rawQueries: string, accountId?: string) =>
    callCommand<BatchUserInspectItemDto[]>('servers_inspect_users_batch', {
      rawQueries,
      accountId: accountId ?? null,
    }),
  serversEquipOutfit: (accountId: string, outfitId: number) =>
    callCommand<{
      outfit_id: number;
      equipped_assets: number;
      missing_assets: Array<{ asset_id: number; name: string; price_robux: number | null; product_id: number | null }>;
    }>('servers_equip_outfit', { accountId, outfitId }),

  // Proxies
  proxyListAll: () => callCommand<ProxyViewDto[]>('proxy_list_all'),
  proxyImportLines: (rawLines: string) =>
    callCommand<{ imported: number; duplicates: number; invalid_lines: number }>('proxy_import_lines', {
      rawLines,
    }),
  proxyDelete: (proxyId: string) => callCommand<boolean>('proxy_delete', { proxyId }),
  proxyMultiCheck: (proxyIds?: string[], concurrency?: number) =>
    callCommand<ProxyViewDto[]>('proxy_multi_check', {
      proxyIds: proxyIds ?? null,
      concurrency: concurrency ?? 16,
    }),
  proxyAssignAccounts: (
    accountIds: string[],
    mode: string,
    proxyId?: string,
    poolId?: string,
    allowIpCollision = false,
  ) =>
    callCommand<number>('proxy_assign_accounts', {
      accountIds,
      mode,
      proxyId: proxyId ?? null,
      poolId: poolId ?? null,
      allowIpCollision,
    }),

  // Launcher & Multi-Instance
  launcherDiscoverChannels: () => callCommand<ClientChannelInfo[]>('launcher_discover_channels'),
  launcherSetMultiInstance: (enabled: boolean) =>
    callCommand<MultiInstanceStatus>('launcher_set_multi_instance', { enabled }),
  launcherMultiInstanceStatus: () =>
    callCommand<MultiInstanceStatus>('launcher_multi_instance_status'),
  launcherSetCookies773Lock: (enabled: boolean) =>
    callCommand<boolean>('launcher_set_cookies_773_lock', { enabled }),
  launcherListRunningSessions: () =>
    callCommand<RunningSessionInfo[]>('launcher_list_running_sessions'),
  launcherArrangeWindows: (monitors: Array<{ x: number; y: number; width: number; height: number }>) =>
    callCommand<number>('launcher_arrange_windows', { monitors }),
  launcherPatchFastFlags: (
    clientSettingsDir: string,
    targetFps: number | null,
    customFlags: Record<string, unknown>,
  ) =>
    callCommand<string>('launcher_patch_fast_flags', {
      clientSettingsDir,
      targetFps,
      customFlags,
    }),
  launcherLaunchAccount: (
    accountId: string,
    target: Record<string, unknown>,
    preferredExecutable?: string,
    androidPackage?: string,
    useChooser?: boolean,
    launchAdjacent?: boolean,
  ) =>
    callCommand<LaunchOutcomeDto>('launcher_launch_account', {
      accountId,
      target,
      preferredExecutable: preferredExecutable ?? null,
      androidPackage: androidPackage ?? null,
      useChooser: useChooser ?? null,
      launchAdjacent: launchAdjacent ?? null,
    }),
  launcherLaunchBatch: (
    items: BatchLaunchItemInput[],
    delayMs?: number,
    preferredExecutable?: string,
  ) =>
    callCommand<BatchLaunchSummary>('launcher_launch_batch', {
      items,
      delayMs: delayMs ?? null,
      preferredExecutable: preferredExecutable ?? null,
    }),
  launcherCancelBatch: () => callCommand<boolean>('launcher_cancel_batch'),
  launcherGetProtocolHandler: () => callCommand<ProtocolHandlerDto>('launcher_get_protocol_handler'),
  launcherListLinuxSoberProfiles: () =>
    callCommand<LinuxSoberProfileDto[]>('launcher_list_linux_sober_profiles'),
  launcherDeleteLinuxSoberProfile: (profileId: string) =>
    callCommand<boolean>('launcher_delete_linux_sober_profile', { profileId }),
  launcherCleanupMacOsSlots: () => callCommand<number>('launcher_cleanup_macos_slots'),

  // 26 Account Tools, Batch Copy & Interactive 2FA Challenge Queue
  toolsListCatalog: () => callCommand<ToolMetadata[]>('tools_list_catalog'),
  toolsExportAccountsWithDialog: (
    accountIds: string[],
    format: string,
    includePasswords: boolean,
    includeCookies: boolean,
  ) =>
    callCommand<ExportTransferResultDto | null>('tools_export_accounts_with_dialog', {
      accountIds,
      format,
      includePasswords,
      includeCookies,
    }),
  toolsListAccountExperiences: (accountId: string) =>
    callCommand<CreatorExperienceDto[]>('tools_list_account_experiences', { accountId }),
  toolsFetchAccountBirthdate: (accountId: string) =>
    callCommand<CurrentBirthdateDto>('tools_fetch_account_birthdate', { accountId }),
  toolsRunCopyPassword: (accountId: string) =>
    callCommand<ClipboardToolResultDto>('tools_run_copy_password', { accountId }),
  toolsRunCopyCredentials: (accountId: string) =>
    callCommand<ClipboardToolResultDto>('tools_run_copy_credentials', { accountId }),
  toolsRunCopyUsername: (accountId: string) =>
    callCommand<ClipboardToolResultDto>('tools_run_copy_username', { accountId }),
  toolsRunCopyBatch: (toolId: string, accountIds: string[]) =>
    callCommand<BatchCopyResultDto>('tools_run_copy_batch', { toolId, accountIds }),
  toolsRunCheckLiveBatch: (accountIds: string[], overrideTokenId?: string) =>
    callCommand<BatchExecutionReport>('tools_run_check_live_batch', {
      accountIds,
      overrideTokenId: overrideTokenId ?? null,
    }),
  toolsRunCheckRobuxBatch: (accountIds: string[]) =>
    callCommand<BatchExecutionReport>('tools_run_check_robux_batch', { accountIds }),
  toolsRunBatchGeneric: (
    toolId: string,
    accountIds: string[],
    params: Record<string, unknown>,
    concurrency?: number,
  ) =>
    callCommand<BatchExecutionReport>('tools_run_batch_generic', {
      toolId,
      accountIds,
      params,
      concurrency: concurrency ?? 6,
    }),
  toolsCancelActiveBatch: () => callCommand<boolean>('tools_cancel_active_batch'),
  toolsExecuteSingle: (toolId: string, accountId: string, params: Record<string, unknown>) =>
    callCommand<ToolOutcome>('tools_execute_single', { toolId, accountId, params }),
  challengeListPending: () => callCommand<PendingChallengeDto[]>('challenge_list_pending'),
  challengeSendCode: (pendingId: string, mediaType: TwoStepMediaType) =>
    callCommand<string>('challenge_send_code', { pendingId, mediaType }),
  challengeRefresh: (pendingId: string) =>
    callCommand<PendingChallengeDto>('challenge_refresh', { pendingId }),
  challengeSubmitAndReplay: (pendingId: string, mediaType: TwoStepMediaType, code: string) =>
    callCommand<ChallengeReplayResultDto>('challenge_submit_and_replay', {
      pendingId,
      mediaType,
      code,
    }),
  challengeDismiss: (pendingId: string) =>
    callCommand<boolean>('challenge_dismiss', { pendingId }),

  // System, Pairing, Loopback API, Autostart, Notch & Logs
  systemGetRuntimeSummary: () => callCommand<RuntimeSummaryDto>('system_get_runtime_summary'),
  systemGetConfigEntries: () => callCommand<ConfigItemDto[]>('system_get_config_entries'),
  systemSetConfigValue: (key: string, value: boolean | number | string) =>
    callCommand<boolean>('system_set_config_value', { key, value }),
  systemCreateMobilePairingQr: (ttlSeconds?: number) =>
    callCommand<QrPairingPayload>('system_create_mobile_pairing_qr', { ttlSeconds: ttlSeconds ?? 180 }),
  systemListPairedDevices: () => callCommand<Array<[string, string]>>('system_list_paired_devices'),
  systemRevokePairedDevice: (sessionId: string) =>
    callCommand<boolean>('system_revoke_paired_device', { sessionId }),
  systemToggleLoopbackApi: (
    enabled: boolean,
    port?: number,
    bearerToken?: string,
    permissions?: {
      allow_get_accounts: boolean;
      allow_launch: boolean;
      allow_edit: boolean;
      allow_get_cookie: boolean;
    },
  ) =>
    callCommand<string | null>('system_toggle_loopback_api', {
      enabled,
      port: port ?? 7963,
      bearerToken: bearerToken ?? null,
      permissions: permissions ?? null,
    }),
  systemToggleFloatingNotch: (visible: boolean) =>
    callCommand<boolean>('system_toggle_floating_notch', { visible }),
  systemGetRecentAuditLogs: () => callCommand<AuditEntry[]>('system_get_recent_audit_logs'),
  systemGetAutostart: () => callCommand<boolean>('system_get_autostart'),
  systemSetAutostart: (enabled: boolean, startMinimized = false) =>
    callCommand<boolean>('system_set_autostart', { enabled, startMinimized }),
  systemDiscoverExternalBrowsers: () => callCommand<string[]>('system_discover_external_browsers'),
  systemLoadExplorerState: () => callCommand<ExplorerStateDto>('system_load_explorer_state'),
  systemSaveExplorerState: (payload: ExplorerStateDto) =>
    callCommand<boolean>('system_save_explorer_state', { payload }),
  systemCheckUpdateNotice: (previousEtag?: string | null, force = false) =>
    callCommand<UpdateNoticeDto | null>('system_check_update_notice', {
      previousEtag: previousEtag ?? null,
      force,
    }),
  systemOpenExternalUrl: (url: string) =>
    callCommand<boolean>('system_open_external_url', { url }),

  // Multi-Device E2E Sync
  syncGetState: () => callCommand<DeviceSyncStateDto>('sync_get_state'),
  syncUpdateSettings: (args: {
    deviceName?: string;
    autoSyncEnabled?: boolean;
    syncIntervalSecs?: number;
    defaultRelayUrl?: string;
  }) =>
    callCommand<DeviceSyncStateDto>('sync_update_settings', {
      deviceName: args.deviceName ?? null,
      autoSyncEnabled: args.autoSyncEnabled ?? null,
      syncIntervalSecs: args.syncIntervalSecs ?? null,
      defaultRelayUrl: args.defaultRelayUrl ?? null,
    }),
  syncCreatePairingOffer: (ttlSeconds = 180) =>
    callCommand<DevicePairingOffer>('sync_create_pairing_offer', { ttlSeconds }),
  syncJoinPairingOffer: (offerJson: string, pin?: string) =>
    callCommand<PairedPeerView>('sync_join_pairing_offer', { offerJson, pin: pin?.trim() || null }),
  syncSetPeerMode: (sessionId: string, mode: SyncMode) =>
    callCommand<PairedPeerView>('sync_set_peer_mode', { sessionId, mode }),
  syncRunNow: (sessionId?: string) =>
    callCommand<SyncPeerOutcomeDto[]>('sync_run_now', { sessionId: sessionId ?? null }),
  syncUnpairDevice: (sessionId: string) =>
    callCommand<RevokedPeerNotice | null>('sync_unpair_device', { sessionId }),
  syncUnpairAll: () => callCommand<number>('sync_unpair_all'),
  syncConfirmPeerDisconnect: (sessionId: string) =>
    callCommand<boolean>('sync_confirm_peer_disconnect', { sessionId }),
  syncDismissDisconnectNotice: (sessionId?: string) =>
    callCommand<number>('sync_dismiss_disconnect_notice', { sessionId: sessionId ?? null }),

  // Opt-in Debug Lab (disabled by default in standard mode)
  debugGetMode: () => callCommand<DebugModeStatusDto>('debug_get_mode'),
  debugSetMode: (enabled: boolean) => callCommand<DebugModeStatusDto>('debug_set_mode', { enabled }),
  debugSnapshotVault: () => callCommand<number>('debug_snapshot_vault'),
  debugRestoreVault: () => callCommand<number>('debug_restore_vault'),
  debugSetAccountState: (args: {
    accountId: string;
    status: AccountHealthStatus;
    statusDetail?: string;
    agingDays?: number;
    loginSource?: AccountLoginSource;
    ensureDummyCookie?: boolean;
  }) =>
    callCommand<AccountViewDto>('debug_set_account_state', {
      accountId: args.accountId,
      status: args.status,
      statusDetail: args.statusDetail ?? null,
      agingDays: args.agingDays ?? null,
      loginSource: args.loginSource ?? null,
      ensureDummyCookie: args.ensureDummyCookie ?? null,
    }),
  debugRunLiveDieRoundtrip: (accountId: string) =>
    callCommand<LiveDieRoundTripReportDto>('debug_run_live_die_roundtrip', { accountId }),
  debugInjectMockPeer: (peerName?: string, mobile = true, disconnectedByRemote = false) =>
    callCommand<PairedPeerView>('debug_inject_mock_peer', {
      peerName: peerName ?? null,
      mobile,
      disconnectedByRemote,
    }),
  debugClearMockPeers: () => callCommand<number>('debug_clear_mock_peers'),
  debugInjectMockChallenge: (accountId?: string) =>
    callCommand<string>('debug_inject_mock_challenge', { accountId: accountId ?? null }),

  // Mobile Deep-Links & Android Multi-Instance Package Slots
  mobileListAndroidSlots: () => callCommand<AndroidPackageSlotDto[]>('mobile_list_android_slots'),
  mobileUpsertAndroidSlot: (label: string, packageName: string, notes?: string) =>
    callCommand<AndroidPackageSlotDto[]>('mobile_upsert_android_slot', {
      label,
      packageName,
      notes: notes ?? null,
    }),
  mobileDeleteAndroidSlot: (slotId: string) =>
    callCommand<AndroidPackageSlotDto[]>('mobile_delete_android_slot', { slotId }),
  mobileBuildLaunchUri: (placeId: number, jobId?: string, packageName?: string) =>
    callCommand<string>('mobile_build_launch_uri', {
      placeId,
      jobId: jobId ?? null,
      packageName: packageName ?? null,
    }),
  mobileDispatchLaunchTarget: (target: Record<string, unknown>, androidPackage?: string) =>
    callCommand<MobileDeepLinkDispatchDto>('mobile_dispatch_launch_target', {
      target,
      androidPackage: androidPackage ?? null,
    }),
  mobileDetectInstalledPackages: () =>
    callCommand<AndroidInstalledScanDto>('mobile_detect_installed_packages'),
  mobileLaunchDeepLink: (
    target: Record<string, unknown>,
    androidPackage?: string,
    useChooser?: boolean,
    launchAdjacent?: boolean,
  ) =>
    callCommand<MobileNativeLaunchResultDto>('mobile_launch_deep_link', {
      target,
      androidPackage: androidPackage ?? null,
      useChooser: useChooser ?? null,
      launchAdjacent: launchAdjacent ?? null,
    }),
};
