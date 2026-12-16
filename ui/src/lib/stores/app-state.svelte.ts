/**
 * Reactive Svelte 5 Runes application store for Strata Account Manager (SAM).
 *
 * @version 1.0.16
 * Changelog:
 * - 1.0.16 (2026-12-16): Remove WebView window.location.href mobile navigation (zero ERR_UNKNOWN_URL_SCHEME), wire native Kotlin/Swift mobileLaunchDeepLink with Chooser & Split-Screen prefs, add desktop batch launch controller (sam://batch-launch-progress + Cancel), and hydrate protocolHandler + 773-lock state.
 * - 1.0.15 (2026-12-16): Add Desktop-only 'extensions' WorkspaceTab, ExtensionErrorModal state, Desktop startup extensions hydration, sam://extensions-updated listener, and surface Chrome 137+ cdp_blocked warnings in ExtensionErrorModal.
 * - 1.0.14 (2026-12-16): Add reactive extensionsStatus, Chrome 137+ lastExtensionWarning banner state, refreshExtensionsStatus, and VietnamGuard-enforced openExternalChromiumBrowser.
 * - 1.0.13 (2026-12-15): Add reactive themePreset, live deviceName for dynamic greetings, silent 150x150 accountAvatars cache, SponsorModal, one-time-per-version GitHub UpdateAvailableModal state, and 5-OS universal launchGameUniversal dispatcher.
 * - 1.0.12 (2026-12-15): Silence yellow toasts on sync offline errors (console + Live Console only), add focus/online debounced VPN region refresh, add openMultiBrowser + expectedLoginSource forwarding, and hold RAM-only pendingPasswordTargets for Security Key handoff.
 * - 1.0.11 (2026-12-15): Forward optional rebindHba parameter through openAccountBrowser and VietnamLoginGuard retry callbacks.
 * - 1.0.10 (2026-12-15): Add forceRecheck option to refreshRegionStatus() so tapping the region chip busts the Geo-IP cache and reports live exit country.
 * - 1.0.9 (2026-12-15): Add zero-flash persisted Debug Mode boot hint, cross-OS triggerDebugModeReload() with fullscreen transition overlay, and sam://debug-mode-reload listener.
 * - 1.0.8 (2026-12-15): Add native ConfirmActionModal state, opt-in Debug Lab state & event log, disconnectedPeerCount badge tracking, non-blocking startup Geo-IP check, mobile-optimized hydrateAll, and disconnected_by_peer / challenge-queue-updated listeners.
 * - 1.0.7 (2026-12-14): Add vietnamPendingUses counter for bounded single-batch VietnamLoginGuard override grants.
 * - 1.0.6 (2026-12-14): Add persistent Quick Login controller (survives tab/app switches with auto-refresh & retry), global 2FA challengeQueue, unlocked openAccountBrowser helper, multi-account copyBatchWithGuard, and sam://browser-cookie-captured listener.
 * - 1.0.5 (2026-12-14): Persist `searchQuery`, `selectedGroup`, and `activeTab` across sessions in localStorage on all OSes.
 * - 1.0.4 (2026-12-14): Subscribe to real-time Tauri sync events (`sam://sync-state-changed`, `sam://vault-updated`) so both paired devices refresh live and surface offline sync errors.
 * - 1.0.3 (2026-12-14): Hydrate persisted 773-Fix lock state from ConfigRegistry alongside Multi-Instance status on startup.
 * - 1.0.2 (2026-12-14): Add root activeToolModal state for popup tool execution and switch clipboard writes to safe fallback helper.
 * - 1.0.1 (2026-12-13): Add dedicated signin workspace tab, Start with Windows state, and external browsers list.
 * - 1.0.0 (2026-12-13): Initial reactive store managing navigation, vault, proxies, tools, warnings, and toasts.
 */

import { listen } from '@tauri-apps/api/event';
import {
  samApi,
  setIpcTelemetryEnabled,
  type AccountLoginSource,
  type AccountViewDto,
  type AuditEntry,
  type BatchLaunchItemInput,
  type BatchLaunchProgressEvent,
  type ChallengeReplayResultDto,
  type ClientChannelInfo,
  type ConfigItemDto,
  type ExtensionFailureDetailDto,
  type ExtensionsStatusDto,
  type MultiInstanceStatus,
  type PendingChallengeDto,
  type ProtocolHandlerDto,
  type ProxyViewDto,
  type RuntimeSummaryDto,
  type ToolMetadata,
  type ToolWarningPopup,
  type UpdateNoticeDto,
  type VaultStatusDto,
  type VietnamLoginAdvisory,
} from '../api/tauri-client';
import { applyThemePreset, loadSavedThemePreset, type ThemePresetId } from '../theme/theme-engine';
import { copyTextToClipboard } from '../utils/clipboard';

export type WorkspaceTab =
  | 'accounts'
  | 'signin'
  | 'servers'
  | 'tools'
  | 'extensions'
  | 'proxies'
  | 'remote'
  | 'settings'
  | 'console'
  | 'debug';

export interface ExtensionErrorModalPayload {
  title: string;
  subtitle: string;
  failures: ExtensionFailureDetailDto[];
}

export interface ConfirmDialogRequest {
  title: string;
  message: string;
  detail?: string;
  confirmLabel?: string;
  cancelLabel?: string;
  tone: 'danger' | 'warn' | 'primary';
}

export interface DebugEventLogEntry {
  at: string;
  event: string;
  detail: string;
}

export interface ToastNotice {
  id: number;
  tone: 'info' | 'success' | 'warn' | 'error';
  message: string;
}

