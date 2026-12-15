<!--
  Frosted glass top navigation bar with Ctrl+K command trigger, live region badge, and quick toggles.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-15): Use theme-aware surface variable for Clean Light readability, sync notchOpen with runtimeSummary, and force cache-busting Geo-IP recheck on region pill click.
  - 1.0.3 (2026-12-14): Show macOS `⌘K` shortcut label and hide Windows-only Multi-Instance pill on macOS/Linux.
  - 1.0.2 (2026-12-14): Add iOS safe-area top inset, hide desktop-only Multi-Instance & Status Notch buttons on mobile viewports, and prevent pill text wrapping.
  - 1.0.1 (2026-12-14): Compact TopBar layout on mobile viewports <= 820px for Android & iOS screens.
  - 1.0.0 (2026-12-13): Initial TopBar component for Strata Account Manager (SAM).
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { samApi } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  let notchOpen = $state(false);
  $effect(() => {
    if (appStore.runtimeSummary) {
      notchOpen = appStore.runtimeSummary.notch_visible;
    }
  });
  const cmdKeyLabel = $derived(deviceProfile.desktopOs === 'macos' ? '⌘K' : 'Ctrl+K');
  const showMultiInstance = $derived(deviceProfile.desktopOs === 'windows' || appStore.multiInstance.supported);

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

<header class="topbar">
  <div class="brand-cluster">
    <div class="brand-mark" aria-hidden="true">
      <span class="layer l1"></span>
      <span class="layer l2"></span>
      <span class="layer l3"></span>
    </div>
    <div class="brand-copy">
      <span class="brand-name">{EN.brand.name}</span>
      <span class="brand-pill">{EN.brand.shortName}</span>
    </div>
  </div>

  <button
    type="button"
    class="cmd-trigger"
    onclick={() => (appStore.commandPaletteOpen = true)}
  >
    <span class="cmd-placeholder">{EN.topbar.searchPlaceholder}</span>
    <kbd>{cmdKeyLabel}</kbd>
  </button>

  <div class="status-cluster">
    <button
      type="button"
      class="region-pill"
      class:warn={appStore.regionCountry === 'VN'}
      class:safe={appStore.regionCountry !== 'VN' && appStore.regionCountry !== 'UNKNOWN'}
      onclick={() => appStore.refreshRegionStatus(true)}
      title="Click to re-check current exit IP region"
    >
      <span class="dot"></span>
      {#if appStore.regionCountry === 'VN'}
        {EN.topbar.regionVn}
      {:else if appStore.regionCountry === 'UNKNOWN'}
        {EN.topbar.regionUnknown}
      {:else}
        {appStore.regionCountry} — {EN.topbar.regionSafe}
      {/if}
    </button>

    {#if showMultiInstance}
      <button
        type="button"
        class="ghost-pill desktop-only"
        class:active={appStore.multiInstance.enabled}
        onclick={toggleMultiInstance}
      >
        {EN.topbar.multiInstance}: {appStore.multiInstance.enabled ? 'ON' : 'OFF'}
      </button>
    {/if}

    <button
      type="button"
      class="ghost-pill desktop-only"
      class:active={notchOpen}
      onclick={toggleNotch}
    >
      {EN.topbar.notchButton}
    </button>
  </div>
</header>

<style>
  .topbar {
    height: 54px;
    padding: 0 18px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 16px;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border-bottom: 1px solid var(--sam-border);
    backdrop-filter: blur(20px);
    position: relative;
    z-index: 10;
  }

  .brand-cluster {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 210px;
  }

  .brand-mark {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    background: linear-gradient(145deg, #0b0d14, #1b1f33);
    border: 1px solid var(--sam-border-strong);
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
    background: linear-gradient(90deg, var(--sam-blue), var(--sam-purple));
  }
  .l1 { width: 14px; }
  .l2 { width: 11px; opacity: 0.85; }
  .l3 { width: 8px; opacity: 0.7; }

  .brand-copy {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .brand-name {
    font-size: 14px;
    font-weight: 600;
    letter-spacing: -0.015em;
  }

  .brand-pill {
    font-size: 11px;
    font-weight: 600;
    padding: 2px 8px;
    border-radius: var(--sam-radius-pill);
    background: rgba(127, 178, 255, 0.14);
    color: var(--sam-blue);
    border: 1px solid rgba(127, 178, 255, 0.25);
  }

  .cmd-trigger {
    flex: 1;
    max-width: 440px;
    height: 34px;
    padding: 0 12px;
    border-radius: var(--sam-radius-sm);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
    color: var(--sam-muted);
    display: flex;
    align-items: center;
    justify-content: space-between;
    cursor: pointer;
    font-size: 13px;
    transition: border-color 0.15s ease, background 0.15s ease;
  }

  .cmd-trigger:hover {
    border-color: var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
  }

  kbd {
    font-family: inherit;
    font-size: 11px;
    padding: 2px 6px;
    border-radius: 6px;
    background: rgba(255, 255, 255, 0.08);
    color: var(--sam-ink);
  }

  .status-cluster {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .region-pill,
  .ghost-pill {
    height: 30px;
    padding: 0 12px;
    border-radius: var(--sam-radius-pill);
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
    color: var(--sam-ink);
    font-size: 12px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    transition: all 0.15s ease;
  }

  .region-pill:hover,
  .ghost-pill:hover {
    border-color: var(--sam-border-strong);
    background: var(--sam-surface-hover);
  }

  .ghost-pill.active {
    background: rgba(127, 178, 255, 0.16);
    border-color: rgba(127, 178, 255, 0.45);
    color: var(--sam-blue);
  }

  .region-pill .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--sam-dim);
  }
  .region-pill.warn {
    border-color: rgba(255, 159, 10, 0.45);
    background: rgba(255, 159, 10, 0.12);
    color: var(--sam-amber);
  }
  .region-pill.warn .dot { background: var(--sam-amber); }
  .region-pill.safe {
    border-color: rgba(48, 209, 88, 0.4);
    background: rgba(48, 209, 88, 0.12);
    color: var(--sam-green);
  }
  .region-pill.safe .dot { background: var(--sam-green); }

  @media (max-width: 820px) {
    .topbar {
      height: auto;
      min-height: calc(50px + env(safe-area-inset-top, 0px));
      padding: calc(8px + env(safe-area-inset-top, 0px)) 14px 8px;
      gap: 8px;
    }
    .brand-cluster {
      min-width: auto;
    }
    .brand-name,
    .cmd-trigger,
    .desktop-only {
      display: none;
    }
    .region-pill {
      padding: 0 11px;
      font-size: 11.5px;
      white-space: nowrap;
      flex-shrink: 0;
    }
  }
</style>
