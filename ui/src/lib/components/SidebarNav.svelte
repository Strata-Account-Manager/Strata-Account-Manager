<!--
  Minimalist vertical workspace navigation rail.
  @version 1.0.7
  Changelog:
  - 1.0.7 (2026-12-15): Update fallback Tools Studio count badge to 26 tools.
  - 1.0.6 (2026-12-15): Use theme-aware surface variable instead of hardcoded dark background for Clean Light theme readability.
  - 1.0.5 (2026-12-15): Display Debug Lab tab when Debug Mode is active and highlight disconnected peer alerts on Remote & Mobile.
  - 1.0.4 (2026-12-14): Show live dynamic Tools Studio count (25 tools) instead of hardcoded 24.
  - 1.0.3 (2026-12-14): Add concise mobile tab labels, touch momentum horizontal scrolling, hidden scrollbar, and safe-area bottom padding on iOS/Android.
  - 1.0.2 (2026-12-14): Transform SidebarNav into a touch-friendly horizontal bottom navigation dock on viewports <= 820px for Android & iOS.
  - 1.0.1 (2026-12-13): Add dedicated Sign In & Import workspace tab to SidebarNav.
  - 1.0.0 (2026-12-13): Initial SidebarNav for all 7 SAM workspaces.
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { appStore, type WorkspaceTab } from '../stores/app-state.svelte';

  const navItems = $derived.by(() => {
    const base: Array<{ id: WorkspaceTab; label: string; mobileLabel: string; tag: string }> = [
      { id: 'accounts', label: EN.nav.accounts, mobileLabel: 'Accounts', tag: 'ACC' },
      { id: 'signin', label: EN.nav.signin, mobileLabel: 'Sign In', tag: 'NEW' },
      { id: 'servers', label: EN.nav.servers, mobileLabel: 'Servers', tag: 'SRV' },
      { id: 'tools', label: EN.nav.tools, mobileLabel: 'Tools', tag: '26' },
      { id: 'proxies', label: EN.nav.proxies, mobileLabel: 'Proxies', tag: 'PRX' },
      { id: 'remote', label: EN.nav.remote, mobileLabel: 'Sync', tag: 'P2P' },
      { id: 'settings', label: EN.nav.settings, mobileLabel: 'Settings', tag: 'CFG' },
      { id: 'console', label: EN.nav.console, mobileLabel: 'Logs', tag: 'LOG' },
    ];
    if (appStore.debugMode) {
      base.push({ id: 'debug', label: 'Debug Lab', mobileLabel: 'Debug', tag: 'DBG' });
    }
    return base;
  });
</script>

<aside class="sidebar">
  <nav class="nav-list" aria-label="Primary Workspaces">
    {#each navItems as item}
      <button
        type="button"
        class="nav-item"
        class:active={appStore.activeTab === item.id}
        onclick={() => {
          appStore.activeTab = item.id;
          if (item.id === 'console') void appStore.refreshLogs();
          if (item.id === 'settings') void appStore.refreshConfig();
        }}
      >
        <span class="nav-label desktop-label">{item.label}</span>
        <span class="nav-label mobile-label">{item.mobileLabel}</span>
        <span class="nav-tag" class:alert-tag={item.id === 'remote' && appStore.disconnectedPeerCount > 0} class:dbg-tag={item.id === 'debug'}>
          {#if item.id === 'accounts'}
            {appStore.accounts.length}
          {:else if item.id === 'tools'}
            {appStore.toolsCatalog.length || item.tag}
          {:else if item.id === 'proxies'}
            {appStore.proxies.length}
          {:else if item.id === 'remote' && appStore.disconnectedPeerCount > 0}
            !{appStore.disconnectedPeerCount}
          {:else}
            {item.tag}
          {/if}
        </span>
      </button>
    {/each}
  </nav>

  <footer class="sidebar-footer">
    <div class="portable-badge">Portable Zero-Install</div>
    <p class="version-line">
      {EN.brand.shortName} v{appStore.runtimeSummary?.version ?? '0.1.0'}
    </p>
  </footer>
</aside>

<style>
  .sidebar {
    width: 224px;
    flex-shrink: 0;
    background: var(--sam-surface);
    border-right: 1px solid var(--sam-border);
    padding: 14px 12px;
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    backdrop-filter: blur(20px);
  }

  .nav-list {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .nav-item {
    width: 100%;
    height: 38px;
    padding: 0 12px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid transparent;
    background: transparent;
    color: var(--sam-muted);
    font-size: 13px;
    font-weight: 500;
    display: flex;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
    transition: all 0.14s ease;
  }

  .nav-item:hover {
    background: rgba(255, 255, 255, 0.04);
    color: var(--sam-ink);
  }

  .nav-item.active {
    background: rgba(127, 178, 255, 0.14);
    border-color: rgba(127, 178, 255, 0.28);
    color: var(--sam-ink);
  }

  .nav-tag {
    font-size: 11px;
    padding: 2px 7px;
    border-radius: var(--sam-radius-pill);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-dim);
  }

  .nav-item.active .nav-tag {
    background: rgba(127, 178, 255, 0.22);
    color: var(--sam-blue);
  }
  .nav-tag.alert-tag {
    background: rgba(255, 69, 58, 0.24);
    color: var(--sam-red);
    font-weight: 700;
  }
  .nav-tag.dbg-tag {
    background: rgba(255, 159, 10, 0.24);
    color: var(--sam-amber);
    font-weight: 700;
  }

  .sidebar-footer {
    border-top: 1px solid var(--sam-border);
    padding-top: 12px;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .portable-badge {
    font-size: 11px;
    font-weight: 600;
    color: var(--sam-green);
  }

  .version-line {
    margin: 0;
    font-size: 11px;
    color: var(--sam-dim);
  }

  .mobile-label {
    display: none;
  }

  @media (max-width: 820px) {
    .sidebar {
      width: 100%;
      flex-shrink: 0;
      border-right: none;
      border-top: 1px solid var(--sam-border);
      padding: 8px 10px calc(10px + env(safe-area-inset-bottom, 0px));
      flex-direction: row;
      overflow-x: auto;
      overflow-y: hidden;
      -webkit-overflow-scrolling: touch;
      touch-action: pan-x;
      scrollbar-width: none;
    }

    .sidebar::-webkit-scrollbar {
      display: none;
    }

    .desktop-label {
      display: none;
    }

    .mobile-label {
      display: inline;
    }

    .nav-list {
      flex-direction: row;
      gap: 6px;
      width: max-content;
    }

    .nav-item {
      width: auto;
      height: 36px;
      padding: 0 11px;
      gap: 6px;
      white-space: nowrap;
      font-size: 12.5px;
      flex-shrink: 0;
    }

    .sidebar-footer {
      display: none;
    }
  }
</style>
