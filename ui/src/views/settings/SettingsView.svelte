<!--
  System Startup (Start with Windows), Client Channels, FastFlags, Error 773 Fix, Log Watcher, and Theme Studio view.
  @version 1.0.15
  Changelog:
  - 1.0.15 (2026-12-16): Mount Desktop PlatformLaunchCard (Windows Registry handler/mode/auto-773-Fix, macOS APFS CoW slots, Linux Sober profiles, and configurable batch join delay).
  - 1.0.14 (2026-12-16): Restrict ExtensionsManagerCard strictly to Desktop shell (!isNativeMobile && !isMobileShell).
  - 1.0.13 (2026-12-16): Mount full ExtensionsManagerCard on desktop Settings, add official Discord Community quick link inside About & Legal card, and unify mobile breakpoint to 860px.
  - 1.0.12 (2026-12-15): Remove unused `.disclaimer` CSS selector after consolidating legal copy into the About card.
  - 1.0.11 (2026-12-15): Sync 3 Strata Liquid Glass themes with appStore, add Software Updates section (startup notice toggle + manual Check), and add About · Legal & Third-Party Media Copyright Notice card.
  - 1.0.10 (2026-12-15): Add Use System VPN / Proxy toggle (network.respect_system_proxy) with immediate exit-region re-check.
  - 1.0.9 (2026-12-15): Add RAM-style >20d Auto Cookie Refresh toggle with VPN-Jump Guard and external-session sign-out notice.
  - 1.0.8 (2026-12-15): Keep normal Settings clean by showing Debug Lab exit button only while Debug Mode is active (activated via !debugmode activemode or --debug-mode).
  - 1.0.7 (2026-12-15): Hydrate saved Theme Preset on mount, add confirmation modal before Clean Banned Accounts, and add opt-in Debug Lab Mode toggle.
  - 1.0.6 (2026-12-14): Adapt System Integration card cleanly per Desktop OS (Windows Registry & 773-Fix on Windows, native client channels & FLog Watcher on macOS and Linux/Sober).
  - 1.0.5 (2026-12-14): Clamp Settings grid cards and padding below 820px so SettingsView scrolls cleanly with zero horizontal clipping on iOS/Android.
  - 1.0.4 (2026-12-14): Mount compact DeviceSyncPanel in SettingsView for direct Auto-Sync toggle, directional sync mode selection, and unpair controls.
  - 1.0.3 (2026-12-14): Add AccountTransferCard (6-format .tsv/.docx/.json and .zip/.tar.gz/.zstd export & import) to SettingsView.
  - 1.0.2 (2026-12-14): Persist Log Watcher toggles via ConfigRegistry and add Ban Cleanup and Extensions Folder Sync controls.
  - 1.0.1 (2026-12-13): Add Start with Windows (HKCU Run) toggle, Start Minimized option, Log Watcher config switches, and Extensions folder sync.
  - 1.0.0 (2026-12-13): Initial SettingsView exposing channel discovery, FastFlags, 773-Fix, and ThemeEngine presets + INI import.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { THEME_PRESETS, importLegacyThemeIni } from '../../lib/theme/theme-engine';
  import AccountTransferCard from './AccountTransferCard.svelte';
  import DeviceSyncPanel from './DeviceSyncPanel.svelte';
  import PlatformLaunchCard from './PlatformLaunchCard.svelte';
  import ExtensionsManagerCard from '../../lib/components/ExtensionsManagerCard.svelte';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  const DISCORD_URL = 'https://discord.com/invite/nhgSPAjbrb';

  const isWindows = $derived(deviceProfile.desktopOs === 'windows');
  const systemCardTitle = $derived(
    deviceProfile.desktopOs === 'macos'
      ? 'macOS Integration & Log Watcher'
      : deviceProfile.desktopOs === 'linux'
        ? 'Linux / Sober & Log Watcher'
        : 'Windows Startup & Log Watcher',
  );

  let fpsCap = $state(240);
  let settingsDir = $state('');
  let legacyIni = $state('');
  let startMinimized = $state(false);
  let closeBetaHomeMenu = $state(true);
  let exitIfNoConnection = $state(true);
  let autoCookieRefresh = $state(true);
  let respectSystemProxy = $state(true);
  let updateChecksEnabled = $state(true);

  onMount(async () => {
    await appStore.refreshConfig();
    const beta = appStore.configEntries.find((c) => c.key === 'launch.close_beta_home_menu');
    const disc = appStore.configEntries.find((c) => c.key === 'launch.exit_if_no_connection');
    const refCfg = appStore.configEntries.find((c) => c.key === 'maintenance.cookie_refresh_enabled');
    const sysPrx = appStore.configEntries.find((c) => c.key === 'network.respect_system_proxy');
    const updCfg = appStore.configEntries.find((c) => c.key === 'updates.check_enabled');
    if (typeof beta?.value === 'boolean') closeBetaHomeMenu = beta.value;
    if (typeof disc?.value === 'boolean') exitIfNoConnection = disc.value;
    if (typeof refCfg?.value === 'boolean') autoCookieRefresh = refCfg.value;
    if (typeof sysPrx?.value === 'boolean') respectSystemProxy = sysPrx.value;
    if (typeof updCfg?.value === 'boolean') updateChecksEnabled = updCfg.value;
  });

  async function checkUpdatesManual() {
    const notice = await appStore.checkForUpdatesSilently(true);
    if (!notice) {
      appStore.pushToast('warn', 'Could not reach GitHub Releases right now.');
    } else if (!notice.update_available) {
      appStore.pushToast('success', `You are running the latest version (v${notice.current_version}).`);
    }
  }

  async function saveBoolConfig(key: string, value: boolean, label: string) {
    const res = await samApi.systemSetConfigValue(key, value);
    if (res.ok) {
      appStore.pushToast('success', `${label}: ${value ? 'Enabled' : 'Disabled'}.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? `Failed saving ${key}.`);
    }
  }

  async function cleanBannedAccounts() {
    const bannedIds = appStore.accounts
      .filter((a) => a.status === 'banned_permanent' || a.status === 'banned_temporary')
      .map((a) => a.account_id);
    if (bannedIds.length === 0) {
      appStore.pushToast('info', 'No banned accounts found in vault.');
      return;
    }
    const ok = await appStore.requestConfirm({
      title: `Remove ${bannedIds.length} Banned Account(s)?`,
      message: 'This permanently deletes all temporarily or permanently banned accounts from your vault.',
      confirmLabel: 'Remove Banned',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.vaultDeleteAccounts(bannedIds);
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Removed ${res.data ?? 0} banned account(s) from vault.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Ban cleanup failed.');
    }
  }

  async function openExternal(url: string) {
    const res = await samApi.systemOpenExternalUrl(url);
    if (!res.ok || res.data === false) {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  async function toggleAutostart() {
    const next = !appStore.autostartEnabled;
    const res = await samApi.systemSetAutostart(next, startMinimized);
    if (res.ok && res.data !== null) {
      appStore.autostartEnabled = res.data;
      appStore.pushToast(
        'success',
        res.data ? 'Start with Windows enabled (HKCU Run).' : 'Start with Windows disabled.',
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating Windows startup setting.');
    }
  }

  async function toggle773() {
    const next = !appStore.cookies773Locked;
    const res = await samApi.launcherSetCookies773Lock(next);
    if (res.ok && res.data !== null) {
      appStore.cookies773Locked = res.data;
      appStore.pushToast('info', res.data ? 'RobloxCookies.dat locked (Error 773 Fix active).' : 'RobloxCookies.dat unlocked.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating 773-Fix lock.');
    }
  }

  async function applyFastFlags() {
    const dir = settingsDir.trim() || appStore.clientChannels.find((c) => c.client_settings_dir)?.client_settings_dir || '';
    if (!dir) {
      appStore.pushToast('warn', 'Provide a ClientSettings directory path first.');
      return;
    }
    const res = await samApi.launcherPatchFastFlags(dir, fpsCap, {});
    if (res.ok) {
      appStore.pushToast('success', `Atomically patched FastFlags (${fpsCap} FPS).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'FastFlags patch failed.');
    }
  }
