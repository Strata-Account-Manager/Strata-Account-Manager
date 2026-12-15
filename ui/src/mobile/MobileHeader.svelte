<!--
  Native-style iOS & Android frosted top bar with automatic safe-area notch / Dynamic Island insets.
  @version 1.0.3
  Changelog:
  - 1.0.3 (2026-12-15): Use theme-aware surface variable for Clean Light readability and force cache-busting Geo-IP recheck on region chip tap.
  - 1.0.2 (2026-12-15): Add Debug Lab title, red disconnect alert indicator on P2P chip when a peer disconnected, and quick DBG chip in Debug Mode.
  - 1.0.1 (2026-12-14): Add Android status-bar top inset safeguard and compact 360px phone header refinement without changing iOS layout.
  - 1.0.0 (2026-12-14): Initial MobileHeader designed specifically for iOS and Android screens without desktop clutter.
-->
<script lang="ts">
  import { appStore } from '../lib/stores/app-state.svelte';
  import { deviceProfile } from './device-profile.svelte';

  const titles: Record<string, string> = {
    accounts: 'Vault',
    signin: 'Sign In',
    tools: 'Tools Studio',
    remote: 'Device Sync',
    servers: 'Servers & Outfits',
    proxies: 'Proxy Pool',
    settings: 'Settings',
    console: 'Live Console',
    debug: 'Debug Lab',
  };

  const title = $derived(
    !appStore.vaultStatus.unlocked && appStore.activeTab === 'accounts'
      ? 'SAM Vault'
      : (titles[appStore.activeTab] ?? 'SAM'),
  );
</script>

<header
  class="mob-header"
  class:compact={deviceProfile.sizeClass === 'compact'}
  class:android={deviceProfile.osPlatform === 'android'}
>
  <div class="left">
    <div class="emblem" aria-hidden="true">
      <span class="l l1"></span>
      <span class="l l2"></span>
      <span class="l l3"></span>
    </div>
    <h1 class="title">{title}</h1>
  </div>

  <div class="right">
    <button
      type="button"
      class="region-chip"
      class:warn={appStore.regionCountry === 'VN'}
      class:safe={appStore.regionCountry !== 'VN' && appStore.regionCountry !== 'UNKNOWN'}
      onclick={() => appStore.refreshRegionStatus(true)}
    >
      <span class="dot"></span>
      {#if appStore.regionCountry === 'VN'}
        VN IP
      {:else if appStore.regionCountry === 'UNKNOWN'}
        IP…
      {:else}
        {appStore.regionCountry}
      {/if}
    </button>

    <button
      type="button"
      class="sync-chip"
      class:active={appStore.activeTab === 'remote'}
      class:alert={appStore.disconnectedPeerCount > 0}
      onclick={() => (appStore.activeTab = 'remote')}
      aria-label="Open Multi-Device Sync"
    >
      {#if appStore.disconnectedPeerCount > 0}
        <span class="alert-dot"></span>
      {/if}
      P2P
    </button>
  </div>
</header>

<style>
  .mob-header {
    flex-shrink: 0;
    padding: calc(10px + env(safe-area-inset-top, 0px)) 16px 10px;
    padding-left: max(16px, env(safe-area-inset-left, 0px));
    padding-right: max(16px, env(safe-area-inset-right, 0px));
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border-bottom: 1px solid var(--sam-border);
    backdrop-filter: blur(22px);
    -webkit-backdrop-filter: blur(22px);
    z-index: 20;
  }

  .mob-header.compact {
    padding-left: max(12px, env(safe-area-inset-left, 0px));
    padding-right: max(12px, env(safe-area-inset-right, 0px));
  }

  .mob-header.android {
    padding-top: max(12px, calc(8px + env(safe-area-inset-top, 0px)));
    min-height: 54px;
  }

  .left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }

  .emblem {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    background: linear-gradient(145deg, #0b0d14, #1b1f33);
    border: 1px solid rgba(127, 178, 255, 0.3);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 3px;
    flex-shrink: 0;
  }

  .l {
    height: 2.5px;
    border-radius: 99px;
    background: linear-gradient(90deg, var(--sam-blue), var(--sam-purple));
  }
  .l1 { width: 14px; }
  .l2 { width: 10px; opacity: 0.86; }
  .l3 { width: 7px; opacity: 0.7; }

  .title {
    margin: 0;
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.02em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .mob-header.compact .title {
    font-size: 15.5px;
  }

  .right {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-shrink: 0;
  }

  .region-chip,
  .sync-chip {
    height: 30px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.05);
    color: var(--sam-ink);
    font-size: 11.5px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
    white-space: nowrap;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--sam-dim);
  }
  .region-chip.warn {
    border-color: rgba(255, 159, 10, 0.45);
    background: rgba(255, 159, 10, 0.14);
    color: var(--sam-amber);
  }
  .region-chip.warn .dot { background: var(--sam-amber); }
  .region-chip.safe {
    border-color: rgba(48, 209, 88, 0.4);
    background: rgba(48, 209, 88, 0.14);
    color: var(--sam-green);
  }
  .region-chip.safe .dot { background: var(--sam-green); }

  .sync-chip.active {
    background: rgba(127, 178, 255, 0.2);
    border-color: rgba(127, 178, 255, 0.5);
    color: var(--sam-blue);
  }
  .sync-chip.alert {
    border-color: rgba(255, 69, 58, 0.65);
    background: rgba(255, 69, 58, 0.16);
    color: var(--sam-red);
  }
  .alert-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--sam-red);
  }
</style>
