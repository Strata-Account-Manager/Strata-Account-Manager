<!--
  Dedicated Native Mobile Application Shell for iOS (iPhone SE to Pro Max, iPad) and Android (Compact to Tablet).
  Uses a single guaranteed touch-scrollable `<main class="mob-scroll">` container so iOS WKWebView never locks scrolling.
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-16): Redirect Desktop-only 'extensions' tab cleanly to MobileAccountsView so Desktop extension UI never surfaces on Mobile.
  - 1.0.4 (2026-12-15): Adopt translucent Strata Liquid Glass backdrop and reserve bottom scroll clearance for the detached iOS floating capsule tab bar.
  - 1.0.3 (2026-12-15): Reload cleanly to standard mode from Mobile Debug Lab top ribbon Exit button.
  - 1.0.2 (2026-12-15): Route opt-in DebugLabView and render distinct amber Debug Lab ribbon on mobile when Debug Mode is active.
  - 1.0.1 (2026-12-14): Auto-hide bottom tab bar when Android soft keyboard opens and add Android Material 3 edge-to-edge padding & 48dp touch target polish (keeping iOS untouched).
  - 1.0.0 (2026-12-14): Initial MobileAppShell isolating mobile navigation, safe-areas, and mobile-native views from Desktop.
-->
<script lang="ts">
  import MobileHeader from './MobileHeader.svelte';
  import MobileTabBar from './MobileTabBar.svelte';
  import MobileVaultUnlock from './views/MobileVaultUnlock.svelte';
  import MobileAccountsView from './views/MobileAccountsView.svelte';
  import MobileSyncView from './views/MobileSyncView.svelte';
  import MobileSettingsView from './views/MobileSettingsView.svelte';
  import SignInHubView from '../views/auth/SignInHubView.svelte';
  import ServersExplorerView from '../views/servers/ServersExplorerView.svelte';
  import ToolsStudioView from '../views/tools/ToolsStudioView.svelte';
  import ProxyPoolView from '../views/proxies/ProxyPoolView.svelte';
  import LiveConsoleView from '../views/console/LiveConsoleView.svelte';
  import DebugLabView from '../views/debug/DebugLabView.svelte';
  import { appStore } from '../lib/stores/app-state.svelte';
  import { deviceProfile } from './device-profile.svelte';
</script>

<div class="mob-shell" class:debug-shell={appStore.debugMode} data-size={deviceProfile.sizeClass} data-os={deviceProfile.osPlatform}>
  <MobileHeader />
  {#if appStore.debugMode}
    <div class="mob-debug-strip">
      <span><strong>DEBUG LAB</strong></span>
      <div class="strip-btns">
        <button type="button" onclick={() => (appStore.activeTab = 'debug')}>Open Lab</button>
        <button type="button" class="exit" onclick={() => appStore.triggerDebugModeReload(false)}>Exit</button>
      </div>
    </div>
  {/if}

  <main class="mob-scroll">
    <div class="mob-content" class:tablet-constrain={deviceProfile.sizeClass === 'tablet'}>
      {#if !appStore.vaultStatus.unlocked && (appStore.activeTab === 'accounts' || appStore.activeTab === 'extensions')}
        <MobileVaultUnlock />
      {:else if appStore.activeTab === 'accounts' || appStore.activeTab === 'extensions'}
        <MobileAccountsView />
      {:else if appStore.activeTab === 'signin'}
        <SignInHubView />
      {:else if appStore.activeTab === 'tools'}
        <ToolsStudioView />
      {:else if appStore.activeTab === 'remote'}
        <MobileSyncView />
      {:else if appStore.activeTab === 'servers'}
        <ServersExplorerView />
      {:else if appStore.activeTab === 'proxies'}
        <ProxyPoolView />
      {:else if appStore.activeTab === 'settings'}
        <MobileSettingsView />
      {:else if appStore.activeTab === 'debug' && appStore.debugMode}
        <DebugLabView />
      {:else}
        <LiveConsoleView />
      {/if}
    </div>
  </main>

  {#if !deviceProfile.keyboardOpen}
    <MobileTabBar />
  {/if}
</div>

<style>
  .mob-shell {
    position: fixed;
    inset: 0;
    z-index: 1;
    width: 100%;
    height: 100%;
    height: 100dvh;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    background: var(--shell-bg);
    backdrop-filter: var(--blur-shell);
    -webkit-backdrop-filter: var(--blur-shell);
  }

  .mob-shell.debug-shell {
    box-shadow: inset 0 0 0 2px rgba(255, 159, 10, 0.55);
  }

  .mob-debug-strip {
    flex-shrink: 0;
    padding: 5px 12px;
    background: rgba(255, 159, 10, 0.22);
    border-bottom: 1px solid rgba(255, 159, 10, 0.45);
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 11px;
    color: #ffd166;
  }

  .strip-btns { display: flex; gap: 6px; }
  .strip-btns button {
    height: 24px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 159, 10, 0.5);
    background: rgba(255, 159, 10, 0.16);
    color: #ffd166;
    font-size: 11px;
    font-weight: 700;
  }
  .strip-btns button.exit { border-color: rgba(255, 69, 58, 0.5); color: var(--sam-red); }

  .mob-scroll {
    flex: 1 1 0;
    min-height: 0;
    min-width: 0;
    width: 100%;
    overflow-y: auto;
    overflow-x: hidden;
    -webkit-overflow-scrolling: touch;
    overscroll-behavior-y: contain;
    touch-action: pan-y;
  }

  .mob-content {
    width: 100%;
    min-height: 100%;
    padding-left: env(safe-area-inset-left, 0px);
    padding-right: env(safe-area-inset-right, 0px);
    padding-bottom: calc(92px + env(safe-area-inset-bottom, 0px));
  }

  .mob-shell[data-os='android'] .mob-content {
    padding-bottom: 18px;
  }

  .mob-content.tablet-constrain {
    max-width: 900px;
    margin: 0 auto;
  }

  /* Guarantee shared workspaces inside MobileAppShell never trap vertical scroll or overflow horizontally. */
  .mob-content :global(> section),
  .mob-content :global(> div) {
    height: auto !important;
    min-height: 0;
    overflow: visible !important;
    max-width: 100%;
  }

  /* Android-specific polish: comfortable 48dp touch targets & gesture-nav breathing room without altering iOS. */
  .mob-shell[data-os='android'] .mob-content {
    padding-bottom: 12px;
  }

  .mob-shell[data-os='android'] :global(button:not(.tab):not(.mini):not(.region-chip):not(.sync-chip)) {
    min-height: 44px;
  }

  .mob-shell[data-os='android'] :global(input:not([type='checkbox'])),
  .mob-shell[data-os='android'] :global(select) {
    min-height: 44px;
  }
</style>
