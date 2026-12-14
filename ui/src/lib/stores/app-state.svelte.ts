/**
 * Reactive Svelte 5 Runes application store for Strata Account Manager (SAM).
 *
 * @version 1.0.3
 * Changelog:
 * - 1.0.3 (2026-12-14): Hydrate persisted 773-Fix lock state from ConfigRegistry alongside Multi-Instance status on startup.
 * - 1.0.2 (2026-12-14): Add root activeToolModal state for popup tool execution and switch clipboard writes to safe fallback helper.
 * - 1.0.1 (2026-12-13): Add dedicated signin workspace tab, Start with Windows state, and external browsers list.
 * - 1.0.0 (2026-12-13): Initial reactive store managing navigation, vault, proxies, tools, warnings, and toasts.
 */

import {
  samApi,
  type AccountViewDto,
  type AuditEntry,
  type ClientChannelInfo,
  type ConfigItemDto,
  type MultiInstanceStatus,
  type ProxyViewDto,
  type RuntimeSummaryDto,
  type ToolMetadata,
  type ToolWarningPopup,
  type VaultStatusDto,
  type VietnamLoginAdvisory,
} from '../api/tauri-client';
import { copyTextToClipboard } from '../utils/clipboard';

export type WorkspaceTab =
  | 'accounts'
  | 'signin'
  | 'servers'
  | 'tools'
  | 'proxies'
  | 'remote'
  | 'settings'
  | 'console';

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

class SamAppStore {
  activeTab = $state<WorkspaceTab>('accounts');
  searchQuery = $state('');
  selectedGroup = $state<string>('__ALL__');
  selectedAccountIds = $state<string[]>([]);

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
  autostartEnabled = $state(false);
  externalBrowsers = $state<string[]>([]);
  regionCountry = $state<string>('UNKNOWN');
  regionExitIp = $state<string>('');

  // Active overlays and modals
  commandPaletteOpen = $state(false);
  activeToolModal = $state<{ tool: ToolMetadata; autoRun: boolean } | null>(null);
  vietnamAdvisory = $state<VietnamLoginAdvisory | null>(null);
  vietnamPendingCallback = $state<((overrideTokenId?: string) => Promise<void>) | null>(null);
  toolWarning = $state<ToolWarningPopup | null>(null);
  interactiveChallenge = $state<InteractiveChallengePrompt | null>(null);
  toasts = $state<ToastNotice[]>([]);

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

  async hydrateAll(): Promise<void> {
    const [summaryRes, vaultRes, toolsRes, channelsRes, miRes, proxiesRes, autoRes, extRes, cfgRes] = await Promise.all([
      samApi.systemGetRuntimeSummary(),
      samApi.vaultStatus(),
      samApi.toolsListCatalog(),
      samApi.launcherDiscoverChannels(),
      samApi.launcherMultiInstanceStatus(),
      samApi.proxyListAll(),
      samApi.systemGetAutostart(),
      samApi.systemDiscoverExternalBrowsers(),
      samApi.systemGetConfigEntries(),
    ]);

    if (summaryRes.ok && summaryRes.data) this.runtimeSummary = summaryRes.data;
    if (vaultRes.ok && vaultRes.data) this.vaultStatus = vaultRes.data;
    if (toolsRes.ok && toolsRes.data) this.toolsCatalog = toolsRes.data;
    if (channelsRes.ok && channelsRes.data) this.clientChannels = channelsRes.data;
    if (miRes.ok && miRes.data) this.multiInstance = miRes.data;
    if (proxiesRes.ok && proxiesRes.data) this.proxies = proxiesRes.data;
    if (autoRes.ok && autoRes.data !== null) this.autostartEnabled = autoRes.data;
    if (extRes.ok && extRes.data) this.externalBrowsers = extRes.data;
    if (cfgRes.ok && cfgRes.data) {
      this.configEntries = cfgRes.data;
      const lockEntry = cfgRes.data.find((e) => e.key === 'launch.cookies_773_lock_enabled');
      if (lockEntry && typeof lockEntry.value === 'boolean') {
        this.cookies773Locked = lockEntry.value;
      }
    }

    if (this.vaultStatus.unlocked) {
      await this.refreshAccounts();
    }
    await this.refreshRegionStatus();
  }

  async refreshAccounts(): Promise<void> {
    const res = await samApi.vaultListAccounts();
    if (res.ok && res.data) {
      this.accounts = res.data;
      this.vaultStatus = { ...this.vaultStatus, unlocked: true, account_count: res.data.length };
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

  async refreshRegionStatus(): Promise<void> {
    const res = await samApi.authCheckVietnamGuard('browser_interactive_login');
    if (res.ok && res.data) {
      if (res.data.verdict === 'vietnam_warning') {
        this.regionCountry = 'VN';
        this.regionExitIp = res.data.masked_exit_ip;
      } else {
        this.regionCountry = res.data.observation.country_code;
        this.regionExitIp = res.data.observation.exit_ip;
      }
    }
  }

  openToolModal(tool: ToolMetadata, autoRun = false): void {
    this.activeToolModal = { tool, autoRun };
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
