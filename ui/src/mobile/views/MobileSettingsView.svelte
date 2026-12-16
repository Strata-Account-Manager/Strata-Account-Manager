<!--
  Purpose-built Mobile Settings view (iOS & Android) exposing only mobile-relevant controls:
  Account Export/Import (6 formats), Android Multi-Instance Package Slots, Theme Presets, and Vault Hygiene.
  @version 1.0.6
  Changelog:
  - 1.0.6 (2026-12-16): Add Android installed Roblox package scanner, Work/Dual Profile detection badge, Split-Screen (LAUNCH_ADJACENT) & System Chooser toggles, collapsible Play-Integrity-safe AndroidMultiGuideCard, and iOS Single-Instance clarity note.
  - 1.0.5 (2026-12-16): Add official Discord Community quick link inside About, Legal & Third-Party Media Notice card.
  - 1.0.4 (2026-12-15): Sync 3 Strata Liquid Glass themes with appStore, add Software Updates toggle & manual check, and include Third-Party Media Copyright Notice in About card.
  - 1.0.3 (2026-12-15): Add Auto Cookie Refresh (>20d), Use System VPN / Proxy toggle, and RAMTheme.ini import for full 5-OS feature parity on iOS & Android.
  - 1.0.2 (2026-12-15): Show Debug Lab exit button in Mobile Settings only when Debug Mode is active (entered via !debugmode activemode).
  - 1.0.1 (2026-12-15): Hydrate saved Theme Preset on mount, require confirmation before Clean Banned Accounts, and add opt-in Debug Lab Mode toggle for iOS & Android.
  - 1.0.0 (2026-12-14): Initial MobileSettingsView removing Windows/desktop-only settings and adding Android Multi-Instance package slot management.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import {
    samApi,
    type AndroidInstalledScanDto,
    type AndroidPackageSlotDto,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { THEME_PRESETS, importLegacyThemeIni } from '../../lib/theme/theme-engine';
  import AccountTransferCard from '../../views/settings/AccountTransferCard.svelte';
  import AndroidMultiGuideCard from '../components/AndroidMultiGuideCard.svelte';
  import { deviceProfile } from '../device-profile.svelte';

  let legacyIni = $state('');
  let autoCookieRefresh = $state(true);
  let respectSystemProxy = $state(true);
  let updateChecksEnabled = $state(true);
  let androidSlots = $state<AndroidPackageSlotDto[]>([]);
  let androidScan = $state<AndroidInstalledScanDto | null>(null);
  let scanningPackages = $state(false);
  let newSlotLabel = $state('');
  let newSlotPkg = $state('');
  let newSlotNotes = $state('');

  const installedPkgSet = $derived(
    new Set((androidScan?.packages ?? []).filter((p) => p.installed).map((p) => p.package_name.toLowerCase())),
  );

  async function scanAndroidPackages(showToast = false) {
    if (deviceProfile.osPlatform !== 'android') return;
    scanningPackages = true;
    const scanRes = await samApi.mobileDetectInstalledPackages();
    scanningPackages = false;
    if (scanRes.ok && scanRes.data) {
      androidScan = scanRes.data;
      // Auto-register any newly discovered installed Roblox packages into android_slots.json.
      for (const detected of scanRes.data.packages) {
        if (!androidSlots.some((s) => s.package_name.toLowerCase() === detected.package_name.toLowerCase())) {
          const up = await samApi.mobileUpsertAndroidSlot(
            detected.label || detected.package_name,
            detected.package_name,
            'Auto-detected via Android PackageManager',
          );
          if (up.ok && up.data) androidSlots = up.data;
        }
      }
      if (showToast) {
        appStore.pushToast(
          'success',
          `Detected ${scanRes.data.packages.length} installed Roblox package(s)${scanRes.data.has_multiple_user_profiles ? ' + Work/Dual Profile active' : ''}.`,
        );
      }
    } else if (showToast) {
      appStore.pushToast('warn', scanRes.error?.message ?? 'Could not scan installed Android packages.');
    }
  }

  onMount(async () => {
    await appStore.refreshConfig();
    const refCfg = appStore.configEntries.find((c) => c.key === 'maintenance.cookie_refresh_enabled');
    const sysPrx = appStore.configEntries.find((c) => c.key === 'network.respect_system_proxy');
    const updCfg = appStore.configEntries.find((c) => c.key === 'updates.check_enabled');
    if (typeof refCfg?.value === 'boolean') autoCookieRefresh = refCfg.value;
    if (typeof sysPrx?.value === 'boolean') respectSystemProxy = sysPrx.value;
    if (typeof updCfg?.value === 'boolean') updateChecksEnabled = updCfg.value;
    const res = await samApi.mobileListAndroidSlots();
    if (res.ok && res.data) androidSlots = res.data;
    if (deviceProfile.osPlatform === 'android') {
      void scanAndroidPackages(false);
    }
  });

  const DISCORD_URL = 'https://discord.com/invite/nhgSPAjbrb';

  async function openExternal(url: string) {
    const res = await samApi.systemOpenExternalUrl(url);
    if (!res.ok || res.data === false) {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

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

  async function addAndroidSlot() {
    if (!newSlotLabel.trim() || !newSlotPkg.trim()) {
      appStore.pushToast('warn', 'Enter both a slot label and Android package name.');
      return;
    }
    const res = await samApi.mobileUpsertAndroidSlot(
      newSlotLabel.trim(),
      newSlotPkg.trim(),
      newSlotNotes.trim() || undefined,
    );
    if (res.ok && res.data) {
      androidSlots = res.data;
      newSlotLabel = '';
      newSlotPkg = '';
      newSlotNotes = '';
      appStore.pushToast('success', 'Saved Android Multi-Instance package slot.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Invalid Android package name.');
    }
  }

  async function removeSlot(slotId: string) {
    const res = await samApi.mobileDeleteAndroidSlot(slotId);
    if (res.ok && res.data) {
      androidSlots = res.data;
      appStore.pushToast('info', 'Removed custom Android package slot.');
    }
  }

  async function cleanBannedAccounts() {
    const bannedIds = appStore.accounts
      .filter((a) => a.status === 'banned_permanent' || a.status === 'banned_temporary')
      .map((a) => a.account_id);
    if (bannedIds.length === 0) {
      appStore.pushToast('info', 'No banned accounts in vault.');
      return;
    }
    const ok = await appStore.requestConfirm({
      title: `Remove ${bannedIds.length} Banned Account(s)?`,
      message: 'This permanently deletes all banned accounts from your mobile vault.',
      confirmLabel: 'Remove Banned',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.vaultDeleteAccounts(bannedIds);
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Removed ${res.data ?? 0} banned account(s).`);
    }
  }
</script>

<section class="mob-settings">
  <AccountTransferCard />

  {#if deviceProfile.osPlatform === 'android'}
    <article class="card">
      <div class="android-head">
        <h2>Android OS-Native Multi-Instance</h2>
        {#if androidScan?.has_multiple_user_profiles}
          <span class="badge profile-pill">Work / Dual Profile ({androidScan.user_profile_count})</span>
        {/if}
      </div>
      <p class="sub">
        Launch official Roblox clients cleanly via Android native <code>Intent.ACTION_VIEW</code>
        (Global, VNG, OEM Dual Apps, Samsung Secure Folder, or Shelter Work Profile) — 100% Play Integrity safe.
      </p>

      <button
        type="button"
        class="btn primary touch-48"
        disabled={scanningPackages}
        onclick={() => void scanAndroidPackages(true)}
      >
        {scanningPackages ? 'Scanning Installed Roblox Apps…' : 'Scan Installed Roblox Apps'}
      </button>

      <label class="toggle-row touch-row">
        <input
          type="checkbox"
          checked={appStore.androidUseChooser}
          onchange={(e) => appStore.setAndroidUseChooser(e.currentTarget.checked)}
        />
        <span>Always Ask Profile (System Chooser — pick Personal vs Work / Dual App in 1 tap)</span>
      </label>
      <label class="toggle-row touch-row">
        <input
          type="checkbox"
          checked={appStore.androidLaunchAdjacent}
          onchange={(e) => appStore.setAndroidLaunchAdjacent(e.currentTarget.checked)}
        />
        <span>Split-Screen Launch (<code>FLAG_ACTIVITY_LAUNCH_ADJACENT</code>)</span>
      </label>

      <div class="slot-list">
        {#each androidSlots as slot (slot.slot_id)}
          {@const detected = installedPkgSet.has(slot.package_name.toLowerCase())}
          <div class="slot-row">
            <div class="slot-info">
              <strong>{slot.label}</strong>
              <code>{slot.package_name}</code>
            </div>
            <div class="slot-right">
              {#if androidScan}
                <span class="badge" class:missing={!detected}>
                  {detected ? 'Installed' : 'Not Found'}
                </span>
              {:else if slot.builtin}
                <span class="badge">Official</span>
              {/if}
              {#if !slot.builtin}
                <button type="button" class="mini danger" onclick={() => removeSlot(slot.slot_id)}>Remove</button>
              {/if}
            </div>
          </div>
        {/each}
      </div>

      <div class="slot-form">
        <input class="in" type="text" bind:value={newSlotLabel} placeholder="Label (e.g. Dual App Slot)" />
        <input class="in" type="text" bind:value={newSlotPkg} placeholder="Package ID (e.g. com.roblox.client)" />
        <input class="in" type="text" bind:value={newSlotNotes} placeholder="Optional note (e.g. Secure Folder)" />
        <button type="button" class="btn ghost touch-48" onclick={addAndroidSlot}>Save Custom Package Slot</button>
      </div>

      <AndroidMultiGuideCard />
    </article>
  {:else if deviceProfile.osPlatform === 'ios'}
    <article class="card">
      <h2>iOS Game Launching (Single-Instance)</h2>
      <p class="sub">
        iOS enforces single-instance sandboxing natively across all apps. SAM launches Roblox cleanly via
        native iOS <code>roblox://</code> URL schemes with automatic HTTPS Universal Link fallback.
      </p>
    </article>
  {/if}

  <article class="card">
    <h2>Network &amp; Session Maintenance</h2>
    <label class="toggle-row">
      <input
        type="checkbox"
        bind:checked={autoCookieRefresh}
        onchange={() => void saveBoolConfig('maintenance.cookie_refresh_enabled', autoCookieRefresh, 'Auto Cookie Refresh (>20d)')}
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
      <span>Use System VPN / Proxy on Direct connections</span>
    </label>
  </article>

  <article class="card">
    <h2>Quick Actions &amp; Sync</h2>
    <div class="btn-col">
      <button type="button" class="btn ghost" onclick={() => (appStore.activeTab = 'remote')}>
        Manage Paired Devices &amp; Auto-Sync
      </button>
      <button type="button" class="btn ghost" onclick={cleanBannedAccounts}>
        Clean Banned Accounts
      </button>
      {#if appStore.debugMode}
        <button type="button" class="btn ghost" onclick={() => appStore.triggerDebugModeReload(false)}>
          Exit Debug Lab Mode &amp; Reload
        </button>
      {/if}
    </div>
  </article>

  <article class="card">
    <h2>Strata Liquid Glass Theme</h2>
    <div class="presets">
      {#each THEME_PRESETS as preset (preset.id)}
        <button
          type="button"
          class="preset"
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
    <h2>Software Updates</h2>
    <label class="toggle-row">
      <input
        type="checkbox"
        bind:checked={updateChecksEnabled}
        onchange={() => void saveBoolConfig('updates.check_enabled', updateChecksEnabled, 'Startup Update Notice')}
      />
      <span>Notify once per new GitHub Release</span>
    </label>
    <button type="button" class="btn primary" disabled={appStore.updateChecking} onclick={checkUpdatesManual}>
      {appStore.updateChecking ? 'Checking…' : 'Check for Updates'}
    </button>
    {#if deviceProfile.osPlatform === 'ios'}
      <p class="disc">iOS tip: Sideload updated unsigned <code>.ipa</code> packages quickly with <strong>iLoader</strong>.</p>
    {/if}
  </article>

  <article class="card">
    <h2>About, Legal &amp; Third-Party Media Notice</h2>
    <p class="sub">
      OS: <strong>{deviceProfile.osPlatform.toUpperCase()}</strong> •
      Viewport: <strong>{Math.round(deviceProfile.width)}×{Math.round(deviceProfile.height)}</strong>
      (<code>{deviceProfile.sizeClass}</code> / {deviceProfile.orientation})
    </p>
    <p class="sub">Version: <strong>SAM v{appStore.runtimeSummary?.version ?? '0.1.0'}</strong> · GNU GPLv3</p>
    <p class="disc">{EN.brand.disclaimer}</p>
    <p class="disc">{EN.brand.mediaCopyrightNotice}</p>
    <button type="button" class="btn ghost" onclick={() => void openExternal(DISCORD_URL)}>
      Join Official Discord Community
    </button>
  </article>
</section>

<style>
  .mob-settings {
    padding: 12px 12px 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: 16px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  h2 { margin: 0; font-size: 15px; }
  .sub { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }
  .disc { margin: 0; font-size: 11px; color: var(--sam-dim); line-height: 1.45; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--sam-blue); }

  .slot-list, .slot-form, .btn-col { display: flex; flex-direction: column; gap: 8px; }
  .slot-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 10px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
  }
  .slot-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .slot-info strong { font-size: 13px; }
  .slot-right { display: flex; align-items: center; gap: 6px; flex-shrink: 0; }
  .android-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; flex-wrap: wrap; }
  .badge { font-size: 10.5px; padding: 3px 8px; border-radius: 999px; background: rgba(48, 209, 88, 0.14); color: var(--sam-green); white-space: nowrap; }
  .badge.missing { background: rgba(255, 255, 255, 0.08); color: var(--sam-muted); }
  .badge.profile-pill { background: rgba(127, 178, 255, 0.18); color: var(--sam-blue); }
  .touch-48 { min-height: 48px; }
  .touch-row { min-height: 44px; padding: 4px 0; }

  .in, .area {
    width: 100%;
    box-sizing: border-box;
    padding: 10px 12px;
    border-radius: 11px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 13px;
  }
  .in { height: 42px; }
  .toggle-row { display: flex; align-items: center; gap: 10px; font-size: 13px; color: var(--sam-ink); line-height: 1.4; }
  .toggle-row input { width: 20px; height: 20px; flex-shrink: 0; }

  .presets { display: flex; flex-wrap: wrap; gap: 8px; }
  .preset {
    height: 36px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.04);
    color: var(--sam-muted);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .preset.active { background: rgba(127, 178, 255, 0.2); border-color: rgba(127, 178, 255, 0.45); color: var(--sam-ink); }

  .btn {
    width: 100%;
    height: 44px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    font-size: 13.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }

  .mini {
    height: 30px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid rgba(255, 69, 58, 0.45);
    background: transparent;
    color: var(--sam-red);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }
</style>
