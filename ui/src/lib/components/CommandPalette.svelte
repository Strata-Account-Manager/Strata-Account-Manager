<!--
  Keyboard-driven Ctrl+K Command Palette for instant workspace and tool navigation.
  @version 1.0.6
  Changelog:
  - 1.0.6 (2026-12-16): Add Desktop-only Browser Extensions Hub entry to Command Palette (strictly omitted on Mobile).
  - 1.0.5 (2026-12-15): Upgrade CommandPalette to Strata Liquid Glass and add quick commands for Theme Switching, Check for Updates, and Sponsor modal.
  - 1.0.4 (2026-12-15): Update tool count to 26, mention Email OTP & Passkey on Sign In & Import, and clamp palette height/margins for small screens.
  - 1.0.3 (2026-12-15): Surface SAM Debug Lab navigation & reload-exit entries in Command Palette exclusively when Debug Mode is active.
  - 1.0.2 (2026-12-14): Update Tools Studio description to reflect all 25 built-in account tools.
  - 1.0.1 (2026-12-14): Add Sign In & Import tab and open ToolExecutionModal directly when picking a tool.
  - 1.0.0 (2026-12-13): Initial CommandPalette overlay.
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { appStore, type WorkspaceTab } from '../stores/app-state.svelte';
  import { THEME_PRESETS } from '../theme/theme-engine';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  let query = $state('');

  interface PaletteEntry {
    id: string;
    label: string;
    detail: string;
    run: () => void;
  }

  const baseEntries: PaletteEntry[] = [
    { id: 'nav-accounts', label: EN.nav.accounts, detail: 'Vault, real avatars, status rims & Quick Launch Dock', run: () => go('accounts') },
    { id: 'nav-signin', label: EN.nav.signin, detail: 'Password, Email OTP, Passkey, Quick Login, Cookie, Browser, Migration', run: () => go('signin') },
    { id: 'nav-servers', label: EN.nav.servers, detail: 'Top 20 Playing, 1-Field VIP/Invite Link Join, Servers & Outfits', run: () => go('servers') },
    { id: 'nav-tools', label: EN.nav.tools, detail: 'Open 26 Account Tools & Batch Runner', run: () => go('tools') },
    { id: 'nav-proxies', label: EN.nav.proxies, detail: 'Manage Proxy Pool & 6 routing algorithms', run: () => go('proxies') },
    { id: 'nav-remote', label: EN.nav.remote, detail: 'Multi-Device E2E Sync, Mobile QR Pairing & Loopback API', run: () => go('remote') },
    { id: 'nav-settings', label: EN.nav.settings, detail: 'Channels, FastFlags, Themes, Updates & Legal Notice', run: () => go('settings') },
    { id: 'nav-console', label: EN.nav.console, detail: 'Inspect live redacted audit logs', run: () => go('console') },
    {
      id: 'act-check-updates',
      label: 'Check for Updates',
      detail: 'Query GitHub Releases for a newer SAM version',
      run: () => {
        close();
        void appStore.checkForUpdatesSilently(true).then((notice) => {
          if (notice && !notice.update_available) {
            appStore.pushToast('success', `You are running the latest version (v${notice.current_version}).`);
          }
        });
      },
    },
    {
      id: 'act-sponsor',
      label: '♡ Sponsor Strata Account Manager',
      detail: 'Support open-source GPLv3 development',
      run: () => {
        close();
        appStore.sponsorModalOpen = true;
      },
    },
    ...THEME_PRESETS.map((p) => ({
      id: `theme-${p.id}`,
      label: `Theme: ${p.label}`,
      detail: p.subtitle,
      run: () => {
        appStore.setThemePreset(p.id);
        close();
      },
    })),
  ];

  let filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const toolEntries: PaletteEntry[] = appStore.toolsCatalog.map((t) => ({
      id: `tool-${t.id}`,
      label: `Tool: ${t.name}`,
      detail: t.description,
      run: () => {
        appStore.activeTab = 'tools';
        appStore.openToolModal(t, false);
        close();
      },
    }));
    const debugEntries: PaletteEntry[] = appStore.debugMode
      ? [
          { id: 'nav-debug', label: 'SAM Debug Lab', detail: 'Open Live <-> Die Simulator, Unpair Lab & Diagnostics', run: () => go('debug') },
          { id: 'act-debug-exit', label: 'Exit Debug Mode & Reload', detail: 'Return SAM to standard user mode', run: () => { close(); void appStore.triggerDebugModeReload(false); } },
        ]
      : [];
    const desktopOnlyEntries: PaletteEntry[] =
      !deviceProfile.isMobileShell && !deviceProfile.isNativeMobile
        ? [
            {
              id: 'nav-extensions',
              label: EN.nav.extensions,
              detail: 'Import .crx/.zip/folders/links, manage icons, Enable/Disable, Chrome 137+ & storage sync',
              run: () => go('extensions'),
            },
          ]
        : [];
    const all = [...debugEntries, ...desktopOnlyEntries, ...baseEntries, ...toolEntries];
    if (!q) return all.slice(0, 12);
    return all
      .filter((e) => e.label.toLowerCase().includes(q) || e.detail.toLowerCase().includes(q))
      .slice(0, 12);
  });

  function go(tab: WorkspaceTab) {
    appStore.activeTab = tab;
    close();
  }

  function close() {
    query = '';
    appStore.commandPaletteOpen = false;
  }
</script>

{#if appStore.commandPaletteOpen}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={close}>
    <div class="palette glass-modal" onclick={(e) => e.stopPropagation()}>
      <input
        class="palette-input"
        type="text"
        bind:value={query}
        placeholder="Type a workspace or tool name…"
      />
      <div class="results">
        {#each filtered as entry}
          <button type="button" class="row" onclick={entry.run}>
            <span class="row-title">{entry.label}</span>
            <span class="row-detail">{entry.detail}</span>
          </button>
        {/each}
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(5, 6, 8, 0.72);
    backdrop-filter: blur(8px);
    display: flex;
    justify-content: center;
    align-items: flex-start;
    padding: 10vh 12px 16px;
    z-index: 60;
  }

  .palette {
    width: 100%;
    max-width: 560px;
    max-height: min(80dvh, calc(100dvh - 32px));
    display: flex;
    flex-direction: column;
    background: var(--sam-surface-elevated);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-md);
    overflow: hidden;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.55);
  }

  .palette-input {
    width: 100%;
    flex-shrink: 0;
    padding: 16px 18px;
    background: transparent;
    border: none;
    border-bottom: 1px solid var(--sam-border);
    color: var(--sam-ink);
    font-size: 14px;
    outline: none;
  }

  .results {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .row {
    width: 100%;
    text-align: left;
    padding: 10px 12px;
    border: none;
    border-radius: var(--sam-radius-sm);
    background: transparent;
    color: var(--sam-ink);
    cursor: pointer;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }

  .row:hover {
    background: rgba(127, 178, 255, 0.14);
  }

  .row-title {
    font-size: 13px;
    font-weight: 600;
  }

  .row-detail {
    font-size: 12px;
    color: var(--sam-muted);
  }
</style>
