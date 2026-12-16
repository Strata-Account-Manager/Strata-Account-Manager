<!--
  Root responsive application shell for Strata Account Manager (SAM).
  @version 1.0.14
  Changelog:
  - 1.0.14 (2026-12-16): Mount Desktop-only ExtensionsHubView workspace and global three-tier ExtensionErrorModal (closing cleanly on Escape).
  - 1.0.13 (2026-12-16): Align responsive stage breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.12 (2026-12-15): Adopt full-width Strata Liquid Glass desktop shell with TopBar Hotbar (removing legacy sidebar), mount SponsorModal and UpdateAvailableModal globally.
  - 1.0.11 (2026-12-15): Render cross-OS fullscreen reload overlay during Debug Lab mode transitions and remove duplicated mobile media CSS block.
  - 1.0.10 (2026-12-15): Mount ConfirmActionModal, hydrate persisted theme preset on startup, add amber Debug Lab top ribbon, and route opt-in DebugLabView workspace.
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
  import CommandPalette from './lib/components/CommandPalette.svelte';
  import ToastStack from './lib/components/ToastStack.svelte';
  import VietnamWarningModal from './lib/modals/VietnamWarningModal.svelte';
  import ToolWarningModal from './lib/modals/ToolWarningModal.svelte';
  import ToolExecutionModal from './lib/modals/ToolExecutionModal.svelte';
  import InteractiveChallengeModal from './lib/modals/InteractiveChallengeModal.svelte';
  import ConfirmActionModal from './lib/modals/ConfirmActionModal.svelte';
  import SponsorModal from './lib/modals/SponsorModal.svelte';
  import UpdateAvailableModal from './lib/modals/UpdateAvailableModal.svelte';
  import ExtensionErrorModal from './lib/modals/ExtensionErrorModal.svelte';
  import VaultUnlockView from './views/accounts/VaultUnlockView.svelte';
  import AccountsDeckView from './views/accounts/AccountsDeckView.svelte';
  import SignInHubView from './views/auth/SignInHubView.svelte';
  import ServersExplorerView from './views/servers/ServersExplorerView.svelte';
  import ToolsStudioView from './views/tools/ToolsStudioView.svelte';
  import ExtensionsHubView from './views/extensions/ExtensionsHubView.svelte';
  import ProxyPoolView from './views/proxies/ProxyPoolView.svelte';
  import RemoteHubView from './views/settings/RemoteHubView.svelte';
  import SettingsView from './views/settings/SettingsView.svelte';
  import LiveConsoleView from './views/console/LiveConsoleView.svelte';
  import DebugLabView from './views/debug/DebugLabView.svelte';
  import { appStore } from './lib/stores/app-state.svelte';
  import { applyThemePreset, loadSavedThemePreset } from './lib/theme/theme-engine';
  import { attachGlobalFormDraftPersistence } from './lib/utils/form-draft-persistence';
  import MobileAppShell from './mobile/MobileAppShell.svelte';
  import { deviceProfile } from './mobile/device-profile.svelte';

  function handleKeydown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === 'k') {
      event.preventDefault();
      appStore.commandPaletteOpen = !appStore.commandPaletteOpen;
    } else if (event.key === 'Escape') {
      appStore.commandPaletteOpen = false;
      appStore.sponsorModalOpen = false;
      appStore.closeExtensionErrorModal();
    }
  }

  onMount(() => {
    applyThemePreset(loadSavedThemePreset());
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
  <div class="app-frame" class:debug-frame={appStore.debugMode} data-desktop-os={deviceProfile.desktopOs}>
    {#if appStore.debugMode}
      <div class="debug-ribbon">
        <span><strong>DEBUG LAB MODE</strong> — Diagnostic controls unlocked</span>
        <div class="ribbon-btns">
          <button type="button" onclick={() => (appStore.activeTab = 'debug')}>Open Debug Lab</button>
          <button type="button" class="exit" onclick={() => appStore.triggerDebugModeReload(false)}>Exit</button>
        </div>
      </div>
    {/if}
    <TopBar />

    <div class="workspace-body">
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
        {:else if appStore.activeTab === 'extensions'}
          <ExtensionsHubView />
        {:else if appStore.activeTab === 'proxies'}
          <ProxyPoolView />
        {:else if appStore.activeTab === 'remote'}
          <RemoteHubView />
        {:else if appStore.activeTab === 'settings'}
          <SettingsView />
        {:else if appStore.activeTab === 'debug' && appStore.debugMode}
          <DebugLabView />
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
<ConfirmActionModal />
<SponsorModal />
<UpdateAvailableModal />
<ExtensionErrorModal />
<ToastStack />

{#if appStore.reloadingMessage}
  <div class="reload-overlay" role="status" aria-live="polite">
    <div class="reload-card">
      <div class="reload-spinner" aria-hidden="true"></div>
      <strong>{appStore.reloadingMessage}</strong>
      <span>Applying runtime mode cleanly across session…</span>
    </div>
  </div>
{/if}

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
    background: var(--shell-bg);
    backdrop-filter: var(--blur-shell);
    -webkit-backdrop-filter: var(--blur-shell);
  }

  .app-frame.debug-frame {
    box-shadow: inset 0 0 0 2px rgba(255, 159, 10, 0.55);
  }

  .debug-ribbon {
    flex-shrink: 0;
    background: linear-gradient(90deg, rgba(255, 159, 10, 0.25), rgba(56, 189, 248, 0.2));
    border-bottom: 1px solid rgba(255, 159, 10, 0.5);
    padding: 5px 16px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    font-size: 11.5px;
    color: #ffd166;
  }

  .ribbon-btns {
    display: flex;
    gap: 6px;
  }

  .ribbon-btns button {
    height: 24px;
    padding: 0 10px;
    border-radius: 999px;
    border: 1px solid rgba(255, 159, 10, 0.5);
    background: rgba(255, 159, 10, 0.16);
    color: #ffd166;
    font-size: 11px;
    font-weight: 700;
    cursor: pointer;
  }

  .ribbon-btns button.exit {
    border-color: rgba(255, 69, 58, 0.5);
    color: var(--sam-red);
    background: rgba(255, 69, 58, 0.14);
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

  @media (max-width: 860px) {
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

  .reload-overlay {
    position: fixed;
    inset: 0;
    z-index: 200;
    background: rgba(5, 6, 8, 0.86);
    backdrop-filter: blur(12px);
    -webkit-backdrop-filter: blur(12px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 20px;
  }

  .reload-card {
    background: var(--sam-surface-elevated, var(--sam-surface));
    border: 1.5px solid rgba(255, 159, 10, 0.55);
    border-radius: 18px;
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    text-align: center;
    max-width: 360px;
    width: 100%;
  }

  .reload-card strong { font-size: 14px; color: var(--sam-ink); }
  .reload-card span { font-size: 12px; color: var(--sam-muted); }

  .reload-spinner {
    width: 28px;
    height: 28px;
    border-radius: 50%;
    border: 3px solid rgba(255, 159, 10, 0.25);
    border-top-color: #ff9f0a;
    animation: sam-spin 0.7s linear infinite;
  }

  @keyframes sam-spin {
    to { transform: rotate(360deg); }
  }
</style>
