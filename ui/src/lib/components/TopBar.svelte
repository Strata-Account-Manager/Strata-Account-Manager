<!--
  Desktop Top Header featuring the large ergonomic Hotbar, Quick Theme Switcher, live Region pill,
  Sponsor trigger, Command Palette shortcut, and OS-native quick controls (Multi-Instance & Status Notch).
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-15): Upgrade to Strata Liquid Glass 68px top bar hosting the spacious 40px Hotbar, QuickThemeSwitcher, tasteful Sponsor button, and 1366x768-safe responsive compaction.
  - 1.0.4 (2026-12-15): Use theme-aware surface variable for light readability, sync notchOpen with runtimeSummary, and force cache-busting Geo-IP recheck on region pill click.
  - 1.0.3 (2026-12-14): Show macOS `⌘K` shortcut label and hide Windows-only Multi-Instance pill on macOS/Linux.
  - 1.0.2 (2026-12-14): Add iOS safe-area top inset and prevent pill text wrapping.
  - 1.0.0 (2026-12-13): Initial TopBar component for Strata Account Manager (SAM).
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { samApi } from '../api/tauri-client';
  import { appStore, type WorkspaceTab } from '../stores/app-state.svelte';
  import { deviceProfile } from '../../mobile/device-profile.svelte';
  import QuickThemeSwitcher from './QuickThemeSwitcher.svelte';

  let notchOpen = $state(false);
  $effect(() => {
    if (appStore.runtimeSummary) {
      notchOpen = appStore.runtimeSummary.notch_visible;
    }
  });

  const cmdKeyLabel = $derived(deviceProfile.desktopOs === 'macos' ? '⌘K' : 'Ctrl+K');
  const showMultiInstance = $derived(
    deviceProfile.desktopOs === 'windows' || appStore.multiInstance.supported,
  );

  const hotbarItems = $derived.by(() => {
    const items: Array<{ id: WorkspaceTab; label: string; badge?: string | number; alert?: boolean; isDebug?: boolean }> = [
      { id: 'accounts', label: EN.nav.accounts, badge: appStore.accounts.length > 0 ? appStore.accounts.length : undefined },
      { id: 'signin', label: EN.nav.signin },
      { id: 'servers', label: EN.nav.servers },
      { id: 'tools', label: EN.nav.tools, badge: appStore.toolsCatalog.length || 26 },
      { id: 'proxies', label: EN.nav.proxies, badge: appStore.proxies.length > 0 ? appStore.proxies.length : undefined },
      {
        id: 'remote',
        label: EN.nav.remote,
        badge: appStore.disconnectedPeerCount > 0 ? `!${appStore.disconnectedPeerCount}` : undefined,
        alert: appStore.disconnectedPeerCount > 0,
      },
      { id: 'settings', label: EN.nav.settings },
      { id: 'console', label: EN.nav.console },
    ];
    if (appStore.debugMode) {
      items.push({ id: 'debug', label: 'Debug', isDebug: true });
    }
    return items;
  });

  function selectTab(tab: WorkspaceTab) {
    appStore.activeTab = tab;
    if (tab === 'console') void appStore.refreshLogs();
    if (tab === 'settings') void appStore.refreshConfig();
  }

  async function toggleMultiInstance() {
    const next = !appStore.multiInstance.enabled;
    const res = await samApi.launcherSetMultiInstance(next);
    if (res.ok && res.data) {
      appStore.multiInstance = res.data;
      appStore.pushToast('info', next ? 'Multi-Instance enabled.' : 'Multi-Instance disabled.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating Multi-Instance state.');
    }
  }

  async function toggleNotch() {
    const next = !notchOpen;
    const res = await samApi.systemToggleFloatingNotch(next);
    if (res.ok && res.data !== null) {
      notchOpen = res.data;
    } else {
      appStore.pushToast('warn', res.error?.message ?? 'Status Notch requires desktop runtime.');
    }
  }
</script>