export interface InteractiveChallengePrompt {
  accountLabel: string;
  challengeType: 'totp' | 'email' | 'captcha' | 'passkey';
  reason: string;
  fallbackUrl?: string;
}

let nextToastId = 1;

function readUiPref(key: string, fallback: string): string {
  try {
    return typeof window !== 'undefined' ? (window.localStorage.getItem(`sam.ui.v1:${key}`) ?? fallback) : fallback;
  } catch {
    return fallback;
  }
}

function writeUiPref(key: string, value: string): void {
  try {
    if (typeof window !== 'undefined') {
      window.localStorage.setItem(`sam.ui.v1:${key}`, value);
    }
  } catch {
    // Ignore storage restriction.
  }
}

class SamAppStore {
  private _activeTab = $state<WorkspaceTab>(readUiPref('activeTab', 'accounts') as WorkspaceTab);
  private _searchQuery = $state(readUiPref('searchQuery', ''));
  private _selectedGroup = $state<string>(readUiPref('selectedGroup', '__ALL__'));
  selectedAccountIds = $state<string[]>([]);

  get activeTab(): WorkspaceTab {
    return this._activeTab;
  }
  set activeTab(val: WorkspaceTab) {
    this._activeTab = val;
    writeUiPref('activeTab', val);
  }

  get searchQuery(): string {
    return this._searchQuery;
  }
  set searchQuery(val: string) {
    this._searchQuery = val;
    writeUiPref('searchQuery', val);
  }

  get selectedGroup(): string {
    return this._selectedGroup;
  }
  set selectedGroup(val: string) {
    this._selectedGroup = val;
    writeUiPref('selectedGroup', val);
  }

  runtimeSummary = $state<RuntimeSummaryDto | null>(null);
  vaultStatus = $state<VaultStatusDto>({ vault_exists: false, unlocked: false, account_count: 0 });
  accounts = $state<AccountViewDto[]>([]);
  proxies = $state<ProxyViewDto[]>([]);
  toolsCatalog = $state<ToolMetadata[]>([]);
  clientChannels = $state<ClientChannelInfo[]>([]);
  configEntries = $state<ConfigItemDto[]>([]);
  auditLogs = $state<AuditEntry[]>([]);

  multiInstance = $state<MultiInstanceStatus>({
    supported: true,
    enabled: false,
    singleton_guard_active: false,
    closed_remote_handles: 0,
  });
  cookies773Locked = $state(false);
  protocolHandler = $state<ProtocolHandlerDto | null>(null);
  batchLaunchProgress = $state<BatchLaunchProgressEvent | null>(null);
  batchLaunching = $state(false);
  autostartEnabled = $state(false);
  externalBrowsers = $state<string[]>([]);
  extensionsStatus = $state<ExtensionsStatusDto | null>(null);
  lastExtensionWarning = $state<string | null>(null);
  regionCountry = $state<string>('UNKNOWN');
  regionExitIp = $state<string>('');
  regionProvider = $state<string>('');

  // Strata Liquid Glass theme, live host device name (for dynamic greeting), avatars & update notice
  themePreset = $state<ThemePresetId>(loadSavedThemePreset());
  deviceName = $state<string>(readUiPref('deviceName', ''));
  accountAvatars = $state<Record<string, string>>({});
  androidSelectedPackage = $state<string>(readUiPref('androidPackage', 'com.roblox.client'));
  androidUseChooser = $state<boolean>(readUiPref('androidUseChooser', '0') === '1');
  androidLaunchAdjacent = $state<boolean>(readUiPref('androidLaunchAdjacent', '0') === '1');
  sponsorModalOpen = $state(false);
  updateNotice = $state<UpdateNoticeDto | null>(null);
  updatePopupVisible = $state(false);
  updateChecking = $state(false);

  // Active overlays and modals
  commandPaletteOpen = $state(false);
  activeToolModal = $state<{ tool: ToolMetadata; autoRun: boolean } | null>(null);
  extensionErrorModal = $state<ExtensionErrorModalPayload | null>(null);
  vietnamAdvisory = $state<VietnamLoginAdvisory | null>(null);
  vietnamPendingCallback = $state<((overrideTokenId?: string) => Promise<void>) | null>(null);
  vietnamPendingUses = $state<number>(1);
  toolWarning = $state<ToolWarningPopup | null>(null);
  interactiveChallenge = $state<InteractiveChallengePrompt | null>(null);
  challengeQueue = $state<PendingChallengeDto[]>([]);
  challengeReplayListener: ((res: ChallengeReplayResultDto) => void) | null = null;
  pendingPasswordTargets = $state<Record<string, string>>({});
  toasts = $state<ToastNotice[]>([]);
  syncEventTick = $state(0);
  disconnectedPeerCount = $state(0);

  // Reusable native confirmation modal state (Desktop & Mobile)
  confirmDialog = $state<ConfirmDialogRequest | null>(null);
  private confirmResolver: ((accepted: boolean) => void) | null = null;

  // Opt-in Debug Lab state (OFF by default in standard mode; verified against Rust in hydrateAll)
  debugMode = $state(readUiPref('debugMode', '0') === '1');
  debugHasSnapshot = $state(false);
  debugSnapshotCount = $state(0);
  debugEvents = $state<DebugEventLogEntry[]>([]);
  reloadingMessage = $state<string | null>(null);

