<!--
  Root responsive application shell for Strata Account Manager (SAM).
  @version 1.0.9
  Changelog:
  - 1.0.9 (2026-12-14): Attach cross-OS automatic form draft persistence (`attachGlobalFormDraftPersistence`) so user inputs persist across sessions on Windows, macOS, Linux, Android, and iOS.
  - 1.0.8 (2026-12-14): Attach real-time Multi-Device Sync event listeners on mount and expose desktop OS attribute on `.app-frame`.
  - 1.0.7 (2026-12-14): Route iOS, Android, and compact screens into dedicated adaptive `MobileAppShell` while preserving the Desktop shell for Windows, macOS, and Linux.
  - 1.0.6 (2026-12-14): Fix iOS WKWebView touch scrolling with `100dvh`, single-layer `.stage` momentum scroll, and strict mobile horizontal clamping.
  - 1.0.5 (2026-12-14): Enable mobile bottom-dock responsive workspace layout below 820px for Android & iOS screens.
  - 1.0.4 (2026-12-14): Mount root ToolExecutionModal popup dialog across all workspaces.
  - 1.0.3 (2026-12-13): Wire dedicated SignInHubView workspace tab into App.svelte.
  - 1.0.2 (2026-12-13): Wire full Dark Minimalist multi-workspace shell, Ctrl+K Command Palette, VietnamWarningModal, ToolWarningModal, and all 7 views.
  - 1.0.0 (2026-12-13): Initial dark minimalist bootstrap view for SAM.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import TopBar from './lib/components/TopBar.svelte';
  import SidebarNav from './lib/components/SidebarNav.svelte';
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import ToastStack from './lib/components/ToastStack.svelte';
  import VietnamWarningModal from './lib/modals/VietnamWarningModal.svelte';
  import ToolWarningModal from './lib/modals/ToolWarningModal.svelte';
  import ToolExecutionModal from './lib/modals/ToolExecutionModal.svelte';
  import InteractiveChallengeModal from './lib/modals/InteractiveChallengeModal.svelte';
  import VaultUnlockView from './views/accounts/VaultUnlockView.svelte';
  import AccountsDeckView from './views/accounts/AccountsDeckView.svelte';
  import SignInHubView from './views/auth/SignInHubView.svelte';
  import ServersExplorerView from './views/servers/ServersExplorerView.svelte';
  import ToolsStudioView from './views/tools/ToolsStudioView.svelte';
  import ProxyPoolView from './views/proxies/ProxyPoolView.svelte';
  import RemoteHubView from './views/settings/RemoteHubView.svelte';
  import SettingsView from './views/settings/SettingsView.svelte';
  import LiveConsoleView from './views/console/LiveConsoleView.svelte';
  import { appStore } from './lib/stores/app-state.svelte';
  import { attachGlobalFormDraftPersistence } from './lib/utils/form-draft-persistence';
  import MobileAppShell from './mobile/MobileAppShell.svelte';
  import { deviceProfile } from './mobile/device-profile.svelte';

  function handleKeydown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      appStore.commandPaletteOpen = !appStore.commandPaletteOpen;
    } else if (event.key === 'Escape') {
      appStore.commandPaletteOpen = false;
    }
  }

  onMount(() => {
    deviceProfile.attach();
    const detachDrafts = attachGlobalFormDraftPersistence(() => appStore.activeTab);
    void appStore.attachSyncEvents();
    void appStore.hydrateAll();
    return () => {
      detachDrafts();
    };
  });
</script>

<svelte:window onkeydown={handleKeydown} />

{#if deviceProfile.isMobileShell}
  <MobileAppShell />
{:else}
  <div class="app-frame" data-desktop-os={deviceProfile.desktopOs}>
    <TopBar />

    <div class="workspace-body">
      <SidebarNav />
      <main class="stage">
        {#if !appStore.vaultStatus.unlocked && appStore.activeTab === 'accounts'}
          <VaultUnlockView />
        {:else if appStore.activeTab === 'accounts'}
          <AccountsDeckView />
        {:else if appStore.activeTab === 'signin'}
          <SignInHubView />
        {:else if appStore.activeTab === 'servers'}
          <ServersExplorerView />
        {:else if appStore.activeTab === 'tools'}
          <ToolsStudioView />
        {:else if appStore.activeTab === 'proxies'}
          <ProxyPoolView />
        {:else if appStore.activeTab === 'remote'}
          <RemoteHubView />
        {:else if appStore.activeTab === 'settings'}
          <SettingsView />
        {:else}
          <LiveConsoleView />
        {/if}
      </main>
    </div>
  </div>
{/if}

<CommandPalette />
<ToolExecutionModal />
<VietnamWarningModal />
<ToolWarningModal />
<InteractiveChallengeModal />
<ToastStack />

<style>
  .app-frame {
    position: relative;
    z-index: 1;
    height: 100%;
    height: 100dvh;
    width: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .workspace-body {
    flex: 1 1 0;
    min-height: 0;
    min-width: 0;
    display: flex;
    overflow: hidden;
  }

  .stage {
    flex: 1 1 0;
    min-width: 0;
    min-height: 0;
    overflow: hidden;
  }

  @media (max-width: 820px) {
    .workspace-body {
      flex-direction: column-reverse;
    }

    .stage {
      overflow-y: auto;
      overflow-x: hidden;
      -webkit-overflow-scrolling: touch;
      overscroll-behavior-y: contain;
      touch-action: pan-y;
    }

    .stage :global(> section),
    .stage :global(> div) {
      height: auto !important;
      min-height: 100%;
      overflow: visible !important;
      max-width: 100%;
    }
  }
</style>
