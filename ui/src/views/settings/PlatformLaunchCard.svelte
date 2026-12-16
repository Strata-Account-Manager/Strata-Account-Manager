<!--
  Desktop Multi-Instance & Platform Launch configuration card adapting cleanly per Desktop OS:
  - Windows: Registry protocol handler detector (Bloxstrap / Fishstrap / Official), launch mode, auto-773-Fix & manual 773-Fix
  - macOS: Roblox.app path (/Applications or ~/Applications), APFS CoW + semaphore status, Clean Cloned Slots, Xcode CLT note
  - Linux: Sober Flatpak Multi-Instance toggle, isolated $HOME profile manager (shared read-only APK assets), Quick Login note
  - Shared Desktop: Configurable sequential batch join delay (1000-30000 ms, default 8000 ms)
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-16): Initial PlatformLaunchCard for Windows, macOS, and Linux multi-instance and launch management.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import {
    samApi,
    type LinuxSoberProfileDto,
    type ProtocolHandlerDto,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  const os = $derived(deviceProfile.desktopOs);
  const isWindows = $derived(os === 'windows');
  const isMac = $derived(os === 'macos');
  const isLinux = $derived(os === 'linux');

  let handler = $state<ProtocolHandlerDto | null>(null);
  let batchDelayMs = $state(8000);
  let autoLock773 = $state(true);
  let windowsLaunchMode = $state<'protocol' | 'direct_exe'>('protocol');
  let soberProfiles = $state<LinuxSoberProfileDto[]>([]);
  let busy = $state(false);

  async function refreshPlatformData() {
    const [hRes, miRes] = await Promise.all([
      samApi.launcherGetProtocolHandler(),
      samApi.launcherMultiInstanceStatus(),
    ]);
    if (hRes.ok && hRes.data) {
      handler = hRes.data;
      appStore.protocolHandler = hRes.data;
    }
    if (miRes.ok && miRes.data) {
      appStore.multiInstance = miRes.data;
      if (typeof miRes.data.cookies_773_locked === 'boolean') {
        appStore.cookies773Locked = miRes.data.cookies_773_locked;
      }
    }
    if (isLinux) {
      const pRes = await samApi.launcherListLinuxSoberProfiles();
      if (pRes.ok && pRes.data) soberProfiles = pRes.data;
    }
  }

  onMount(async () => {
    await appStore.refreshConfig();
    const delayCfg = appStore.configEntries.find((c) => c.key === 'launch.batch_join_delay_ms');
    const autoCfg = appStore.configEntries.find((c) => c.key === 'launch.auto_lock_cookies_on_multi');
    const modeCfg = appStore.configEntries.find((c) => c.key === 'launch.windows_launch_mode');
    if (typeof delayCfg?.value === 'number') batchDelayMs = delayCfg.value;
    if (typeof autoCfg?.value === 'boolean') autoLock773 = autoCfg.value;
    if (modeCfg?.value === 'direct_exe') windowsLaunchMode = 'direct_exe';
    await refreshPlatformData();
  });

  async function saveBatchDelay() {
    const clamped = Math.max(1000, Math.min(30000, Math.round(Number(batchDelayMs) || 8000)));
    batchDelayMs = clamped;
    const res = await samApi.systemSetConfigValue('launch.batch_join_delay_ms', clamped);
    if (res.ok) {
      appStore.pushToast('success', `Batch launch delay saved (${clamped} ms).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving batch launch delay.');
    }
  }

  async function toggleMultiInstance() {
    busy = true;
    const next = !appStore.multiInstance.enabled;
    const res = await samApi.launcherSetMultiInstance(next);
    busy = false;
    if (res.ok && res.data) {
      appStore.multiInstance = res.data;
      if (typeof res.data.cookies_773_locked === 'boolean') {
        appStore.cookies773Locked = res.data.cookies_773_locked;
      }
      if (res.data.warning) {
        appStore.pushToast('warn', res.data.warning);
      } else {
        appStore.pushToast('success', next ? 'Multi-Instance enabled.' : 'Multi-Instance disabled.');
      }
      await refreshPlatformData();
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating Multi-Instance state.');
    }
  }

  async function saveAutoLock773() {
    const res = await samApi.systemSetConfigValue('launch.auto_lock_cookies_on_multi', autoLock773);
    if (res.ok) {
      appStore.pushToast('success', `Auto Error 773 Fix on Multi: ${autoLock773 ? 'Enabled' : 'Disabled'}.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving 773 auto-lock setting.');
    }
  }

  async function saveWindowsMode(mode: 'protocol' | 'direct_exe') {
    windowsLaunchMode = mode;
    const res = await samApi.systemSetConfigValue('launch.windows_launch_mode', mode);
    if (res.ok) {
      appStore.pushToast(
        'success',
        mode === 'protocol'
          ? 'Windows launch mode: System Protocol (Bloxstrap / Fishstrap / Official).'
          : 'Windows launch mode: Direct Executable.',
      );
      await refreshPlatformData();
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving Windows launch mode.');
    }
  }

  async function cleanupMacSlots() {
    busy = true;
    const res = await samApi.launcherCleanupMacOsSlots();
    busy = false;
    if (res.ok) {
      appStore.pushToast('success', `Cleaned ${res.data ?? 0} cached macOS APFS slot(s).`);
      await refreshPlatformData();
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed cleaning macOS slots.');
    }
  }

  async function removeSoberProfile(profileId: string) {
    const res = await samApi.launcherDeleteLinuxSoberProfile(profileId);
    if (res.ok) {
      appStore.pushToast('info', `Removed isolated Sober profile "${profileId}".`);
      await refreshPlatformData();
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed removing Sober profile.');
    }
  }
</script>

<article class="card">
  <div class="card-head">
    <h2>Multi-Instance &amp; Game Launch</h2>
    <button type="button" class="mini-btn" disabled={busy} onclick={() => void refreshPlatformData()}>
      Refresh
    </button>
  </div>

  <div class="handler-box">
    <div class="handler-main">
      <span class="kicker">Active Handler</span>
      <strong>{handler?.display_name ?? appStore.multiInstance.active_handler ?? 'Detecting…'}</strong>
      {#if handler?.executable_path}
        <code class="path-line">{handler.executable_path}</code>
      {/if}
    </div>
    <button
      type="button"
      class="pill-toggle"
      class:on={appStore.multiInstance.enabled}
      disabled={busy || (!isWindows && !appStore.multiInstance.supported)}
      onclick={toggleMultiInstance}
    >
      Multi: {appStore.multiInstance.enabled ? 'ON' : 'OFF'}
    </button>
  </div>

  {#if appStore.multiInstance.warning}
    <p class="warn-banner">{appStore.multiInstance.warning}</p>
  {/if}

  <div class="delay-row">
    <label for="batch-delay-input">Sequential Batch Join Delay (ms)</label>
    <div class="delay-ctrl">
      <input
        id="batch-delay-input"
        class="input small"
        type="number"
        min="1000"
        max="30000"
        step="500"
        bind:value={batchDelayMs}
      />
      <button type="button" class="btn ghost compact" onclick={saveBatchDelay}>Save</button>
    </div>
  </div>

  {#if isWindows}
    <div class="divider"></div>
    <div class="mode-row">
      <label for="win-launch-mode">Windows Dispatch Mode</label>
      <select
        id="win-launch-mode"
        class="input"
        value={windowsLaunchMode}
        onchange={(e) => void saveWindowsMode(e.currentTarget.value as 'protocol' | 'direct_exe')}
      >
        <option value="protocol">System Protocol (Recommended — Bloxstrap / Fishstrap / Official)</option>
        <option value="direct_exe">Direct Executable (Bypass Shell Protocol Handler)</option>
      </select>
    </div>
    <label class="toggle-row">
      <input type="checkbox" bind:checked={autoLock773} onchange={saveAutoLock773} />
      <span>Auto-enable <strong>Error 773 Fix</strong> (<code>RobloxCookies.dat</code> lock) when Multi-Instance is ON</span>
    </label>
    <p class="muted">
      Windows Multi-Instance holds <code>ROBLOX_singletonMutex</code> and automatically sweeps
      <code>ROBLOX_singletonEvent</code> handles in new Roblox processes using pure-Rust NT APIs.
    </p>
  {:else if isMac}
    <div class="divider"></div>
    <div class="slot-bar">
      <span>Cached APFS CoW Slots: <strong>{handler?.cloned_slots ?? 0}</strong></span>
      <button type="button" class="btn ghost compact" disabled={busy} onclick={cleanupMacSlots}>
        Clean Cloned Slots
      </button>
    </div>
    <p class="muted">
      macOS Multi-Instance unlinks <code>/RobloxPlayerUniq</code> and clones lightweight APFS Copy-on-Write
      <code>Roblox.app</code> slots (~0 MB extra disk). If Apple Silicon blocks a cloned slot, run
      <code>xcode-select --install</code> once so ad-hoc <code>codesign</code> is available.
    </p>
  {:else if isLinux}
    <div class="divider"></div>
    {#if !appStore.multiInstance.supported}
      <p class="warn-banner">
        Sober Flatpak (<code>org.vinegarhq.Sober</code>) not detected. Install via
        <code>flatpak install flathub org.vinegarhq.Sober</code> to enable Linux Multi-Instance.
      </p>
    {:else}
      <p class="muted">
        Each account runs in an isolated <code>$HOME</code> profile under <code>SAMData/linux_sober_profiles/</code>
        sharing read-only APK assets. Sign in once per profile via SAM Quick Login Approval (~3s); subsequent
        launches open directly into the target server via <code>roblox://</code>.
      </p>
      {#if soberProfiles.length > 0}
        <div class="profile-list">
          {#each soberProfiles as p (p.profile_id)}
            <div class="prof-row">
              <div class="prof-meta">
                <strong>{p.profile_id}</strong>
                <span>{p.size_kb} KB{p.has_shared_assets ? ' · Shared APK' : ''}</span>
              </div>
              <button type="button" class="mini-danger" onclick={() => void removeSoberProfile(p.profile_id)}>
                Delete
              </button>
            </div>
          {/each}
        </div>
      {/if}
    {/if}
  {/if}
</article>

<style>
  .card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: 16px;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .card-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  h2 { margin: 0; font-size: 15px; }
  .handler-box {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
  }
  .handler-main { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .kicker { font-size: 10.5px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--sam-muted); }
  .path-line { font-size: 11px; color: var(--sam-blue); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pill-toggle {
    height: 34px;
    padding: 0 14px;
    border-radius: 999px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    flex-shrink: 0;
  }
  .pill-toggle.on {
    background: rgba(48, 209, 88, 0.18);
    border-color: rgba(48, 209, 88, 0.5);
    color: var(--sam-green);
  }
  .pill-toggle:disabled { opacity: 0.5; cursor: not-allowed; }
  .warn-banner {
    margin: 0;
    padding: 9px 11px;
    border-radius: 10px;
    background: rgba(255, 196, 0, 0.1);
    border: 1px solid rgba(255, 196, 0, 0.32);
    color: var(--sam-ink);
    font-size: 12px;
    line-height: 1.45;
  }
  .delay-row, .slot-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 13px;
  }
  .delay-ctrl { display: flex; align-items: center; gap: 8px; }
  .mode-row { display: flex; flex-direction: column; gap: 6px; font-size: 12.5px; color: var(--sam-muted); }
  .input {
    width: 100%;
    box-sizing: border-box;
    height: 38px;
    padding: 0 11px;
    border-radius: 10px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 13px;
  }
  .input.small { width: 108px; }
  .toggle-row { display: flex; align-items: center; gap: 9px; font-size: 13px; color: var(--sam-ink); line-height: 1.4; }
  .divider { height: 1px; background: var(--sam-border); margin: 2px 0; }
  .muted { margin: 0; font-size: 12px; color: var(--sam-muted); line-height: 1.45; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--sam-blue); }
  .btn.ghost.compact, .mini-btn {
    height: 32px;
    padding: 0 12px;
    border-radius: 9px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .profile-list { display: flex; flex-direction: column; gap: 6px; }
  .prof-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
  }
  .prof-meta { display: flex; flex-direction: column; gap: 2px; font-size: 12px; }
  .prof-meta span { font-size: 11px; color: var(--sam-muted); }
  .mini-danger {
    height: 28px;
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