</script>

<section class="view">
  <h1>{EN.settings.title}</h1>

  <DeviceSyncPanel compact={true} />

  <div class="grid">
    {#if !deviceProfile.isNativeMobile && !deviceProfile.isMobileShell}
      <PlatformLaunchCard />
    {/if}

    <AccountTransferCard />

    <article class="card">
      <h2>{systemCardTitle}</h2>
      {#if isWindows}
        <label class="toggle-row">
          <input type="checkbox" checked={appStore.autostartEnabled} onchange={toggleAutostart} />
          <span><strong>Start with Windows</strong> (runs automatically on Windows login)</span>
        </label>
        <label class="toggle-row">
          <input type="checkbox" bind:checked={startMinimized} />
          <span>Pass <code>--minimized</code> when starting with Windows</span>
        </label>
        <div class="divider"></div>
        <label class="toggle-row">
          <input type="checkbox" checked={appStore.cookies773Locked} onchange={toggle773} />
          <span>{EN.settings.cookies773Label}</span>
        </label>
      {:else}
        <p class="empty">
          Running native {deviceProfile.desktopOs === 'macos' ? 'macOS' : 'Linux (Sober / Flatpak)'} desktop runtime.
          Configure login startup via your OS login items.
        </p>
      {/if}
      <label class="toggle-row">
        <input
          type="checkbox"
          bind:checked={closeBetaHomeMenu}
          onchange={() => saveBoolConfig('launch.close_beta_home_menu', closeBetaHomeMenu, 'Auto-close Beta Home Menu')}
        />
        <span>Auto-close Roblox Beta Home Menu (FLog Watcher)</span>
      </label>
      <label class="toggle-row">
        <input
          type="checkbox"
          bind:checked={exitIfNoConnection}
          onchange={() => saveBoolConfig('launch.exit_if_no_connection', exitIfNoConnection, 'Auto-close Disconnected Clients')}
        />
        <span>Close disconnected / hanging clients automatically</span>
      </label>
      <label class="toggle-row">
        <input
          type="checkbox"
          bind:checked={autoCookieRefresh}
          onchange={() => saveBoolConfig('maintenance.cookie_refresh_enabled', autoCookieRefresh, 'Auto Cookie Refresh (>20d)')}
        />
        <span>Auto Cookie Refresh (&gt;20d idle, 7d cooldown, VPN-Jump Safe)</span>
      </label>
      <label class="toggle-row">
        <input
          type="checkbox"
          bind:checked={respectSystemProxy}
          onchange={async () => {
            await saveBoolConfig('network.respect_system_proxy', respectSystemProxy, 'Use System VPN / Proxy');
            void appStore.refreshRegionStatus(true);
          }}
        />
        <span>Use System VPN / Proxy on Direct connections (read-only — never edits OS proxy)</span>
      </label>
      <p class="muted">
        Fresh &lt;20d sessions receive zero background pings. Note: rotating an aging cookie signs out other external browser/app sessions (use per-account "Exclude from Auto Refresh" in Edit to keep an account signed in externally).
      </p>
      <div class="divider"></div>
      <div class="preset-row">
        <button type="button" class="btn ghost" onclick={cleanBannedAccounts}>Clean Banned Accounts</button>
      </div>
    </article>

    {#if !deviceProfile.isNativeMobile && !deviceProfile.isMobileShell}
      <article class="card">
        <ExtensionsManagerCard />
      </article>
    {/if}

    <article class="card">
      <h2>{EN.settings.channelsHeading}</h2>
      {#if appStore.clientChannels.length === 0}
        <p class="muted">No local Roblox, Bloxstrap, Fishstrap, or Sober binaries detected yet.</p>
      {:else}
        {#each appStore.clientChannels as ch}
          <div class="ch-row">
            <div>
              <strong>{ch.display_name}</strong>
              <span class="sub">{ch.executable_path}</span>
            </div>
            <span class="pill" class:ok={ch.available}>{ch.available ? 'Installed' : 'Missing'}</span>
          </div>
        {/each}
      {/if}
      <div class="divider"></div>
      <p class="muted">Portable Data Folder: <code>{appStore.runtimeSummary?.data_dir ?? 'SAMData'}</code></p>
      {#if appStore.debugMode}
        <div class="divider"></div>
        <button
          type="button"
          class="btn ghost"
          onclick={() => appStore.triggerDebugModeReload(false)}
        >
          Exit Debug Lab Mode &amp; Reload
        </button>
      {/if}
    </article>

    <article class="card">
      <h2>{EN.settings.fastFlagsHeading}</h2>
      <input class="input" type="text" bind:value={settingsDir} placeholder="ClientSettings directory (auto-detected if blank)" />
      <div class="fps-row">
        <label for="fps-input">Target FPS (`DFIntTaskSchedulerTargetFps`)</label>
        <input id="fps-input" class="input small" type="number" bind:value={fpsCap} min="15" max="999" />
      </div>
      <button type="button" class="btn primary" onclick={applyFastFlags}>Apply Atomic FastFlags Merge</button>
    </article>

    <article class="card">
      <h2>{EN.settings.themeHeading}</h2>
      <div class="preset-row">
        {#each THEME_PRESETS as preset (preset.id)}
          <button
            type="button"
            class="preset-btn"
            class:active={appStore.themePreset === preset.id}
            onclick={() => appStore.setThemePreset(preset.id)}
          >
            {preset.label}
          </button>
        {/each}
      </div>
      <textarea
        class="area"
        rows="3"
        bind:value={legacyIni}
        placeholder="Optional: paste RAMTheme.ini contents to import custom colors…"
      ></textarea>
      <button
        type="button"
        class="btn ghost"
        onclick={() => {
          const count = importLegacyThemeIni(legacyIni);
          appStore.pushToast('info', `Applied ${count} color variable(s) from INI.`);
        }}
      >
        Import Legacy Theme INI
      </button>
    </article>

    <article class="card">
      <h2>Software Updates (GitHub Releases)</h2>
      <label class="toggle-row">
        <input
          type="checkbox"
          bind:checked={updateChecksEnabled}
          onchange={() => saveBoolConfig('updates.check_enabled', updateChecksEnabled, 'Startup Update Notice')}
        />
        <span>Notify once per new GitHub Release (never modifies binaries automatically)</span>
      </label>
      <p class="muted">
        Installed version: <code>v{appStore.runtimeSummary?.version ?? '0.1.0'}</code>.
        {#if appStore.updateNotice?.update_available}
          Latest release: <code>v{appStore.updateNotice.latest_version}</code>.
        {/if}
      </p>
      <div class="preset-row">
        <button type="button" class="btn primary" disabled={appStore.updateChecking} onclick={checkUpdatesManual}>
          {appStore.updateChecking ? 'Checking…' : 'Check for Updates'}
        </button>
        <button type="button" class="btn ghost" onclick={() => (appStore.sponsorModalOpen = true)}>
          ♡ Sponsor SAM
        </button>
      </div>
    </article>

    <article class="card">
      <h2>About, Legal &amp; Third-Party Media Notice</h2>
      <p class="muted">{EN.brand.disclaimer}</p>
      <p class="muted">{EN.brand.mediaCopyrightNotice}</p>
      <p class="muted">License: <code>GNU GPLv3</code> · Open-source portable runtime.</p>
      <div class="preset-row">
        <button type="button" class="btn ghost" onclick={() => void openExternal(DISCORD_URL)}>
          Discord Community
        </button>
      </div>
    </article>
  </div>
</section>

<style>
  .view { height: 100%; padding: 22px 26px; display: flex; flex-direction: column; gap: 16px; overflow-y: auto; }
  h1 { margin: 0; font-size: 20px; }
  .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 320px), 1fr)); gap: 16px; }
  .card { background: var(--sam-surface); border: 1px solid var(--sam-border); border-radius: var(--sam-radius-md); padding: 20px; display: flex; flex-direction: column; gap: 12px; }
  .card h2 { margin: 0; font-size: 15px; }
  .muted { margin: 0; color: var(--sam-muted); font-size: 12.5px; }
  .ch-row { display: flex; justify-content: space-between; align-items: center; gap: 8px; padding: 8px 10px; border-radius: 10px; background: rgba(255, 255, 255, 0.03); }
  .sub { display: block; font-size: 11px; color: var(--sam-dim); word-break: break-all; }
  .pill { font-size: 11px; padding: 2px 8px; border-radius: 999px; background: rgba(255, 255, 255, 0.08); }
  .pill.ok { color: var(--sam-green); background: rgba(48, 209, 88, 0.14); }
  .divider { height: 1px; background: var(--sam-border); }
  .toggle-row { display: flex; align-items: center; gap: 8px; font-size: 13px; cursor: pointer; }
  .fps-row { display: flex; justify-content: space-between; align-items: center; font-size: 13px; }
  .input, .area { background: var(--sam-bg); border: 1px solid var(--sam-border-strong); border-radius: var(--sam-radius-sm); color: var(--sam-ink); padding: 8px 12px; font-size: 13px; }
  .input.small { width: 96px; }
  .preset-row { display: flex; flex-wrap: wrap; gap: 8px; }
  .preset-btn { height: 30px; padding: 0 12px; border-radius: 999px; border: 1px solid var(--sam-border); background: rgba(255, 255, 255, 0.04); color: var(--sam-muted); font-size: 12px; cursor: pointer; }
  .preset-btn.active { background: rgba(127, 178, 255, 0.18); border-color: rgba(127, 178, 255, 0.45); color: var(--sam-ink); }
  .btn { height: 36px; padding: 0 14px; border-radius: var(--sam-radius-sm); border: 1px solid var(--sam-border); font-size: 12.5px; font-weight: 600; cursor: pointer; align-self: flex-start; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--sam-blue); }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .grid { grid-template-columns: 1fr; }
    .card { padding: 14px; }
    .fps-row { flex-wrap: wrap; gap: 8px; }
  }
</style>
