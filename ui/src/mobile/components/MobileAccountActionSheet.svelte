<!--
  Touch-Native Mobile Bottom Action Sheet for iOS (>= 44pt) and Android (>= 48dp).
  Triggered solely by tapping `⋯` on account cards inside MobileAccountsView.
  Contains zero right-click desktop handlers and zero Desktop-only Extension/External Chromium actions.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Add tabindex="-1" on dialog sheet container for WCAG/Svelte a11y compliance.
  - 1.0.0 (2026-12-16): Initial touch-native MobileAccountActionSheet for iOS and Android.
-->
<script lang="ts">
  import type { AccountViewDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { isAccountLive } from '../../lib/utils/login-source-labels';
  import {
    ACCOUNT_TOOL_SUBMENUS,
    getActionDisabledReason,
    type AccountMenuItemSpec,
  } from '../../lib/components/account-context-catalog';

  interface Props {
    open: boolean;
    targetAccount: AccountViewDto | null;
    selectedIds: string[];
    onClose: () => void;
    onEdit?: (acc: AccountViewDto) => void;
    onDelete?: (ids: string[]) => void;
  }

  let { open, targetAccount, selectedIds, onClose, onEdit, onDelete }: Props = $props();

  const effectiveIds = $derived.by(() => {
    if (!targetAccount) return selectedIds;
    if (selectedIds.includes(targetAccount.account_id) && selectedIds.length > 0) {
      return selectedIds;
    }
    return [targetAccount.account_id];
  });

  const effectiveAccounts = $derived.by(() => {
    const idSet = new Set(effectiveIds);
    return appStore.accounts.filter((a) => idSet.has(a.account_id));
  });

  const liveCount = $derived(effectiveAccounts.filter(isAccountLive).length);
  const targetIsLive = $derived(Boolean(targetAccount && isAccountLive(targetAccount)));
  const multiSelected = $derived(effectiveIds.length > 1);
  const multiLiveDisabled = $derived(Boolean(getActionDisabledReason('multi_live_2plus', effectiveIds.length, liveCount)));

  function syncSelection() {
    if (targetAccount && !appStore.selectedAccountIds.includes(targetAccount.account_id)) {
      appStore.selectedAccountIds = [targetAccount.account_id];
    }
  }

  function openBrowser() {
    if (!targetAccount) return;
    const acc = targetAccount;
    onClose();
    void appStore.openAccountBrowser(acc.account_id, acc.username);
  }

  function openMultiBrowser() {
    if (multiLiveDisabled) return;
    syncSelection();
    const ids = [...effectiveIds];
    onClose();
    void appStore.openMultiBrowser(ids);
  }

  function runItem(item: AccountMenuItemSpec) {
    if (getActionDisabledReason(item.capacity, effectiveIds.length, liveCount)) return;
    syncSelection();
    const ids = [...effectiveIds];
    if (item.kind === 'assign_proxy') {
      onClose();
      appStore.activeTab = 'proxies';
      return;
    }
    if (item.kind === 'copy' && item.copyKind) {
      onClose();
      if (ids.length === 1) {
        if (item.copyKind === 'password') { void appStore.copyPasswordWithGuard(ids[0]); return; }
        if (item.copyKind === 'credentials') { void appStore.copyCredentialsWithGuard(ids[0]); return; }
      }
      void appStore.copyBatchWithGuard(item.id, ids);
      return;
    }
    const tool = appStore.toolsCatalog.find((t) => t.id === item.id);
    onClose();
    if (!tool) {
      appStore.pushToast('warn', `Tool '${item.id}' is not loaded yet.`);
      return;
    }
    appStore.openToolModal(tool, Boolean(item.autoRun));
  }
</script>

{#if open && targetAccount}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="sheet-backdrop" onclick={onClose}>
    <div
      class="sheet glass-modal"
      role="dialog"
      tabindex="-1"
      aria-modal="true"
      aria-label="Account Actions"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="grabber" aria-hidden="true"></div>
      <header class="sheet-head">
        <div class="sheet-title">
          <strong>@{targetAccount.username}</strong>
          {#if multiSelected}
            <span class="sel-pill">{effectiveIds.length} selected</span>
          {/if}
        </div>
        <button type="button" class="close-btn" onclick={onClose}>Done</button>
      </header>

      <div class="sheet-scroll">
        <div class="group">
          <div class="group-lbl">Quick Actions</div>
          <button type="button" class="row primary" onclick={openBrowser}>
            <span>{targetIsLive ? 'Open Browser (Logged In)' : 'Verify Account'}</span>
            <span class="tag">{targetIsLive ? 'Live' : 'Sign In'}</span>
          </button>
          <button type="button" class="row" disabled={multiLiveDisabled} onclick={openMultiBrowser}>
            <span>Open Multi-Browser (2+)</span>
            <span class="tag">{liveCount} live</span>
          </button>
          {#if onEdit && !multiSelected}
            <button type="button" class="row" onclick={() => { const a = targetAccount!; onClose(); onEdit(a); }}>
              <span>Edit Account / Note</span>
            </button>
          {/if}
        </div>

        {#each ACCOUNT_TOOL_SUBMENUS as group (group.id)}
          <div class="group">
            <div class="group-lbl">{group.label}</div>
            {#each group.items as item (item.id)}
              {@const disabledReason = getActionDisabledReason(item.capacity, effectiveIds.length, liveCount)}
              <button
                type="button"
                class="row"
                disabled={Boolean(disabledReason)}
                onclick={() => runItem(item)}
              >
                <span>{item.label}{item.kind === 'copy' && multiSelected ? ` (${effectiveIds.length})` : ''}</span>
                {#if item.capacity === 'single'}
                  <span class="tag">1 acc</span>
                {:else if item.badge}
                  <span class="tag">{item.badge}</span>
                {/if}
              </button>
            {/each}
          </div>
        {/each}

        {#if onDelete}
          <div class="group">
            <button
              type="button"
              class="row danger"
              onclick={() => { const ids = [...effectiveIds]; onClose(); onDelete(ids); }}
            >
              <span>Delete Account{multiSelected ? `s (${effectiveIds.length})` : ''}</span>
            </button>
          </div>
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .sheet-backdrop {
    position: fixed;
    inset: 0;
    z-index: 150;
    background: rgba(5, 7, 12, 0.58);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    display: flex;
    align-items: flex-end;
    justify-content: center;
  }

  .sheet {
    width: 100%;
    max-width: 520px;
    max-height: min(82dvh, calc(100dvh - 48px));
    border-radius: 22px 22px 0 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    padding-bottom: max(12px, env(safe-area-inset-bottom, 0px));
    color: var(--ink-1);
  }

  .grabber {
    width: 38px;
    height: 4px;
    border-radius: 99px;
    background: var(--rim-hover);
    margin: 9px auto 4px;
    flex-shrink: 0;
  }

  .sheet-head {
    flex-shrink: 0;
    padding: 8px 16px 12px;
    border-bottom: 1px solid var(--rim);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }

  .sheet-title { display: flex; align-items: center; gap: 8px; min-width: 0; }
  .sheet-title strong { font-size: 15px; color: var(--ink-1); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sel-pill {
    font-size: 11px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
    white-space: nowrap;
  }
  .close-btn {
    min-height: 36px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 13px;
    font-weight: 650;
  }

  .sheet-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    -webkit-overflow-scrolling: touch;
    padding: 10px 14px 12px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .group { display: flex; flex-direction: column; gap: 6px; }
  .group-lbl {
    font-size: 11px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--ink-3);
    padding: 0 4px;
  }

  .row {
    width: 100%;
    min-height: 48px;
    padding: 0 14px;
    border-radius: 13px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 14px;
    font-weight: 560;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    text-align: left;
  }
  .row.primary { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); font-weight: 680; }
  .row.danger { background: var(--crimson-soft); border-color: var(--crimson-rim-mid); color: var(--crimson); font-weight: 650; }
  .row:disabled { opacity: 0.42; }

  .tag {
    font-size: 11px;
    font-family: var(--font-mono);
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--surface);
    color: var(--ink-2);
    white-space: nowrap;
  }
</style>