  // Persistent Quick Login session state (survives tab/app switches on Desktop & Mobile)
  quickLoginCode = $state('');
  quickLoginExpires = $state('');
  quickLoginQrB64 = $state<string | null>(null);
  quickLoginStatus = $state('');
  quickLoginError = $state('');
  quickLoginBusy = $state(false);
  private quickLoginTimer: ReturnType<typeof setInterval> | null = null;
  private quickLoginPollBusy = false;
  private quickLoginFailStreak = 0;
  private quickLoginGroup = '001 Main';

  private syncEventsAttached = false;
  private lastFocusRegionCheckAt = 0;

  filteredAccounts = $derived.by(() => {
    const q = this.searchQuery.trim().toLowerCase();
    return this.accounts.filter((acc) => {
      if (this.selectedGroup !== '__ALL__' && acc.group !== this.selectedGroup) {
        return false;
      }
      if (!q) return true;
      return (
        acc.username.toLowerCase().includes(q) ||
        acc.alias.toLowerCase().includes(q) ||
        acc.description.toLowerCase().includes(q) ||
        acc.display_group.toLowerCase().includes(q)
      );
    });
  });

  groupList = $derived.by(() => {
    const map = new Map<string, { raw: string; display: string; count: number }>();
    for (const acc of this.accounts) {
      const raw = acc.group || 'Default';
      const current = map.get(raw);
      if (current) {
        current.count += 1;
      } else {
        map.set(raw, { raw, display: acc.display_group || raw, count: 1 });
      }
    }
    return Array.from(map.values()).sort((a, b) => a.raw.localeCompare(b.raw));
  });

  pushToast(tone: ToastNotice['tone'], message: string): void {
    const id = nextToastId++;
    this.toasts = [...this.toasts.slice(-4), { id, tone, message }];
    setTimeout(() => {
      this.toasts = this.toasts.filter((t) => t.id !== id);
    }, 4500);
  }

  setThemePreset(id: ThemePresetId): void {
    this.themePreset = id;
    applyThemePreset(id);
  }

  setDeviceNameLocal(name: string): void {
    const cleaned = name.trim();
    this.deviceName = cleaned;
    writeUiPref('deviceName', cleaned);
  }

  setAndroidSelectedPackage(pkg: string): void {
    const cleaned = pkg.trim() || 'com.roblox.client';
    this.androidSelectedPackage = cleaned;
    writeUiPref('androidPackage', cleaned);
  }

  setAndroidUseChooser(enabled: boolean): void {
    this.androidUseChooser = enabled;
    writeUiPref('androidUseChooser', enabled ? '1' : '0');
  }

  setAndroidLaunchAdjacent(enabled: boolean): void {
    this.androidLaunchAdjacent = enabled;
    writeUiPref('androidLaunchAdjacent', enabled ? '1' : '0');
  }

  async hydrateAccountAvatars(forceRefresh = false): Promise<void> {
    const ids = this.accounts
      .map((a) => a.user_id)
      .filter((id): id is number => typeof id === 'number' && id > 0);
    if (ids.length === 0) return;
    const res = await samApi.mediaGetAccountAvatars(ids, forceRefresh);
    if (res.ok && res.data) {
      this.accountAvatars = { ...this.accountAvatars, ...res.data };
    }
  }

  async checkForUpdatesSilently(force = false): Promise<UpdateNoticeDto | null> {
    if (this.updateChecking) return this.updateNotice;
    this.updateChecking = true;
    try {
      const prevEtag = force ? null : readUiPref('updateEtag', '') || null;
      const res = await samApi.systemCheckUpdateNotice(prevEtag, force);
      if (!res.ok || !res.data) return this.updateNotice;
      const notice = res.data;
      if (notice.etag) writeUiPref('updateEtag', notice.etag);
      this.updateNotice = notice;
      if (notice.update_available) {
        const dismissed = readUiPref('dismissedUpdateVersion', '');
        if (force || dismissed !== notice.latest_version) {
          this.updatePopupVisible = true;
        }
      }
      return notice;
    } finally {
      this.updateChecking = false;
    }
  }

  dismissUpdatePopup(): void {
    if (this.updateNotice?.latest_version) {
      writeUiPref('dismissedUpdateVersion', this.updateNotice.latest_version);
    }
    this.updatePopupVisible = false;
  }

