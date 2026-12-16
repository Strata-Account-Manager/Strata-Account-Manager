<!--
  Desktop Top Header featuring the large ergonomic 3-tier responsive Hotbar (>= 40px pills, 0% clipping
  across 1920x1080 @100%/125%/150%, 1440x900, 1366x768, 1280x720, 1024x768, and 900x700 split-screen),
  Quick Theme Switcher, live Region pill, Sponsor trigger, Command Palette shortcut, and OS quick controls.
  @version 1.0.8
  Changelog:
  - 1.0.8 (2026-12-16): Sync cookies773Locked and non-fatal warnings when toggling Multi-Instance from Hotbar across Windows, macOS, and Linux (Sober).
  - 1.0.7 (2026-12-16): Add Desktop-only Extensions tab with active count badge and recalibrate 3-tier Desktop Header breakpoints (Wide >=1640px, Laptop 1360-1639px 1-row for 9 tabs, Compact <=1359px or 10 Debug tabs <=1520px 2-row) for 0% clipping down to 900x700.
  - 1.0.6 (2026-12-16): Implement 3-tier Desktop Header responsive system (Wide >=1560px 1-row, Laptop 1340-1559px compact right actions preserving full Hotbar text at 1366x768 even with 9 Debug tabs, Compact Desktop 861-1339px clean 2-row centered Hotbar) and fix QuickThemeSwitcher compact prop.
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
    const extActive = appStore.extensionsStatus?.summary.active_dirs.length ?? 0;
    const items: Array<{ id: WorkspaceTab; label: string; badge?: string | number; alert?: boolean; isDebug?: boolean }> = [
      { id: 'accounts', label: EN.nav.accounts, badge: appStore.accounts.length > 0 ? appStore.accounts.length : undefined },
      { id: 'signin', label: EN.nav.signin },
      { id: 'servers', label: EN.nav.servers },
      { id: 'tools', label: EN.nav.tools, badge: appStore.toolsCatalog.length || 26 },
      { id: 'extensions', label: EN.nav.extensions, badge: extActive > 0 ? extActive : undefined },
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
    if (tab === 'extensions') void appStore.refreshExtensionsStatus();
  }

  async function toggleMultiInstance() {
    const next = !appStore.multiInstance.enabled;
    const res = await samApi.launcherSetMultiInstance(next);
    if (res.ok && res.data) {
      appStore.multiInstance = res.data;
      if (typeof res.data.cookies_773_locked === 'boolean') {
        appStore.cookies773Locked = res.data.cookies_773_locked;
      }
      if (res.data.warning) {
        appStore.pushToast('warn', res.data.warning);
      } else {
        appStore.pushToast(
          'info',
          next
            ? `Multi-Instance enabled (${res.data.active_handler ?? deviceProfile.desktopOs}).`
            : 'Multi-Instance disabled.',
        );
      }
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

<header class="desktop-header" class:has-debug-tab={appStore.debugMode}>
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
    <QuickThemeSwitcher hideLabelBelow1560={true} />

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
      <span class="act-label">Sponsor</span>
    </button>

    {#if showMultiInstance}
      <button
        type="button"
        class="ctrl-pill"
        class:active={appStore.multiInstance.enabled}
        onclick={toggleMultiInstance}
        title="Toggle native Multi-Instance support"
      >
        <span class="act-label">Multi:</span>
        <span class="compact-prefix" aria-hidden="true">M·</span>
        <strong>{appStore.multiInstance.enabled ? 'ON' : 'OFF'}</strong>
      </button>
    {/if}

    <button
      type="button"
      class="ctrl-pill"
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
    min-height: 68px;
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
    order: 1;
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

  /* Large Ergonomic Hotbar (>= 40px pill items, zero text clipping across all desktop widths) */
  .hotbar {
    order: 2;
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
  .hotbar::-webkit-scrollbar { display: none; }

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
    gap: 6px;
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

  .hotbar-item.debug-tab { color: var(--amber); }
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
    order: 3;
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .compact-prefix { display: none; }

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

  .sponsor-pill .heart { color: #f472b6; font-size: 13px; }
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
  .region-pill.warn { border-color: var(--amber-rim-mid); background: var(--amber-soft); color: var(--amber); }
  .region-pill.warn .dot { background: var(--amber); }
  .region-pill.safe { border-color: var(--live-rim); background: var(--live-soft); color: var(--live); }
  .region-pill.safe .dot { background: var(--live); }

  kbd { font-family: var(--font-mono); font-size: 11px; color: var(--ink-2); }

  /* Tier B (1360px–1639px: 1366x768 laptop, 1440x900 macOS, 1920x1080 @125% = 1536px):
     Compact right utility labels FIRST so all 9 Desktop Hotbar tabs render 100% full text at 40px height. */
  @media (max-width: 1639px) and (min-width: 1360px) {
    .desktop-header { padding: 0 12px; gap: 8px; }
    .ver-pill, .act-label { display: none; }
    .compact-prefix { display: inline; opacity: 0.72; }
    .sponsor-pill { width: 34px; padding: 0; justify-content: center; }
    .region-pill, .ctrl-pill, .cmd-pill { padding: 0 8px; gap: 4px; font-size: 11.5px; }
    .header-actions { gap: 4px; }
    .hotbar { gap: 2px; padding: 4px; }
    .hotbar-item { padding: 0 10px; font-size: 12.5px; gap: 4px; }
  }

  /* Tier C (861px–1359px: 1280x720, 1920x1080 @150%, 1024x768, 900x700 split-screen, or 10 Debug tabs <=1520px):
     Clean 2-row frosted header — Row 1 Brand + Actions, Row 2 full-width centered 40px Hotbar with 0% clipping. */
  @media (max-width: 1359px) {
    .desktop-header {
      flex-wrap: wrap;
      padding: 8px 14px 10px;
      gap: 8px 12px;
    }
    .brand-cluster { order: 1; }
    .header-actions { order: 2; margin-left: auto; }
    .hotbar {
      order: 3;
      flex: 1 0 100%;
      justify-content: center;
      border-radius: 16px;
      padding: 4px 6px;
      gap: 3px;
    }
    .hotbar-item {
      height: 40px;
      padding: 0 11px;
      font-size: 13px;
      gap: 5px;
    }
  }

  @media (max-width: 1520px) {
    .desktop-header.has-debug-tab {
      flex-wrap: wrap;
      padding: 8px 14px 10px;
      gap: 8px 12px;
    }
    .desktop-header.has-debug-tab .brand-cluster { order: 1; }
    .desktop-header.has-debug-tab .header-actions { order: 2; margin-left: auto; }
    .desktop-header.has-debug-tab .hotbar {
      order: 3;
      flex: 1 0 100%;
      justify-content: center;
      border-radius: 16px;
      padding: 4px 6px;
      gap: 3px;
    }
  }

  @media (max-width: 1080px) {
    .hotbar-item {
      padding: 0 8.5px;
      font-size: 12.25px;
      gap: 4px;
    }
  }

  @media (max-width: 980px) {
    .hotbar { gap: 2px; padding: 4px; }
    .hotbar-item {
      padding: 0 7.5px;
      font-size: 11.75px;
      gap: 3px;
    }
    .hotbar-badge { padding: 1px 5px; font-size: 10px; }
    .act-label { display: none; }
    .sponsor-pill { width: 34px; padding: 0; justify-content: center; }
  }
</style>
