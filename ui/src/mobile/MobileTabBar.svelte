<!--
  OS-Adaptive Mobile Bottom Navigation Bar:
  - iOS: Detached Floating Liquid Glass Capsule Tab Bar respecting Home Indicator & >= 44pt targets.
  - Android: Edge-to-Edge Material 3 Pill Tab Bar with >= 48dp touch targets (auto-hidden when keyboard opens).
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-16): Refine 360px/375px 5-tab spacing and landscape phone vertical height while strictly preserving >= 44pt (iOS) / >= 48dp (Android) hit targets.
  - 1.0.4 (2026-12-15): Upgrade to iOS Detached Floating Liquid Glass Capsule Tab Bar & Android Material 3 Pill Tab Bar, placing Quick Join directly on the primary rail and Sign In & Import at top of More sheet.
  - 1.0.3 (2026-12-15): Use theme-aware surface variables on tabbar and More bottom sheet.
  - 1.0.2 (2026-12-15): Show red disconnect badge on Sync tab and include Debug Lab inside More sheet.
  - 1.0.0 (2026-12-14): Initial MobileTabBar.
-->
<script lang="ts">
  import { appStore, type WorkspaceTab } from '../lib/stores/app-state.svelte';
  import { deviceProfile } from './device-profile.svelte';

  let moreOpen = $state(false);

  const secondaryTabs = $derived.by<Array<{ id: WorkspaceTab; title: string; subtitle: string }>>(() => {
    const base: Array<{ id: WorkspaceTab; title: string; subtitle: string }> = [
      { id: 'signin', title: 'Sign In & Import', subtitle: 'All 6 Roblox methods: Password, Email OTP, Passkey, Quick Login, Cookie & Browser' },
      { id: 'proxies', title: 'Proxy Pool', subtitle: 'Per-account HTTP/SOCKS5 proxies, latency probe & assignment' },
      { id: 'settings', title: 'Settings & Transfer', subtitle: 'Themes, Android Multi-Package, 6-format Export/Import, Updates & Legal' },
      { id: 'console', title: 'Live Console', subtitle: 'Redacted runtime audit logs' },
    ];
    if (appStore.debugMode) {
      base.unshift({ id: 'debug', title: 'Debug Lab', subtitle: 'Live <-> Die simulator, Unpair lab, 2FA preview & diagnostics' });
    }
    return base;
  });

  const isMoreActive = $derived(
    appStore.activeTab === 'signin' ||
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
      class="sheet glass-modal"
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
        {#each secondaryTabs as item (item.id)}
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

<div class="tabbar-host" class:ios-floating={deviceProfile.osPlatform !== 'android'} class:android-dock={deviceProfile.osPlatform === 'android'}>
  <nav
    class="tabbar"
    class:glass-dock={deviceProfile.osPlatform !== 'android'}
    class:android={deviceProfile.osPlatform === 'android'}
    aria-label="Mobile Navigation"
  >
    <button type="button" class="tab" class:active={appStore.activeTab === 'accounts'} onclick={() => go('accounts')}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><rect x="3" y="4" width="18" height="16" rx="3" fill="none" stroke="currentColor" stroke-width="1.9"/><path d="M7 9h10M7 13h6" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/></svg>
      <span>Vault</span>
      {#if appStore.accounts.length > 0}
        <em class="count">{appStore.accounts.length}</em>
      {/if}
    </button>

    <button type="button" class="tab" class:active={appStore.activeTab === 'servers'} onclick={() => go('servers')}>
      <svg viewBox="0 0 24 24" aria-hidden="true"><polygon points="6,4 20,12 6,20" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linejoin="round"/></svg>
      <span>Quick Join</span>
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
</div>

<style>
  /* iOS Detached Floating Liquid Glass Capsule */
  .tabbar-host.ios-floating {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 0;
    padding: 0 max(14px, env(safe-area-inset-right, 0px)) calc(10px + env(safe-area-inset-bottom, 0px)) max(14px, env(safe-area-inset-left, 0px));
    display: flex;
    justify-content: center;
    pointer-events: none;
    z-index: 35;
  }

  .tabbar-host.ios-floating .tabbar {
    pointer-events: auto;
    width: 100%;
    max-width: 480px;
    border-radius: 26px;
    padding: 6px;
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 2px;
  }

  /* Android Edge-to-Edge Material 3 Pill Dock */
  .tabbar-host.android-dock {
    flex-shrink: 0;
    width: 100%;
    z-index: 35;
  }

  .tabbar.android {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
    gap: 4px;
    padding: 8px max(8px, env(safe-area-inset-right, 0px)) max(12px, calc(10px + env(safe-area-inset-bottom, 0px))) max(8px, env(safe-area-inset-left, 0px));
    background: var(--dock-bg);
    border-top: 1px solid var(--rim-hover);
    backdrop-filter: var(--blur-dock);
    -webkit-backdrop-filter: var(--blur-dock);
  }

  .tab {
    position: relative;
    min-height: 48px;
    border: none;
    border-radius: 18px;
    background: transparent;
    color: var(--ink-2);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    padding: 4px 2px;
    cursor: pointer;
    min-width: 0;
    transition: background 150ms ease, color 150ms ease;
  }

  .tab svg {
    width: 20px;
    height: 20px;
    flex-shrink: 0;
  }

  .tab span {
    font-size: 10.5px;
    font-weight: 600;
    line-height: 1;
    white-space: nowrap;
  }

  .tab.active {
    color: var(--accent);
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent-rim);
  }

  .tabbar.android .tab.active {
    border-radius: 999px;
  }

  .count {
    position: absolute;
    top: 3px;
    right: 12%;
    font-style: normal;
    font-size: 9.5px;
    font-weight: 700;
    min-width: 16px;
    height: 16px;
    padding: 0 4px;
    border-radius: 999px;
    background: var(--accent);
    color: #060a12;
    display: inline-flex;
    align-items: center;
    justify-content: center;
  }
  .count.danger {
    background: var(--crimson);
    color: #ffffff;
  }

  .sheet-backdrop {
    position: fixed;
    inset: 0;
    background: rgba(5, 7, 12, 0.68);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    z-index: 60;
    display: flex;
    align-items: flex-end;
  }

  .sheet {
    width: 100%;
    max-width: 600px;
    margin: 0 auto;
    border-radius: 24px 24px 0 0;
    padding: 10px 16px calc(20px + env(safe-area-inset-bottom, 0px));
    display: flex;
    flex-direction: column;
    gap: 12px;
    max-height: 82dvh;
    overflow-y: auto;
  }

  .grabber {
    width: 38px;
    height: 4px;
    border-radius: 99px;
    background: rgba(148, 163, 184, 0.35);
    margin: 0 auto;
  }

  .sheet-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    font-size: 15px;
    color: var(--ink-1);
  }

  .close-btn {
    height: 32px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid var(--rim-hover);
    background: var(--surface);
    color: var(--accent);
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
    border-radius: 15px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    text-align: left;
    cursor: pointer;
  }

  .sheet-row.active {
    border-color: var(--accent-rim);
    background: var(--accent-soft);
  }

  .row-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .row-text strong { font-size: 14px; }
  .row-text span { font-size: 12px; color: var(--ink-2); }
  .chev { font-size: 20px; color: var(--ink-3); flex-shrink: 0; }

  @media (max-width: 375px) {
    .tabbar-host.ios-floating {
      padding-left: max(8px, env(safe-area-inset-left, 0px));
      padding-right: max(8px, env(safe-area-inset-right, 0px));
    }
    .tabbar-host.ios-floating .tabbar { padding: 4px; }
    .tabbar.android { gap: 2px; padding-left: max(4px, env(safe-area-inset-left, 0px)); padding-right: max(4px, env(safe-area-inset-right, 0px)); }
    .tab span { font-size: 10px; }
    .count { right: 6%; }
  }

  @media (max-height: 500px) and (orientation: landscape) {
    .tabbar-host.ios-floating { padding-bottom: calc(4px + env(safe-area-inset-bottom, 0px)); }
    .tabbar.android { padding-top: 4px; padding-bottom: calc(6px + env(safe-area-inset-bottom, 0px)); }
    .tab { min-height: 44px; flex-direction: row; gap: 5px; }
    .tabbar.android .tab { min-height: 48px; }
  }
</style>
