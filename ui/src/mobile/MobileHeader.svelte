<!--
  Native-style iOS & Android Strata Liquid Glass top header with safe-area notch/Dynamic Island insets,
  compact Quick Theme Switcher, Sponsor button, live Region chip, and P2P Sync indicator.
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-16): Optimize compact mobile header spacing (360px Android / 375px iPhone SE) so long titles like Tools Studio, Device Sync, and Live Console never get crushed by utility chips.
  - 1.0.4 (2026-12-15): Upgrade to Strata Liquid Glass frosted header with compact QuickThemeSwitcher and Sponsor icon button across iOS & Android.
  - 1.0.3 (2026-12-15): Use theme-aware surface variable and force cache-busting Geo-IP recheck on region chip tap.
  - 1.0.2 (2026-12-15): Add Debug Lab title and red disconnect alert indicator on P2P chip.
  - 1.0.0 (2026-12-14): Initial MobileHeader.
-->
<script lang="ts">
  import { appStore } from '../lib/stores/app-state.svelte';
  import { deviceProfile } from './device-profile.svelte';
  import QuickThemeSwitcher from '../lib/components/QuickThemeSwitcher.svelte';

  const titles: Record<string, string> = {
    accounts: 'Vault',
    signin: 'Sign In',
    tools: 'Tools Studio',
    remote: 'Device Sync',
    servers: 'Quick Join',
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
    <QuickThemeSwitcher compact={true} />

    <button
      type="button"
      class="icon-chip"
      onclick={() => (appStore.sponsorModalOpen = true)}
      aria-label="Sponsor SAM"
      title="Support SAM"
    >
      ♡
    </button>

    <button
      type="button"
      class="region-chip"
      class:warn={appStore.regionCountry === 'VN'}
      class:safe={appStore.regionCountry !== 'VN' && appStore.regionCountry !== 'UNKNOWN'}
      onclick={() => appStore.refreshRegionStatus(true)}
    >
      <span class="dot"></span>
      {#if appStore.regionCountry === 'VN'}
        VN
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
    padding: calc(10px + env(safe-area-inset-top, 0px)) 14px 10px;
    padding-left: max(14px, env(safe-area-inset-left, 0px));
    padding-right: max(14px, env(safe-area-inset-right, 0px));
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    background: var(--shell-bg);
    border-bottom: 1px solid var(--rim);
    backdrop-filter: var(--blur-shell);
    -webkit-backdrop-filter: var(--blur-shell);
    z-index: 25;
  }

  .mob-header.android {
    padding-top: max(12px, calc(8px + env(safe-area-inset-top, 0px)));
    min-height: 56px;
  }

  .left {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    flex: 1 1 auto;
  }

  .emblem {
    width: 30px;
    height: 30px;
    border-radius: 10px;
    background: linear-gradient(145deg, #0d1322, #1b2844);
    border: 1px solid rgba(56, 189, 248, 0.36);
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
    background: linear-gradient(90deg, #38bdf8, #818cf8);
  }
  .l1 { width: 14px; }
  .l2 { width: 10px; opacity: 0.86; }
  .l3 { width: 7px; opacity: 0.7; }

  .title {
    margin: 0;
    font-family: var(--font-display);
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.02em;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--ink-1);
  }

  .mob-header.compact .title {
    font-size: 15.5px;
  }

  .right {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-shrink: 0;
  }

  .icon-chip {
    width: 32px;
    height: 32px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: #f472b6;
    font-size: 14px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
  }

  .region-chip,
  .sync-chip {
    height: 32px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 11.5px;
    font-weight: 600;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
    white-space: nowrap;
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--ink-3);
  }
  .region-chip.warn {
    border-color: var(--amber-rim-mid);
    background: var(--amber-soft);
    color: var(--amber);
  }
  .region-chip.warn .dot { background: var(--amber); }
  .region-chip.safe {
    border-color: var(--live-rim);
    background: var(--live-soft);
    color: var(--live);
  }
  .region-chip.safe .dot { background: var(--live); }

  .sync-chip.active {
    background: var(--accent-soft);
    border-color: var(--accent-rim);
    color: var(--accent);
  }
  .sync-chip.alert {
    border-color: var(--crimson-rim-mid);
    background: var(--crimson-soft);
    color: var(--crimson);
  }
  .alert-dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--crimson);
  }

  @media (max-width: 380px) {
    .mob-header {
      padding-left: max(10px, env(safe-area-inset-left, 0px));
      padding-right: max(10px, env(safe-area-inset-right, 0px));
      gap: 6px;
    }
    .left { gap: 7px; }
    .emblem { width: 26px; height: 26px; border-radius: 8px; }
    .title { font-size: 14.5px; }
    .right { gap: 4px; }
    .icon-chip { width: 30px; height: 30px; font-size: 13px; }
    .region-chip, .sync-chip { height: 30px; padding: 0 7px; font-size: 11px; gap: 4px; }
  }
</style>