  async openUpdateRelease(): Promise<void> {
    const url =
      this.updateNotice?.release_url ||
      'https://github.com/Strata-Account-Manager/Strata-Account-Manager/releases/latest';
    this.updatePopupVisible = false;
    const res = await samApi.systemOpenExternalUrl(url);
    if (!res.ok || res.data === false) {
      if (typeof window !== 'undefined') window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  async launchGameUniversal(
    target: Record<string, unknown>,
    accountId?: string | null,
  ): Promise<boolean> {
    const os = (this.runtimeSummary?.os_platform ?? '').toLowerCase();
    const isMobile = os === 'android' || os === 'ios';
    const acc = accountId ? this.accounts.find((a) => a.account_id === accountId) : null;
    const effectiveAndroidPkg =
      os === 'android'
        ? acc?.preferred_android_package || this.androidSelectedPackage
        : undefined;
    const useChooser =
      os === 'android'
        ? this.androidUseChooser || effectiveAndroidPkg === '__CHOOSER__'
        : false;
    const launchAdjacent = os === 'android' ? this.androidLaunchAdjacent : false;

    if (accountId) {
      const res = await samApi.launcherLaunchAccount(
        accountId,
        target,
        undefined,
        effectiveAndroidPkg,
        useChooser,
        launchAdjacent,
      );
      if (!res.ok || !res.data) {
        this.pushToast('error', res.error?.message ?? 'Failed launching game.');
        return false;
      }
      this.pushToast(
        'success',
        isMobile
          ? `Launched Roblox for @${res.data.username} (${res.data.channel_label}).`
          : `Launched @${res.data.username} via ${res.data.channel_label}.`,
      );
      return true;
    }

    // Account-less universal deep link (Top 20 Playing or Link Join without selecting an account).
    if (isMobile) {
      const res = await samApi.mobileLaunchDeepLink(
        target,
        effectiveAndroidPkg,
        useChooser,
        launchAdjacent,
      );
      if (!res.ok || !res.data || !res.data.launched) {
        this.pushToast(
          'error',
          res.data?.error_detail ?? res.error?.message ?? 'Failed launching mobile Roblox client.',
        );
        return false;
      }
      this.pushToast(
        res.data.used_fallback ? 'warn' : 'success',
        res.data.error_detail ??
          `Opened Roblox (${res.data.resolved_package ?? res.data.method}).`,
      );
      return true;
    }

    const built = await samApi.mobileDispatchLaunchTarget(target);
    if (!built.ok || !built.data) {
      this.pushToast('error', built.error?.message ?? 'Failed building launch link.');
      return false;
    }
    const opened = await samApi.systemOpenExternalUrl(built.data.primary_uri);
    if (!opened.ok) {
      this.pushToast('error', opened.error?.message ?? 'Failed opening Roblox protocol link.');
      return false;
    }
    this.pushToast('success', 'Dispatched native Roblox deep link.');
    return true;
  }

  async launchAccountsBatch(
    items: BatchLaunchItemInput[],
    delayMs?: number,
  ): Promise<boolean> {
    if (items.length === 0) return false;
    const os = (this.runtimeSummary?.os_platform ?? '').toLowerCase();
    const isMobile = os === 'android' || os === 'ios';
    if (isMobile || items.length === 1) {
      return this.launchGameUniversal(items[0].target, items[0].account_id);
    }

    this.batchLaunching = true;
    this.batchLaunchProgress = null;
    try {
      const res = await samApi.launcherLaunchBatch(items, delayMs);
      if (!res.ok || !res.data) {
        this.pushToast('error', res.error?.message ?? 'Batch game launch failed.');
        return false;
      }
      const s = res.data;
      if (s.cancelled) {
        this.pushToast('warn', `Batch launch cancelled (${s.succeeded}/${s.total} launched).`);
      } else if (s.failed > 0) {
        this.pushToast('warn', `Launched ${s.succeeded}/${s.total} account(s) (${s.failed} failed — see Live Console).`);
      } else {
        this.pushToast('success', `Launched all ${s.succeeded} account(s) cleanly.`);
      }
      void this.refreshLogs();
      return s.succeeded > 0;
    } finally {
      this.batchLaunching = false;
      this.batchLaunchProgress = null;
    }
  }

  async cancelActiveBatchLaunch(): Promise<void> {
    const res = await samApi.launcherCancelBatch();
    if (res.ok && res.data) {
      this.pushToast('info', 'Stopping batch game launch…');
    }
  }

  toggleAccountSelection(accountId: string): void {
    if (this.selectedAccountIds.includes(accountId)) {
      this.selectedAccountIds = this.selectedAccountIds.filter((id) => id !== accountId);
    } else {
      this.selectedAccountIds = [...this.selectedAccountIds, accountId];
    }
  }

  selectAllFiltered(): void {
    if (this.selectedAccountIds.length === this.filteredAccounts.length) {
      this.selectedAccountIds = [];
    } else {
      this.selectedAccountIds = this.filteredAccounts.map((a) => a.account_id);
    }
  }

  recordDebugEvent(event: string, detail: string): void {
    if (!this.debugMode) return;
    this.debugEvents = [{ at: new Date().toLocaleTimeString(), event, detail }, ...this.debugEvents.slice(0, 49)];
  }

  requestConfirm(req: ConfirmDialogRequest): Promise<boolean> {
    if (this.confirmResolver) {
      this.confirmResolver(false);
      this.confirmResolver = null;
    }
    this.confirmDialog = req;
    return new Promise<boolean>((resolve) => {
      this.confirmResolver = resolve;
    });
  }

  resolveConfirm(accepted: boolean): void {
    const fn = this.confirmResolver;
    this.confirmResolver = null;
    this.confirmDialog = null;
    if (fn) fn(accepted);
  }

  async refreshDebugStatus(): Promise<void> {
    const res = await samApi.debugGetMode();
    if (res.ok && res.data) {
      this.debugMode = res.data.enabled;
      writeUiPref('debugMode', res.data.enabled ? '1' : '0');
      this.debugHasSnapshot = res.data.has_vault_snapshot;
      this.debugSnapshotCount = res.data.snapshot_account_count;
      setIpcTelemetryEnabled(res.data.enabled);
    }
  }

  async setDebugMode(enabled: boolean): Promise<void> {
    const res = await samApi.debugSetMode(enabled);
    if (res.ok && res.data) {
      this.debugMode = res.data.enabled;
      writeUiPref('debugMode', res.data.enabled ? '1' : '0');
      this.debugHasSnapshot = res.data.has_vault_snapshot;
      this.debugSnapshotCount = res.data.snapshot_account_count;
      setIpcTelemetryEnabled(res.data.enabled);
      if (enabled) {
        this.recordDebugEvent('debug_mode', 'SAM Debug Lab activated');
        this.activeTab = 'debug';
        this.pushToast('warn', 'Debug Lab Mode enabled — interactive diagnostic controls unlocked.');
      } else {
        if (this.activeTab === 'debug') this.activeTab = 'accounts';
        this.pushToast('info', 'Exited Debug Lab Mode.');
      }
    }
  }

  async triggerDebugModeReload(enabled: boolean, skipBackendPersist = false): Promise<void> {
    if (!skipBackendPersist) {
      await samApi.debugSetMode(enabled);
    }
    this.debugMode = enabled;
    writeUiPref('debugMode', enabled ? '1' : '0');
    setIpcTelemetryEnabled(enabled);
    this.activeTab = enabled ? 'debug' : 'accounts';
    this.reloadingMessage = enabled
      ? 'Entering SAM Debug Lab Mode — Reloading application…'
      : 'Returning to Standard Mode — Reloading application…';
    if (typeof window !== 'undefined') {
      setTimeout(() => {
        window.location.reload();
      }, 240);
    }
  }

  async refreshSyncBadgeCount(): Promise<void> {
    const res = await samApi.syncGetState();
    if (res.ok && res.data) {
      this.disconnectedPeerCount = res.data.peers.filter((p) => p.peer_status === 'disconnected_by_peer').length;
      this.setDeviceNameLocal(res.data.device_name);
    }
  }

  async refreshChallengeQueue(): Promise<void> {
    const res = await samApi.challengeListPending();
    if (res.ok && res.data) {
      this.challengeQueue = res.data;
    }
  }

  async hydrateAll(): Promise<void> {
    const [summaryRes, vaultRes, toolsRes, proxiesRes, cfgRes, dbgRes, syncRes] = await Promise.all([
      samApi.systemGetRuntimeSummary(),
      samApi.vaultStatus(),
      samApi.toolsListCatalog(),
      samApi.proxyListAll(),
      samApi.systemGetConfigEntries(),
      samApi.debugGetMode(),
      samApi.syncGetState(),
    ]);

    if (summaryRes.ok && summaryRes.data) this.runtimeSummary = summaryRes.data;
    if (vaultRes.ok && vaultRes.data) this.vaultStatus = vaultRes.data;
    if (toolsRes.ok && toolsRes.data) this.toolsCatalog = toolsRes.data;
    if (proxiesRes.ok && proxiesRes.data) this.proxies = proxiesRes.data;
    if (dbgRes.ok && dbgRes.data) {
      this.debugMode = dbgRes.data.enabled;
      writeUiPref('debugMode', dbgRes.data.enabled ? '1' : '0');
      this.debugHasSnapshot = dbgRes.data.has_vault_snapshot;
      this.debugSnapshotCount = dbgRes.data.snapshot_account_count;
      setIpcTelemetryEnabled(dbgRes.data.enabled);
      if (!dbgRes.data.enabled && this.activeTab === 'debug') {
        this.activeTab = 'accounts';
      }
    }
    if (syncRes.ok && syncRes.data) {
      this.disconnectedPeerCount = syncRes.data.peers.filter((p) => p.peer_status === 'disconnected_by_peer').length;
      this.setDeviceNameLocal(syncRes.data.device_name);
    }
    if (cfgRes.ok && cfgRes.data) {
      this.configEntries = cfgRes.data;
      const lockEntry = cfgRes.data.find((e) => e.key === 'launch.cookies_773_lock_enabled');
      if (lockEntry && typeof lockEntry.value === 'boolean') {
        this.cookies773Locked = lockEntry.value;
      }
    }

    const os = (this.runtimeSummary?.os_platform ?? '').toLowerCase();
    const isDesktop = os !== 'ios' && os !== 'android';
    if (isDesktop) {
      void Promise.all([
        samApi.launcherDiscoverChannels(),
        samApi.launcherMultiInstanceStatus(),
        samApi.launcherGetProtocolHandler(),
        samApi.systemGetAutostart(),
        samApi.systemDiscoverExternalBrowsers(),
        samApi.extensionsGetStatus(),
      ]).then(([channelsRes, miRes, handlerRes, autoRes, extRes, extStatusRes]) => {
        if (channelsRes.ok && channelsRes.data) this.clientChannels = channelsRes.data;
        if (miRes.ok && miRes.data) {
          this.multiInstance = miRes.data;
          if (typeof miRes.data.cookies_773_locked === 'boolean') {
            this.cookies773Locked = miRes.data.cookies_773_locked;
          }
        }
        if (handlerRes.ok && handlerRes.data) this.protocolHandler = handlerRes.data;
        if (autoRes.ok && autoRes.data !== null) this.autostartEnabled = autoRes.data;
        if (extRes.ok && extRes.data) this.externalBrowsers = extRes.data;
        if (extStatusRes.ok && extStatusRes.data) this.extensionsStatus = extStatusRes.data;
      });
    } else if (this.activeTab === 'extensions') {
      this.activeTab = 'accounts';
    }

    if (this.vaultStatus.unlocked) {
      await this.refreshAccounts();
    }
    // Non-blocking background Geo-IP and one-time-per-version GitHub release check.
    void this.refreshRegionStatus();
    void this.checkForUpdatesSilently(false);
  }

  async attachSyncEvents(): Promise<void> {
    if (this.syncEventsAttached) return;
    this.syncEventsAttached = true;
    try {
      await listen<{ kind: string; detail: string; error: string | null }>(
        'sam://sync-state-changed',
        (event) => {
          this.syncEventTick += 1;
          const payload = event.payload;
          if (!payload) return;
          this.recordDebugEvent('sam://sync-state-changed', `${payload.kind}: ${payload.detail}`);
          if (payload.kind === 'paired') {
            this.pushToast('success', `Paired with "${payload.detail}" — Two-Way sync active.`);
            void this.refreshSyncBadgeCount();
          } else if (payload.kind === 'disconnected_by_peer') {
            void this.refreshSyncBadgeCount();
            this.pushToast(
              'warn',
              payload.error ?? `Device "${payload.detail}" disconnected from you — open Sync to confirm removal.`,
            );
          } else if (payload.kind === 'unpaired') {
            void this.refreshSyncBadgeCount();
          } else if (payload.kind === 'offline_error' && payload.error) {
            // Log sync transport failures quietly to Live Console + DevTools without intrusive toast alerts.
            console.warn('[SAM Sync]', payload.error);
            void this.refreshLogs();
          }
        },
      );
      await listen('sam://vault-updated', () => {
        this.recordDebugEvent('sam://vault-updated', 'Vault state changed');
        if (this.vaultStatus.unlocked) {
          void this.refreshAccounts();
        }
      });
      await listen('sam://challenge-queue-updated', () => {
        this.recordDebugEvent('sam://challenge-queue-updated', 'Interactive 2FA challenge queued');
        void this.refreshChallengeQueue();
      });
      await listen('sam://extensions-updated', () => {
        this.recordDebugEvent('sam://extensions-updated', 'Extensions folder synchronized');
        void this.refreshExtensionsStatus();
      });
      await listen<BatchLaunchProgressEvent>('sam://batch-launch-progress', (event) => {
        if (event.payload) {
          this.batchLaunchProgress = event.payload;
        }
      });
      await listen<boolean>('sam://debug-mode-reload', (event) => {
        const enable = Boolean(event.payload);
        if (!this.reloadingMessage) {
          void this.triggerDebugModeReload(enable, true);
        }
      });
      await listen<{ account_id: string; username: string }>(
        'sam://browser-cookie-captured',
        (event) => {
          const uname = event.payload?.username || 'account';
          this.recordDebugEvent('sam://browser-cookie-captured', `@${uname}`);
          this.pushToast('success', `Captured live cookie for @${uname} and released browser memory.`);
          void this.refreshAccounts();
          void this.refreshLogs();
        },
      );
    } catch {
      // Browser preview without Tauri event runtime.
    }
    if (typeof document !== 'undefined') {
      document.addEventListener('visibilitychange', () => {
        if (document.visibilityState === 'visible') {
          if (this.quickLoginCode) void this.pollQuickLoginOnce();
          void this.refreshRegionStatusOnFocus();
        }
      });
    }
    if (typeof window !== 'undefined') {
      window.addEventListener('focus', () => {
        void this.refreshRegionStatusOnFocus();
      });
      window.addEventListener('online', () => {
        void this.refreshRegionStatus(true);
      });
    }
  }

  async refreshAccounts(): Promise<void> {
    const res = await samApi.vaultListAccounts();
    if (res.ok && res.data) {
      this.accounts = res.data;
      this.vaultStatus = { ...this.vaultStatus, unlocked: true, account_count: res.data.length };
      void this.hydrateAccountAvatars(false);
    }
  }

  async refreshProxies(): Promise<void> {
    const res = await samApi.proxyListAll();
    if (res.ok && res.data) this.proxies = res.data;
  }

  async refreshLogs(): Promise<void> {
    const res = await samApi.systemGetRecentAuditLogs();
    if (res.ok && res.data) this.auditLogs = res.data;
  }

  async refreshConfig(): Promise<void> {
    const res = await samApi.systemGetConfigEntries();
    if (res.ok && res.data) this.configEntries = res.data;
  }

  async refreshRegionStatusOnFocus(): Promise<void> {
    const now = Date.now();
    if (now - this.lastFocusRegionCheckAt < 20_000) return;
    this.lastFocusRegionCheckAt = now;
    await this.refreshRegionStatus(false);
  }

  async refreshRegionStatus(forceRecheck = false): Promise<void> {
    const res = forceRecheck
      ? await samApi.authRecheckVietnamGuard('browser_interactive_login')
      : await samApi.authCheckVietnamGuard('browser_interactive_login');
    if (res.ok && res.data) {
      if (res.data.verdict === 'vietnam_warning') {
        this.regionCountry = 'VN';
        this.regionExitIp = res.data.masked_exit_ip;
        this.regionProvider = res.data.provider ?? '';
        if (forceRecheck) this.pushToast('warn', `Exit IP region: Vietnam (VN — ${res.data.masked_exit_ip}).`);
      } else {
        this.regionCountry = res.data.observation.country_code;
        this.regionExitIp = res.data.observation.exit_ip;
        this.regionProvider = res.data.observation.provider ?? '';
        if (forceRecheck) this.pushToast('success', `Exit IP region: ${res.data.observation.country_code}.`);
      }
    } else if (forceRecheck) {
      this.pushToast('warn', res.error?.message ?? 'Could not probe exit IP region right now.');
    }
  }

  openToolModal(tool: ToolMetadata, autoRun = false): void {
    this.activeToolModal = { tool, autoRun };
  }

  openExtensionErrorModal(title: string, subtitle: string, failures: ExtensionFailureDetailDto[]): void {
    if (failures.length === 0) return;
    this.extensionErrorModal = { title, subtitle, failures };
  }

  closeExtensionErrorModal(): void {
    this.extensionErrorModal = null;
  }

  async refreshPendingChallenges(): Promise<void> {
    const res = await samApi.challengeListPending();
    if (res.ok && res.data) {
      this.challengeQueue = res.data;
    }
  }

  async openAccountBrowser(
    accountId: string,
    label: string,
    targetUrl?: string,
    proxyId?: string,
    overrideTokenId?: string,
    rebindHba?: boolean,
    expectedLoginSource?: AccountLoginSource,
  ): Promise<void> {
    const acc = this.accounts.find((a) => a.account_id === accountId);
    const isLive = !rebindHba && Boolean(acc && acc.has_cookie && acc.status === 'valid');
    const res = await samApi.authOpenIsolatedWebview(
      accountId,
      targetUrl,
      proxyId,
      overrideTokenId,
      rebindHba,
      expectedLoginSource,
    );
    if (!res.ok) {
      this.pushToast('error', res.error?.message ?? 'Failed opening isolated browser.');
      return;
    }
    const payload = res.data as {
      status?: string;
      advisory?: VietnamLoginAdvisory;
      captured?: boolean;
      username?: string;
    } | null;
    if (payload?.status === 'vietnam_warning' && payload.advisory) {
      this.vietnamAdvisory = payload.advisory;
      this.vietnamPendingUses = 1;
      this.vietnamPendingCallback = async (tok?: string) =>
        this.openAccountBrowser(accountId, label, targetUrl, proxyId, tok, rebindHba, expectedLoginSource);
      return;
    }
    if (payload?.status === 'mobile_captured') {
      await Promise.all([this.refreshAccounts(), this.refreshLogs()]);
      if (payload.captured) {
        this.pushToast('success', `Captured live session for @${payload.username || label} and freed browser RAM.`);
      } else if (!isLive) {
        this.pushToast('info', 'Browser closed without capturing a new session.');
      }
      return;
    }
    this.pushToast(
      'success',
      isLive
        ? `Opened live browser session for @${label}.`
        : `Opened sign-in browser for @${label}. Sign in to verify automatically.`,
    );
  }

  async refreshExtensionsStatus(): Promise<ExtensionsStatusDto | null> {
    const res = await samApi.extensionsGetStatus();
    if (res.ok && res.data) {
      this.extensionsStatus = res.data;
      this.externalBrowsers = res.data.browsers.map((b) => b.path);
      return res.data;
    }
    return this.extensionsStatus;
  }

  async openExternalChromiumBrowser(
    accountId: string,
    browserExe?: string,
    startUrl?: string,
    proxyId?: string,
    overrideTokenId?: string,
  ): Promise<boolean> {
    const res = await samApi.authLaunchExternalChromium(
      accountId,
      browserExe,
      startUrl,
      proxyId,
      overrideTokenId,
    );
    if (!res.ok || !res.data) {
      this.pushToast('error', res.error?.message ?? 'Failed launching external Chromium browser.');
      return false;
    }
    if (res.data.outcome === 'vietnam_warning') {
      this.vietnamAdvisory = res.data.advisory;
      this.vietnamPendingUses = 1;
      this.vietnamPendingCallback = async (tok?: string) => {
        await this.openExternalChromiumBrowser(accountId, browserExe, startUrl, proxyId, tok);
      };
      return false;
    }
    this.lastExtensionWarning = res.data.extension_warning ?? null;
    if (res.data.extension_warning) {
      this.pushToast('warn', res.data.extension_warning);
      this.openExtensionErrorModal('Extension Loading Blocked by Browser', `${res.data.browser_name}`, [
        {
          source_label: res.data.browser_name,
          category: 'load_blocked',
          message: res.data.extension_warning,
          hint: 'Select Microsoft Edge, Brave, Chromium, or Chrome for Testing inside SAM Extensions Hub for guaranteed CLI extension loading.',
        },
      ]);
    } else {
      const extLabel =
        res.data.loaded_extensions.length > 0
          ? ` with ${res.data.loaded_extensions.length} extension(s)`
          : '';
      this.pushToast('success', `Launched ${res.data.browser_name}${extLabel} (PID ${res.data.pid}).`);
    }
    return true;
  }

  async openMultiBrowser(
    accountIds: string[],
    targetUrl?: string,
    overrideTokenId?: string,
  ): Promise<void> {
    const res = await samApi.authOpenMultiBrowser(accountIds, targetUrl, overrideTokenId);
    if (!res.ok || !res.data) {
      this.pushToast('warn', res.error?.message ?? 'Open Multi-Browser requires at least 2 live accounts.');
      return;
    }
    if (res.data.vietnam_advisory) {
      this.vietnamAdvisory = res.data.vietnam_advisory;
      this.vietnamPendingUses = Math.max(1, accountIds.length);
      this.vietnamPendingCallback = async (tok?: string) =>
        this.openMultiBrowser(accountIds, targetUrl, tok);
      return;
    }
    await this.refreshLogs();
    const msg =
      res.data.mode === 'mobile_sequential'
        ? `Completed ${res.data.opened} mobile browser session(s).`
        : `Opened ${res.data.opened} isolated browser window(s)${res.data.skipped_or_failed > 0 ? ` (${res.data.skipped_or_failed} skipped)` : ''}.`;
    this.pushToast(res.data.opened > 0 ? 'success' : 'warn', msg);
  }

  async startInboundQuickLogin(group = '001 Main', overrideTokenId?: string): Promise<void> {
    this.stopQuickLoginPolling(true);
    this.quickLoginGroup = group.trim() || '001 Main';
    this.quickLoginBusy = true;
    const res = await samApi.authStartQuickLogin(overrideTokenId);
    this.quickLoginBusy = false;
    if (!res.ok || !res.data) {
      if (res.error?.code === 'vietnam_region_blocked') {
        const vn = await samApi.authCheckVietnamGuard('quick_login_inbound');
        if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
          this.vietnamAdvisory = vn.data;
          this.vietnamPendingCallback = async (tok?: string) =>
            this.startInboundQuickLogin(this.quickLoginGroup, tok);
          return;
        }
      }
      this.pushToast('error', res.error?.message ?? 'Failed generating Quick Login QR.');
      return;
    }

    this.quickLoginCode = res.data.code;
    this.quickLoginExpires = res.data.expiration_time ?? '';
    this.quickLoginQrB64 = res.data.qr_png_base64;
    this.quickLoginError = '';
    this.quickLoginFailStreak = 0;
    this.quickLoginStatus =
      'Scan the official Roblox QR code or enter the code on your signed-in device, then tap Confirm…';
    this.pushToast('success', `Official Roblox Quick Login QR ready (${res.data.code}).`);

    this.quickLoginPollBusy = false;
    this.quickLoginTimer = setInterval(() => {
      void this.pollQuickLoginOnce();
    }, 2500);
  }

  async pollQuickLoginOnce(): Promise<void> {
    if (this.quickLoginPollBusy || !this.quickLoginCode) return;
    this.quickLoginPollBusy = true;
    try {
      const poll = await samApi.authPollQuickLogin(this.quickLoginGroup, undefined);
      if (!poll.ok || !poll.data) {
        this.quickLoginFailStreak += 1;
        const retryable = poll.error?.retryable ?? false;
        const errMsg = poll.error?.message ?? 'Quick Login poll error.';
        if (retryable && this.quickLoginFailStreak < 5) {
          this.quickLoginStatus = `Temporary network hiccup (${this.quickLoginFailStreak}/5) — retrying automatically…`;
          return;
        }
        this.quickLoginError = errMsg;
        this.quickLoginStatus = 'Quick Login could not complete. Tap Refresh QR Code to try again.';
        this.stopQuickLoginPolling(false);
        this.quickLoginCode = '';
        this.quickLoginQrB64 = null;
        this.pushToast('error', errMsg);
        await this.refreshLogs();
        return;
      }

      this.quickLoginFailStreak = 0;
      this.quickLoginStatus = poll.data.detail;
      if (poll.data.status === 'Redeemed' && poll.data.account) {
        this.stopQuickLoginPolling(false);
        this.quickLoginCode = '';
        this.quickLoginQrB64 = null;
        this.quickLoginError = '';
        await Promise.all([this.refreshAccounts(), this.refreshLogs()]);
        this.pushToast(
          'success',
          `Quick Login signed in @${poll.data.account.username} and saved live cookie to vault!`,
        );
      } else if (poll.data.status === 'Expired') {
        this.stopQuickLoginPolling(false);
        this.quickLoginStatus = 'Code expired — generating a fresh Roblox QR code automatically…';
        void this.startInboundQuickLogin(this.quickLoginGroup);
      } else if (poll.data.status === 'Cancelled' || poll.data.status === 'Idle') {
        this.stopQuickLoginPolling(false);
        this.quickLoginCode = '';
        this.quickLoginQrB64 = null;
      }
    } finally {
      this.quickLoginPollBusy = false;
    }
  }

  stopQuickLoginPolling(cancelOnServer = false): void {
    if (this.quickLoginTimer) {
      clearInterval(this.quickLoginTimer);
      this.quickLoginTimer = null;
    }
    if (cancelOnServer && this.quickLoginCode) {
      void samApi.authCancelQuickLogin();
    }
  }

  async cancelInboundQuickLogin(): Promise<void> {
    this.stopQuickLoginPolling(true);
    this.quickLoginCode = '';
    this.quickLoginQrB64 = null;
    this.quickLoginError = '';
    this.quickLoginStatus = 'Quick Login session cancelled.';
  }

  async copyBatchWithGuard(toolId: string, accountIds: string[]): Promise<void> {
    if (accountIds.length === 0) {
      this.pushToast('warn', 'Select at least one account first.');
      return;
    }
    const res = await samApi.toolsRunCopyBatch(toolId, accountIds);
    if (!res.ok || !res.data) {
      this.pushToast('error', res.error?.message ?? 'Batch copy failed.');
      return;
    }
    if (res.data.copied_count > 0 && res.data.clipboard_text) {
      await copyTextToClipboard(res.data.clipboard_text);
    }
    if (res.data.warnings.length > 0) {
      this.toolWarning = res.data.warnings[0];
      await this.refreshLogs();
    }
    this.pushToast(res.data.copied_count > 0 ? 'success' : 'warn', res.data.summary);
  }

  async copyPasswordWithGuard(accountId: string): Promise<void> {
    const res = await samApi.toolsRunCopyPassword(accountId);
    if (!res.ok || !res.data) {
      this.pushToast('error', res.error?.message ?? 'Failed to run Copy Password.');
      return;
    }
    if (res.data.kind === 'warning_popup') {
      this.toolWarning = res.data.popup;
      this.pushToast('warn', res.data.popup.title);
      await this.refreshLogs();
      return;
    }
    await copyTextToClipboard(res.data.clipboard_text);
    this.pushToast('success', res.data.summary);
  }

  async copyCredentialsWithGuard(accountId: string): Promise<void> {
    const res = await samApi.toolsRunCopyCredentials(accountId);
    if (!res.ok || !res.data) {
      this.pushToast('error', res.error?.message ?? 'Failed to run Copy Credentials.');
      return;
    }
    if (res.data.kind === 'warning_popup') {
      this.toolWarning = res.data.popup;
      this.pushToast('warn', res.data.popup.title);
      await this.refreshLogs();
      return;
    }
    await copyTextToClipboard(res.data.clipboard_text);
    this.pushToast('success', res.data.summary);
  }
}

export const appStore = new SamAppStore();
