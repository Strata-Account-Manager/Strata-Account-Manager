<!--
  Desktop-Only Strata Liquid Glass Cascading Right-Click Context Menu (Windows / macOS / Linux).
  Features Tier-1 instant actions, 4 cascading flyout submenus covering all 26 built-in tools,
  intelligent SINGLE/MULTI auto-dimming with tooltip reasons, 4-direction viewport auto-flip
  for both primary menu & flyout submenus, hover-intent grace timer, and full keyboard navigation.
  Never renders on Mobile (iOS / Android use MobileAccountActionSheet exclusively).
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-16): Initial DesktopAccountContextMenu split cleanly from MobileAccountActionSheet.
-->
<script lang="ts">
  import { tick } from 'svelte';
  import type { AccountViewDto } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { isAccountLive } from '../utils/login-source-labels';
  import { deviceProfile } from '../../mobile/device-profile.svelte';
  import {
    ACCOUNT_TOOL_SUBMENUS,
    getActionDisabledReason,
    type AccountMenuItemSpec,
    type AccountMenuSubmenuSpec,
  } from './account-context-catalog';

  interface Props {
    open: boolean;
    x: number;
    y: number;
    targetAccount: AccountViewDto | null;
    selectedIds: string[];
    onClose: () => void;
    onInspect?: (acc: AccountViewDto) => void;
    onEdit?: (acc: AccountViewDto) => void;
    onQuickJoin?: (ids: string[]) => void;
    onAssignProxy?: (ids: string[]) => void;
    onDelete?: (ids: string[]) => void;
  }

  let {
    open,
    x,
    y,
    targetAccount,
    selectedIds,
    onClose,
    onInspect,
    onEdit,
    onQuickJoin,
    onAssignProxy,
    onDelete,
  }: Props = $props();

  let menuEl = $state<HTMLDivElement | null>(null);
  let subEl = $state<HTMLDivElement | null>(null);
  let rootPos = $state({ left: 8, top: 8 });
  let subPos = $state({ left: 8, top: 8 });
  let activeSubmenuId = $state<AccountMenuSubmenuSpec['id'] | null>(null);
  let activeTriggerEl = $state<HTMLButtonElement | null>(null);
  let focusedRootIndex = $state(-1);
  let focusedSubIndex = $state(-1);
  let closeSubTimer: ReturnType<typeof setTimeout> | null = null;
  let openedTab = $state(appStore.activeTab);

  const isDesktopAllowed = $derived(!deviceProfile.isMobileShell && !deviceProfile.isNativeMobile);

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

  const activeSubmenu = $derived(
    ACCOUNT_TOOL_SUBMENUS.find((g) => g.id === activeSubmenuId) ?? null,
  );

  // Auto-close immediately if workspace tab changes while menu is open.
  $effect(() => {
    if (open) {
      openedTab = appStore.activeTab;
    }
  });
  $effect(() => {
    if (open && appStore.activeTab !== openedTab) {
      onClose();
    }
  });

  // Measure real rendered menu box and auto-flip 4 directions inside viewport.
  $effect(() => {
    if (!open || !isDesktopAllowed) {
      activeSubmenuId = null;
      activeTriggerEl = null;
      focusedRootIndex = -1;
      focusedSubIndex = -1;
      return;
    }
    const anchorX = x;
    const anchorY = y;
    void tick().then(() => {
      if (!menuEl || typeof window === 'undefined') return;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const rect = menuEl.getBoundingClientRect();
      const pad = 8;
      const left = anchorX + rect.width + pad <= vw
        ? Math.max(pad, anchorX)
        : Math.max(pad, Math.min(anchorX - rect.width, vw - rect.width - pad));
      const top = anchorY + rect.height + pad <= vh
        ? Math.max(pad, anchorY)
        : Math.max(pad, Math.min(anchorY - rect.height, vh - rect.height - pad));
      rootPos = { left: Math.round(left), top: Math.round(top) };
    });
  });

  // Measure real rendered flyout submenu box and auto-flip left/right + clamp top/bottom.
  $effect(() => {
    const subId = activeSubmenuId;
    const trig = activeTriggerEl;
    if (!open || !subId || !trig) return;
    void tick().then(() => {
      if (!subEl || typeof window === 'undefined') return;
      const vw = window.innerWidth;
      const vh = window.innerHeight;
      const pad = 8;
      const tr = trig.getBoundingClientRect();
      const sr = subEl.getBoundingClientRect();
      const fitsRight = tr.right + sr.width + pad <= vw;
      const left = fitsRight
        ? tr.right - 4
        : Math.max(pad, tr.left - sr.width + 4);
      const top = Math.max(pad, Math.min(tr.top - 6, vh - sr.height - pad));
      subPos = { left: Math.round(left), top: Math.round(top) };
    });
  });

  function cancelSubClose() {
    if (closeSubTimer) {
      clearTimeout(closeSubTimer);
      closeSubTimer = null;
    }
  }

  function scheduleSubClose() {
    cancelSubClose();
    closeSubTimer = setTimeout(() => {
      activeSubmenuId = null;
      focusedSubIndex = -1;
    }, 115);
  }

  function openSubmenu(id: AccountMenuSubmenuSpec['id'], el: HTMLButtonElement) {
    cancelSubClose();
    activeSubmenuId = id;
    activeTriggerEl = el;
    focusedSubIndex = -1;
  }

  function syncSelectionForAction() {
    if (targetAccount && !appStore.selectedAccountIds.includes(targetAccount.account_id)) {
      appStore.selectedAccountIds = [targetAccount.account_id];
    }
  }

  function runSingleBrowser() {
    if (!targetAccount) return;
    const acc = targetAccount;
    onClose();
    void appStore.openAccountBrowser(acc.account_id, acc.username);
  }

  function runExternalChromium() {
    if (!targetAccount) return;
    const acc = targetAccount;
    const url = isAccountLive(acc) ? 'https://www.roblox.com/home' : 'https://www.roblox.com/login';
    onClose();
    void appStore.openExternalChromiumBrowser(acc.account_id, undefined, url);
  }

  function runMultiBrowser() {
    if (liveCount < 2) return;
    syncSelectionForAction();
    const ids = [...effectiveIds];
    onClose();
    void appStore.openMultiBrowser(ids);
  }

  function runQuickJoin() {
    syncSelectionForAction();
    const ids = [...effectiveIds];
    onClose();
    if (onQuickJoin) {
      onQuickJoin(ids);
    } else {
      appStore.activeTab = 'servers';
    }
  }

  function runInspect() {
    if (!targetAccount || !onInspect) return;
    const acc = targetAccount;
    onClose();
    onInspect(acc);
  }

  function runEdit() {
    if (!targetAccount || !onEdit) return;
    const acc = targetAccount;
    onClose();
    onEdit(acc);
  }

  function runDelete() {
    if (!onDelete || effectiveIds.length === 0) return;
    const ids = [...effectiveIds];
    onClose();
    onDelete(ids);
  }

  function runSubmenuItem(item: AccountMenuItemSpec) {
    if (getActionDisabledReason(item.capacity, effectiveIds.length, liveCount)) return;
    syncSelectionForAction();
    const ids = [...effectiveIds];

    if (item.kind === 'assign_proxy') {
      onClose();
      if (onAssignProxy) {
        onAssignProxy(ids);
      } else {
        appStore.activeTab = 'proxies';
      }
      return;
    }

    if (item.kind === 'copy' && item.copyKind) {
      onClose();
      if (ids.length === 1) {
        if (item.copyKind === 'password') {
          void appStore.copyPasswordWithGuard(ids[0]);
          return;
        }
        if (item.copyKind === 'credentials') {
          void appStore.copyCredentialsWithGuard(ids[0]);
          return;
        }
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

  function getEnabledButtons(container: HTMLDivElement | null): HTMLButtonElement[] {
    if (!container) return [];
    return Array.from(container.querySelectorAll<HTMLButtonElement>('button[role="menuitem"]:not(:disabled)'));
  }

  function handleWindowKeydown(e: KeyboardEvent) {
    if (!open || !isDesktopAllowed) return;
    if (e.key === 'Escape') {
      e.preventDefault();
      if (activeSubmenuId) {
        activeSubmenuId = null;
        focusedSubIndex = -1;
        activeTriggerEl?.focus();
      } else {
        onClose();
      }
      return;
    }

    if (activeSubmenuId && subEl) {
      const subBtns = getEnabledButtons(subEl);
      if (e.key === 'ArrowLeft') {
        e.preventDefault();
        activeSubmenuId = null;
        focusedSubIndex = -1;
        activeTriggerEl?.focus();
        return;
      }
      if (e.key === 'ArrowDown' && subBtns.length > 0) {
        e.preventDefault();
        focusedSubIndex = (focusedSubIndex + 1) % subBtns.length;
        subBtns[focusedSubIndex]?.focus();
        return;
      }
      if (e.key === 'ArrowUp' && subBtns.length > 0) {
        e.preventDefault();
        focusedSubIndex = focusedSubIndex <= 0 ? subBtns.length - 1 : focusedSubIndex - 1;
        subBtns[focusedSubIndex]?.focus();
        return;
      }
      if (e.key === 'Enter' && focusedSubIndex >= 0) {
        e.preventDefault();
        subBtns[focusedSubIndex]?.click();
        return;
      }
    }

    const rootBtns = getEnabledButtons(menuEl);
    if (rootBtns.length === 0) return;

    if (e.key === 'ArrowDown') {
      e.preventDefault();
      focusedRootIndex = (focusedRootIndex + 1) % rootBtns.length;
      rootBtns[focusedRootIndex]?.focus();
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      focusedRootIndex = focusedRootIndex <= 0 ? rootBtns.length - 1 : focusedRootIndex - 1;
      rootBtns[focusedRootIndex]?.focus();
    } else if (e.key === 'ArrowRight') {
      const btn = rootBtns[focusedRootIndex];
      const subId = btn?.dataset.submenu as AccountMenuSubmenuSpec['id'] | undefined;
      if (btn && subId) {
        e.preventDefault();
        openSubmenu(subId, btn);
        void tick().then(() => {
          const subBtns = getEnabledButtons(subEl);
          focusedSubIndex = 0;
          subBtns[0]?.focus();
        });
      }
    } else if (e.key === 'Enter' && focusedRootIndex >= 0) {
      const btn = rootBtns[focusedRootIndex];
      const subId = btn?.dataset.submenu as AccountMenuSubmenuSpec['id'] | undefined;
      if (btn && subId) {
        e.preventDefault();
        openSubmenu(subId, btn);
      }
    }
  }

  const singleDisabledReason = $derived(getActionDisabledReason('single', effectiveIds.length, liveCount));
  const multiLiveDisabledReason = $derived(getActionDisabledReason('multi_live_2plus', effectiveIds.length, liveCount));
</script>

<svelte:window
  onkeydown={handleWindowKeydown}
  onresize={() => { if (open) onClose(); }}
  onblur={() => { if (open) onClose(); }}
/>

{#if open && targetAccount && isDesktopAllowed}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="ctx-backdrop"
    onclick={onClose}
    onwheel={onClose}
    oncontextmenu={(e) => {
      e.preventDefault();
      onClose();
    }}
  >
    <div
      bind:this={menuEl}
      class="ctx-root glass-modal"
      style="left:{rootPos.left}px;top:{rootPos.top}px;"
      role="menu"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="ctx-head">
        <div class="ctx-identity">
          <strong>@{targetAccount.username}</strong>
          {#if multiSelected}
            <span class="sel-pill">{effectiveIds.length} selected</span>
          {/if}
        </div>
        <span class="esc-hint">Esc</span>
      </div>

      <div class="ctx-section">
        <button
          type="button"
          class="ctx-item accent"
          role="menuitem"
          disabled={Boolean(singleDisabledReason)}
          title={singleDisabledReason ?? (targetIsLive ? 'Open isolated logged-in browser' : 'Open sign-in browser to verify account')}
          onmouseenter={scheduleSubClose}
          onclick={runSingleBrowser}
        >
          <span>{targetIsLive ? 'Open Browser (Logged In)' : 'Verify Account'}</span>
          <span class="tag live">{targetIsLive ? 'Live' : 'Sign In'}</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={Boolean(singleDisabledReason)}
          title={singleDisabledReason ?? 'Launch isolated external Chromium with shared extensions'}
          onmouseenter={scheduleSubClose}
          onclick={runExternalChromium}
        >
          <span>Open External Chromium (Extensions)</span>
          <span class="tag">CRX</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          disabled={Boolean(multiLiveDisabledReason)}
          title={multiLiveDisabledReason ?? 'Launch multiple isolated browser sessions simultaneously'}
          onmouseenter={scheduleSubClose}
          onclick={runMultiBrowser}
        >
          <span>Open Multi-Browser (2+)</span>
          <span class="tag">{liveCount} live</span>
        </button>

        <button
          type="button"
          class="ctx-item"
          role="menuitem"
          onmouseenter={scheduleSubClose}
          onclick={runQuickJoin}
        >
          <span>Quick Join Game…</span>
        </button>

        {#if onInspect}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={Boolean(singleDisabledReason)}
            title={singleDisabledReason ?? 'Open Slide-Over Account Inspector Drawer'}
            onmouseenter={scheduleSubClose}
            onclick={runInspect}
          >
            <span>Inspect Account</span>
          </button>
        {/if}

        {#if onEdit}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={Boolean(singleDisabledReason)}
            title={singleDisabledReason ?? 'Edit alias, group, saved Place ID, password, TOTP, or note'}
            onmouseenter={scheduleSubClose}
            onclick={runEdit}
          >
            <span>Edit Account / Note</span>
          </button>
        {/if}
      </div>

      <div class="divider"></div>

      <div class="ctx-section">
        {#each ACCOUNT_TOOL_SUBMENUS as sub (sub.id)}
          <button
            type="button"
            class="ctx-item has-sub"
            class:sub-open={activeSubmenuId === sub.id}
            role="menuitem"
            aria-haspopup="menu"
            aria-expanded={activeSubmenuId === sub.id}
            data-submenu={sub.id}
            onmouseenter={(e) => openSubmenu(sub.id, e.currentTarget)}
            onmouseleave={scheduleSubClose}
            onclick={(e) => openSubmenu(sub.id, e.currentTarget)}
          >
            <span>{sub.label}</span>
            <span class="chev" aria-hidden="true">▸</span>
          </button>
        {/each}
      </div>

      {#if onDelete}
        <div class="divider"></div>
        <div class="ctx-section">
          <button
            type="button"
            class="ctx-item danger"
            role="menuitem"
            onmouseenter={scheduleSubClose}
            onclick={runDelete}
          >
            <span>Delete Account{multiSelected ? `s (${effectiveIds.length})` : ''}</span>
          </button>
        </div>
      {/if}
    </div>

    {#if activeSubmenu}
      <div
        bind:this={subEl}
        class="ctx-sub glass-modal"
        style="left:{subPos.left}px;top:{subPos.top}px;"
        role="menu"
        tabindex="-1"
        onmouseenter={cancelSubClose}
        onmouseleave={scheduleSubClose}
        onclick={(e) => e.stopPropagation()}
      >
        <div class="sub-head">{activeSubmenu.label}</div>
        {#each activeSubmenu.items as item (item.id)}
          {@const reason = getActionDisabledReason(item.capacity, effectiveIds.length, liveCount)}
          <button
            type="button"
            class="ctx-item"
            role="menuitem"
            disabled={Boolean(reason)}
            title={reason ?? item.label}
            onclick={() => runSubmenuItem(item)}
          >
            <span>
              {item.label}{item.kind === 'copy' && multiSelected ? ` (${effectiveIds.length})` : ''}
            </span>
            {#if item.capacity === 'single'}
              <span class="tag">1 acc</span>
            {:else if item.badge}
              <span class="tag">{item.badge}</span>
            {/if}
          </button>
        {/each}
      </div>
    {/if}
  </div>
{/if}

<style>
  .ctx-backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
    background: transparent;
  }

  .ctx-root,
  .ctx-sub {
    position: fixed;
    width: 282px;
    max-width: calc(100vw - 16px);
    max-height: calc(100vh - 16px);
    overflow-y: auto;
    border-radius: 16px;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    color: var(--ink-1);
    box-shadow: 0 20px 50px rgba(0, 0, 0, 0.48), var(--spec);
  }
  .ctx-sub { width: 274px; }

  .ctx-head {
    padding: 7px 10px 6px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    border-bottom: 1px solid var(--rim);
    margin-bottom: 3px;
  }

  .ctx-identity {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .ctx-identity strong {
    font-size: 12.5px;
    font-weight: 700;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .sel-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
    border: 1px solid var(--accent-rim);
    white-space: nowrap;
  }

  .esc-hint {
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--ink-3);
    padding: 1px 5px;
    border-radius: 5px;
    background: var(--well);
    border: 1px solid var(--rim);
  }

  .sub-head {
    padding: 5px 10px 5px;
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--ink-3);
    border-bottom: 1px solid var(--rim);
    margin-bottom: 3px;
  }

  .ctx-section {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .divider {
    height: 1px;
    background: var(--rim);
    margin: 4px 6px;
  }

  .ctx-item {
    width: 100%;
    min-height: 33px;
    padding: 6px 10px;
    border-radius: 10px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 540;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    transition: background 110ms ease, border-color 110ms ease;
  }

  .ctx-item:hover:not(:disabled),
  .ctx-item:focus-visible:not(:disabled),
  .ctx-item.sub-open {
    background: var(--surface-hover);
    border-color: var(--rim);
    outline: none;
  }

  .ctx-item.accent {
    background: var(--accent-soft);
    color: var(--accent);
    font-weight: 650;
  }
  .ctx-item.accent:hover:not(:disabled) {
    border-color: var(--accent-rim);
  }

  .ctx-item.danger {
    color: var(--crimson);
    font-weight: 620;
  }
  .ctx-item.danger:hover:not(:disabled) {
    background: var(--crimson-soft);
    border-color: var(--crimson-rim-mid);
  }

  .ctx-item:disabled {
    opacity: 0.4;
    cursor: not-allowed;
  }

  .tag {
    font-size: 10px;
    font-weight: 650;
    font-family: var(--font-mono);
    padding: 1px 6px;
    border-radius: 6px;
    background: var(--well);
    border: 1px solid var(--rim);
    color: var(--ink-3);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .tag.live {
    background: var(--live-soft);
    border-color: var(--live-rim);
    color: var(--live);
  }

  .chev {
    font-size: 11px;
    color: var(--ink-3);
    flex-shrink: 0;
  }
</style>