<header class="desktop-header">
  <div class="brand-cluster">
    <div class="brand-mark" aria-hidden="true">
      <span class="layer l1"></span>
      <span class="layer l2"></span>
      <span class="layer l3"></span>
    </div>
    <span class="brand-title">{EN.brand.shortName}</span>
    <span class="ver-pill">v{appStore.runtimeSummary?.version ?? '0.1.0'}</span>
  </div>

  <nav class="hotbar" aria-label="Primary Hotbar">
    {#each hotbarItems as item (item.id)}
      <button
        type="button"
        class="hotbar-item"
        class:active={appStore.activeTab === item.id}
        class:debug-tab={item.isDebug}
        onclick={() => selectTab(item.id)}
      >
        <span>{item.label}</span>
        {#if item.badge !== undefined}
          <span class="hotbar-badge" class:alert={item.alert}>{item.badge}</span>
        {/if}
      </button>
    {/each}
  </nav>

  <div class="header-actions">
    <QuickThemeSwitcher />

    <button
      type="button"
      class="region-pill"
      class:warn={appStore.regionCountry === 'VN'}
      class:safe={appStore.regionCountry !== 'VN' && appStore.regionCountry !== 'UNKNOWN'}
      onclick={() => appStore.refreshRegionStatus(true)}
      title="Click to re-check current exit IP region"
    >
      <span class="dot"></span>
      <span class="region-text">
        {#if appStore.regionCountry === 'VN'}
          VN IP
        {:else if appStore.regionCountry === 'UNKNOWN'}
          IP…
        {:else}
          {appStore.regionCountry}
        {/if}
      </span>
    </button>

    <button
      type="button"
      class="sponsor-pill"
      onclick={() => (appStore.sponsorModalOpen = true)}
      title="Support open-source development"
    >
      <span class="heart" aria-hidden="true">♡</span>
      <span class="hide-compact-label">Sponsor</span>
    </button>

    {#if showMultiInstance}
      <button
        type="button"
        class="ctrl-pill"
        class:active={appStore.multiInstance.enabled}
        onclick={toggleMultiInstance}
        title="Toggle native Multi-Instance support"
      >
        <span class="hide-compact-label">Multi:</span>
        <strong>{appStore.multiInstance.enabled ? 'ON' : 'OFF'}</strong>
      </button>
    {/if}

    <button
      type="button"
      class="ctrl-pill hide-tight"
      class:active={notchOpen}
      onclick={toggleNotch}
      title="Toggle Floating Status Notch window"
    >
      Notch
    </button>

    <button
      type="button"
      class="cmd-pill"
      onclick={() => (appStore.commandPaletteOpen = true)}
      title="Open Command Palette ({cmdKeyLabel})"
    >
      <kbd>{cmdKeyLabel}</kbd>
    </button>
  </div>
</header>

<style>
  .desktop-header {
    height: 68px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    background: var(--shell-bg);
    border-bottom: 1px solid var(--rim);
    backdrop-filter: var(--blur-shell);
    -webkit-backdrop-filter: var(--blur-shell);
    position: relative;
    z-index: 30;
    flex-shrink: 0;
    user-select: none;
  }

  .brand-cluster {
    display: flex;
    align-items: center;
    gap: 9px;
    flex-shrink: 0;
  }

  .brand-mark {
    width: 32px;
    height: 32px;
    border-radius: 10px;
    background: linear-gradient(145deg, #0d1322, #1b2844);
    border: 1px solid rgba(56, 189, 248, 0.35);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.2), 0 4px 12px rgba(0, 0, 0, 0.28);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
  }

  .layer {
    display: block;
    height: 3px;
    border-radius: 99px;
    background: linear-gradient(90deg, #38bdf8, #818cf8);
  }
  .l1 { width: 15px; }
  .l2 { width: 11px; opacity: 0.88; }
  .l3 { width: 8px; opacity: 0.72; }

  .brand-title {
    font-family: var(--font-display);
    font-weight: 700;
    font-size: 16px;
    letter-spacing: -0.025em;
    color: var(--ink-1);
  }

  .ver-pill {
    font-family: var(--font-mono);
    font-size: 10.5px;
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--well);
    color: var(--ink-3);
    border: 1px solid var(--rim);
  }

  /* Large Ergonomic Hotbar (>= 40px pill items, crisp active frosted pill) */
  .hotbar {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 5px;
    border-radius: 999px;
    background: var(--well);
    border: 1px solid var(--rim);
    box-shadow: var(--spec);
    min-width: 0;
    max-width: 100%;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .hotbar::-webkit-scrollbar {
    display: none;
  }

  .hotbar-item {
    height: 40px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--ink-2);
    font-size: 13.5px;
    font-weight: 560;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
    transition: all 160ms cubic-bezier(0.22, 1, 0.36, 1);
  }

  .hotbar-item:hover {
    color: var(--ink-1);
    background: rgba(255, 255, 255, 0.045);
  }

  .hotbar-item.active {
    background: var(--surface-hover);
    color: var(--ink-1);
    border-color: var(--rim-hover);
    box-shadow: var(--spec-strong), 0 3px 12px rgba(0, 0, 0, 0.18);
  }

  .hotbar-item.debug-tab {
    color: var(--amber);
  }
  .hotbar-item.debug-tab.active {
    background: var(--amber-soft);
    border-color: var(--amber-rim-mid);
  }

  .hotbar-badge {
    font-size: 10.5px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
    font-family: var(--font-mono);
  }
  .hotbar-badge.alert {
    background: var(--crimson-soft);
    color: var(--crimson);
  }

  .header-actions {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .region-pill,
  .sponsor-pill,
  .ctrl-pill,
  .cmd-pill {
    height: 34px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--rim);
    box-shadow: var(--spec);
    color: var(--ink-1);
    font-size: 12px;
    font-weight: 560;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
    transition: all 140ms ease;
  }

  .region-pill:hover,
  .sponsor-pill:hover,
  .ctrl-pill:hover,
  .cmd-pill:hover {
    border-color: var(--rim-hover);
    background: var(--surface-hover);
  }

  .sponsor-pill .heart {
    color: #f472b6;
    font-size: 13px;
  }

  .ctrl-pill.active {
    background: var(--accent-soft);
    border-color: var(--accent-rim);
    color: var(--accent);
  }

  .region-pill .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ink-3);
  }
  .region-pill.warn {
    border-color: var(--amber-rim-mid);
    background: var(--amber-soft);
    color: var(--amber);
  }
  .region-pill.warn .dot {
    background: var(--amber);
  }
  .region-pill.safe {
    border-color: var(--live-rim);
    background: var(--live-soft);
    color: var(--live);
  }
  .region-pill.safe .dot {
    background: var(--live);
  }

  kbd {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--ink-2);
  }

  /* Ergonomic laptop 1366x768 & 1280x720 adaptation: zero horizontal overflow while keeping Hotbar spacious */
  @media (max-width: 1340px) {
    .desktop-header {
      padding: 0 14px;
      gap: 8px;
    }
    .hotbar-item {
      padding: 0 11px;
      font-size: 13px;
      gap: 5px;
    }
    .hide-compact-label {
      display: none;
    }
    .ver-pill {
      display: none;
    }
  }

  @media (max-width: 1120px) {
    .hide-tight {
      display: none;
    }
  }
</style>
