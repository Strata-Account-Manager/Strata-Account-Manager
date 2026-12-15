<!--
  Native 5-tab iOS/Android bottom navigation bar with slide-up More sheet for secondary workspaces.
  Fits cleanly on every screen width from 360px Android / 375px iPhone SE up to iPad Tablets with zero clipping.
  @version 1.0.3
  Changelog:
  - 1.0.3 (2026-12-15): Use theme-aware surface variables on tabbar and More bottom sheet for Clean Light theme readability.
  - 1.0.2 (2026-12-15): Show red disconnect badge on Sync tab when disconnectedPeerCount > 0 and include Debug Lab inside More sheet when Debug Mode is active.
  - 1.0.1 (2026-12-14): Add Android gesture/3-button bottom nav breathing room and explicit Material 48dp tab tap height without altering iOS layout.
  - 1.0.0 (2026-12-14): Initial MobileTabBar with crisp inline SVG icons, safe-area home bar spacing, and slide-up More sheet.
-->
<script lang="ts">
  import { appStore, type WorkspaceTab } from '../lib/stores/app-state.svelte';
  import { deviceProfile } from './device-profile.svelte';

  let moreOpen = $state(false);

  const secondaryTabs = $derived.by<Array<{ id: WorkspaceTab; title: string; subtitle: string }>>(() => {
    const base: Array<{ id: WorkspaceTab; title: string; subtitle: string }> = [
      { id: 'servers', title: 'Servers & Outfits', subtitle: 'Public/VIP servers, Player Finder & batch avatar lookup' },
      { id: 'proxies', title: 'Proxy Pool', subtitle: 'Per-account HTTP/SOCKS5 proxies & health check' },
      { id: 'settings', title: 'Settings & Transfer', subtitle: 'Export/Import, Android slots, Sync & Theme' },
      { id: 'console', title: 'Live Console', subtitle: 'Redacted runtime audit logs' },
    ];
    if (appStore.debugMode) {
      base.unshift({ id: 'debug', title: 'Debug Lab', subtitle: 'Live <-> Die simulator, Unpair lab, 2FA preview & diagnostics' });
    }
    return base;
  });

  const isMoreActive = $derived(
    appStore.activeTab === 'servers' ||
      appStore.activeTab === 'proxies' ||
      appStore.activeTab === 'settings' ||
      appStore.activeTab === 'console' ||
      appStore.activeTab === 'debug',
  );

  function go(tab: WorkspaceTab) {
    appStore.activeTab = tab;
    moreOpen = false;
    if (tab === 'console') void appStore.refreshLogs();
    if (tab === 'settings') void appStore.refreshConfig();
  }
</script>

{#if moreOpen}
  <div
    class="sheet-backdrop"
    role="presentation"
    onclick={() => (moreOpen = false)}
  >
    <div
      class="sheet"
      role="dialog"
      aria-label="More Workspaces"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') moreOpen = false;
      }}
    >
      <div class="grabber" aria-hidden="true"></div>
      <div class="sheet-head">
        <strong>More Workspaces</strong>
        <button type="button" class="close-btn" onclick={() => (moreOpen = false)}>Done</button>
      </div>
      <div class="sheet-list">
        {#each secondaryTabs as item}
          <button
            type="button"
            class="sheet-row"
            class:active={appStore.activeTab === item.id}
            onclick={() => go(item.id)}
          >
            <div class="row-text">
              <strong>{item.title}</strong>
              <span>{item.subtitle}</span>
            </div>
            <span class="chev">›</span>
          </button>
        {/each}
      </div>
    </div>
  </div>
{/if}

<nav class="tabbar" class:android={deviceProfile.osPlatform === 'android'} aria-label="Mobile Navigation">
  <button type="button" class="tab" class:active={appStore.activeTab === 'accounts'} onclick={() => go('accounts')}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="3" fill="none" stroke="currentColor" stroke-width="1.9"/><path d="M7 9h10M7 13h6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>
    <span>Vault</span>
    {#if appStore.accounts.length > 0}
      <em class="count">{appStore.accounts.length}</em>
    {/if}
  </button>

  <button type="button" class="tab" class:active={appStore.activeTab === 'signin'} onclick={() => go('signin')}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M12 5v14M5 12h14" stroke="currentColor" stroke-width="2" stroke-linecap="round"/></svg>
    <span>Sign In</span>
  </button>

  <button type="button" class="tab" class:active={appStore.activeTab === 'tools'} onclick={() => go('tools')}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M14.7 6.3a4 4 0 0 0-5.4 5.4l-4.8 4.8a1.5 1.5 0 0 0 2.1 2.1l4.8-4.8a4 4 0 0 0 5.4-5.4l-2.3 2.3-2.1-2.1 2.3-2.3Z" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/></svg>
    <span>Tools</span>
  </button>

  <button type="button" class="tab" class:active={appStore.activeTab === 'remote'} onclick={() => go('remote')}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><path d="M4 12a8 8 0 0 1 13.7-5.6M20 12a8 8 0 0 1-13.7 5.6" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/><path d="M17 3v4h-4M7 21v-4h4" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round" stroke-linejoin="round"/></svg>
    <span>Sync</span>
    {#if appStore.disconnectedPeerCount > 0}
      <em class="count danger">{appStore.disconnectedPeerCount}</em>
    {/if}
  </button>

  <button type="button" class="tab" class:active={isMoreActive || moreOpen} onclick={() => (moreOpen = !moreOpen)}>
    <svg viewBox="0 0 24 24" aria-hidden="true"><circle cx="6" cy="12" r="1.8" fill="currentColor"/><circle cx="12" cy="12" r="1.8" fill="currentColor"/><circle cx="18" cy="12" r="1.8" fill="currentColor"/></svg>
    <span>More</span>
  </button>
</nav>

<style>
  .tabbar {
    flex-shrink: 0;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 2px;
    padding: 6px 6px calc(8px + env(safe-area-inset-bottom, 0px));
    padding-left: max(6px, env(safe-area-inset-left, 0px));
    padding-right: max(6px, env(safe-area-inset-right, 0px));
    background: var(--sam-surface-elevated, var(--sam-surface));
    border-top: 1px solid var(--sam-border-strong);
    backdrop-filter: blur(22px);
    -webkit-backdrop-filter: blur(22px);
    z-index: 30;
  }

  .tabbar.android {
    padding-top: 8px;
    padding-bottom: max(12px, calc(10px + env(safe-area-inset-bottom, 0px)));
  }

  .tabbar.android .tab {
    min-height: 48px;
  }

  .tab {
    position: relative;
    height: 48px;
    border: none;
    border-radius: 12px;
    background: transparent;
    color: var(--sam-muted);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    padding: 0 2px;
    cursor: pointer;
    min-width: 0;
  }

  .tab svg {
    width: 21px;
    height: 21px;
    flex-shrink: 0;
  }

  .tab span {
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
  }

  .tab.active {
    color: var(--sam-blue);
    background: rgba(127, 178, 255, 0.12);
  }

  .count {
    position: absolute;
    top: 4px;
    right: 14%;
    font-style: normal;
    font-size: 9.5px;
    font-weight: 700;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--sam-blue);
    color: #050608;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .count.danger {
    background: var(--sam-red);
    color: #ffffff;
  }

  .sheet-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(5, 6, 8, 0.68);
    backdrop-filter: blur(6px);
    -webkit-backdrop-filter: blur(6px);
    z-index: 50;
    display: flex;
    align-items: flex-end;
  }

  .sheet {
    width: 100%;
    max-width: 600px;
    margin: 0 auto;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border-top: 1px solid var(--sam-border-strong);
    border-radius: 22px 22px 0 0;
    padding: 10px 16px calc(18px + env(safe-area-inset-bottom, 0px));
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .grabber {
    width: 38px;
    height: 4px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.22);
    margin: 0 auto;
  }

  .sheet-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 15px;
  }

  .close-btn {
    height: 32px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-blue);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .sheet-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .sheet-row {
    width: 100%;
    padding: 13px 14px;
    border-radius: 14px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.03);
    color: var(--sam-ink);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
    cursor: pointer;
  }

  .sheet-row.active {
    border-color: rgba(127, 178, 255, 0.45);
    background: rgba(127, 178, 255, 0.12);
  }

  .row-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .row-text strong { font-size: 14px; }
  .row-text span { font-size: 12px; color: var(--sam-muted); }
  .chev { font-size: 20px; color: var(--sam-dim); flex-shrink: 0; }
</style>
