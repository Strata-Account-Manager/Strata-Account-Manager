<!--
  Strata Liquid Glass External Chromium & Browser Extensions Manager Panel (Desktop only).
  Displays browser compatibility (Chrome 137+ vs CLI-compatible Edge/Brave/Chromium/CfT),
  custom browser binary selection, link paste & download, profile-installed extension promoter,
  and live per-extension status/errors.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Add Open Extensions Hub shortcut, synchronized two-way storage sync toggle, and ExtensionErrorModal surfacing on link/sync failures.
  - 1.0.0 (2026-12-16): Initial ExtensionsManagerCard for SignInHubView and SettingsView.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { isTauriRuntime, samApi } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';

  let {
    selectedBrowser = $bindable(''),
    showLaunchButton = false,
    onLaunchBrowser,
  }: {
    selectedBrowser?: string;
    showLaunchButton?: boolean;
    onLaunchBrowser?: () => void;
  } = $props();

  let busy = $state(false);
  let linkInput = $state('');
  let autoImport = $state(false);
  let storageSyncEnabled = $state(true);

  const status = $derived(appStore.extensionsStatus);
  const browsers = $derived(status?.browsers ?? []);
  const items = $derived(status?.summary.items ?? []);
  const activeCount = $derived(status?.summary.active_dirs.length ?? 0);
  const profileCandidates = $derived(status?.profile_candidates ?? []);

  const effectiveBrowser = $derived.by(() => {
    if (selectedBrowser) {
      return browsers.find((b) => b.path === selectedBrowser) ?? null;
    }
    if (activeCount > 0) {
      return browsers.find((b) => b.load_support === 'cli_flags_supported') ?? browsers[0] ?? null;
    }
    return browsers[0] ?? null;
  });

  const showChrome137Notice = $derived(
    Boolean(
      appStore.lastExtensionWarning ||
        (activeCount > 0 && effectiveBrowser?.load_support === 'chrome137_cdp_fallback'),
    ),
  );

  onMount(() => {
    let unlisten: (() => void) | null = null;
    void refreshStatus();
    if (isTauriRuntime()) {
      void listen<number>('sam://profile-extensions-detected', () => {
        void refreshStatus();
      }).then((fn) => {
        unlisten = fn;
      });
    }
    return () => {
      if (unlisten) unlisten();
    };
  });

  async function refreshStatus(showToast = false) {
    busy = true;
    const data = await appStore.refreshExtensionsStatus();
    busy = false;
    if (data) {
      autoImport = data.auto_import_profile_extensions;
      storageSyncEnabled = data.storage_sync_enabled;
      if (showToast) {
        if (data.summary.failure_details.length > 0) {
          appStore.openExtensionErrorModal(
            'Extension Sync & Load Issues',
            `${data.summary.active_dirs.length} active · ${data.summary.failure_details.length} issue(s)`,
            data.summary.failure_details,
          );
        } else {
          appStore.pushToast(
            'success',
            `Synced ${data.summary.active_dirs.length} active extension(s) (${data.summary.downloaded_count} downloaded, ${data.summary.unpacked_count} unpacked, ${data.summary.removed_count} cleaned).`,
          );
        }
      }
    }
  }

  async function openFolder() {
    const res = await samApi.extensionsOpenFolder();
    if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed opening Extensions folder.');
    }
  }

  async function addLinksAndSync() {
    if (!linkInput.trim()) {
      appStore.pushToast('warn', 'Paste one or more Chrome Web Store or direct .crx URLs first.');
      return;
    }
    busy = true;
    const res = await samApi.extensionsAddLinks(linkInput);
    busy = false;
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      linkInput = '';
      if (res.data.summary.failure_details.length > 0) {
        appStore.openExtensionErrorModal(
          'Extension Link Download Issues',
          `${res.data.summary.active_dirs.length} active · ${res.data.summary.failure_details.length} failed`,
          res.data.summary.failure_details,
        );
      } else {
        appStore.pushToast(
          'success',
          `Saved links and synced ${res.data.summary.active_dirs.length} active extension(s).`,
        );
      }
    } else {
      appStore.openExtensionErrorModal('Invalid Extension Link Input', '0 imported · 1 failed', [
        {
          source_label: linkInput.trim().slice(0, 120),
          category: 'unsupported_file',
          message: res.error?.message ?? 'Failed adding extension links.',
          hint: 'Paste Chrome Web Store URLs or direct .crx download links.',
        },
      ]);
    }
  }

  async function importFromProfiles(extensionIds?: string[]) {
    busy = true;
    const res = await samApi.extensionsImportFromProfile(extensionIds);
    busy = false;
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      appStore.pushToast(
        'success',
        `Imported profile extension(s) — ${res.data.summary.active_dirs.length} extension(s) now shared across all accounts.`,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed importing profile extensions.');
    }
  }

  async function pickCustomBrowser() {
    const res = await samApi.extensionsPickCustomBrowser();
    if (res.ok && res.data) {
      selectedBrowser = res.data.path;
      await refreshStatus();
      appStore.pushToast('success', `Selected custom browser: ${res.data.display_name}.`);
    } else if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed selecting custom browser.');
    }
  }

  async function clearCustomBrowser() {
    const res = await samApi.extensionsClearCustomBrowser();
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      selectedBrowser = '';
      appStore.pushToast('info', 'Reverted to automatic Chromium compatibility ranking.');
    }
  }

  async function toggleAutoImport() {
    const res = await samApi.systemSetConfigValue('browser.auto_import_profile_extensions', autoImport);
    if (res.ok) {
      appStore.pushToast(
        'info',
        `Auto-import profile extensions after browser exit: ${autoImport ? 'Enabled' : 'Disabled'}.`,
      );
    }
  }

  async function toggleStorageSync() {
    const res = await samApi.systemSetConfigValue('browser.extension_storage_sync_enabled', storageSyncEnabled);
    if (res.ok) {
      appStore.pushToast(
        'info',
        `Two-way extension storage sync: ${storageSyncEnabled ? 'Enabled' : 'Disabled'}.`,
      );
    }
  }

  function sourceLabel(kind: string): string {
    switch (kind) {
      case 'archive_crx': return 'CRX';
      case 'archive_zip': return 'ZIP';
      case 'store_link': return 'Web Store';
      case 'direct_crx_link': return 'Direct CRX';
      case 'unpacked_folder': return 'Unpacked';
      default: return kind;
    }
  }
</script>

<div class="ext-card">
  <div class="ext-head">
    <div>
      <h3>External Chromium &amp; Shared Extensions</h3>
      <p class="sub">
        Supports <code>.crx</code>/<code>.zip</code>, link lists (<code>.txt</code>/<code>.md</code>/<code>.docx</code>/<code>.xlsx</code>),
        unpacked folders, and 2-way storage sync (Local, Sync, IndexedDB) with Vietnam Guard &amp; Per-Account Proxy.
      </p>
    </div>
    <span class="active-pill" class:has-ext={activeCount > 0}>{activeCount} Active</span>
  </div>

  <div class="browser-row">
    <select class="in browser-sel" bind:value={selectedBrowser} aria-label="External Chromium Browser">
      <option value="">
        Auto-select best compatible browser ({browsers.length} detected)
      </option>
      {#each browsers as b (b.path)}
        <option value={b.path}>
          {b.display_name} — {b.load_support === 'cli_flags_supported' ? 'CLI OK' : b.load_support === 'chrome137_cdp_fallback' ? 'Chrome 137+ CDP' : 'Custom'}
        </option>
      {/each}
    </select>
    <button type="button" class="btn ghost" onclick={pickCustomBrowser}>Browse…</button>
    {#if status?.custom_browser_path}
      <button type="button" class="btn ghost" onclick={clearCustomBrowser}>Reset Auto</button>
    {/if}
  </div>

  {#if effectiveBrowser}
    <div class="compat-line" class:warn={effectiveBrowser.load_support === 'chrome137_cdp_fallback'}>
      <span class="compat-dot"></span>
      <span><strong>{effectiveBrowser.display_name}:</strong> {effectiveBrowser.support_note}</span>
    </div>
  {/if}

  {#if showChrome137Notice}
    <div class="warn-banner" role="alert">
      <strong>Chrome 137+ Extension Notice:</strong>
      {appStore.lastExtensionWarning ??
        'Official Google Chrome 137+ removed the --load-extension flag. SAM will attempt runtime CDP loading on launch and warn if Chrome blocks it — choose Microsoft Edge, Brave, Chromium, or Chrome for Testing for guaranteed CLI extension loading.'}
    </div>
  {/if}

  <div class="action-row">
    {#if showLaunchButton && onLaunchBrowser}
      <button type="button" class="btn primary" disabled={busy} onclick={onLaunchBrowser}>
        Launch External Chromium
      </button>
    {/if}
    <button type="button" class="btn ghost" disabled={busy} onclick={() => void refreshStatus(true)}>
      {busy ? 'Syncing…' : 'Sync Now'}
    </button>
    <button type="button" class="btn ghost accent-btn" onclick={() => (appStore.activeTab = 'extensions')}>
      Open Extensions Hub →
    </button>
    <button type="button" class="btn ghost" onclick={openFolder}>
      Open Extensions Folder
    </button>
    <button
      type="button"
      class="btn ghost"
      class:accent-btn={profileCandidates.length > 0}
      disabled={busy || profileCandidates.length === 0}
      onclick={() => void importFromProfiles()}
    >
      Import Installed From Profile{profileCandidates.length > 0 ? ` (${profileCandidates.length})` : ''}
    </button>
  </div>

  {#if profileCandidates.length > 0}
    <div class="profile-box">
      <div class="profile-head">
        <strong>Detected User-Installed Extension(s) Inside Profiles</strong>
        <button type="button" class="mini-btn" disabled={busy} onclick={() => void importFromProfiles()}>
          Import All ({profileCandidates.length})
        </button>
      </div>
      {#each profileCandidates as cand (cand.extension_id)}
        <div class="ext-row">
          <div class="ext-info">
            <strong>{cand.name} <small>v{cand.version}</small></strong>
            <span class="meta">{cand.extension_id} · from {cand.profile_name}</span>
          </div>
          <button
            type="button"
            class="mini-btn"
            disabled={busy}
            onclick={() => void importFromProfiles([cand.extension_id])}
          >
            Promote
          </button>
        </div>
      {/each}
    </div>
  {/if}

  <div class="link-paste">
    <textarea
      class="area"
      rows="2"
      bind:value={linkInput}
      placeholder="Paste 1+ Chrome Web Store URLs (chromewebstore.google.com/detail/...) or direct .crx links…"
    ></textarea>
    <button type="button" class="btn ghost" disabled={busy || !linkInput.trim()} onclick={addLinksAndSync}>
      Add Links &amp; Sync
    </button>
  </div>

  <label class="toggle-row">
    <input type="checkbox" bind:checked={autoImport} onchange={toggleAutoImport} />
    <span>Auto-promote new Web Store extensions installed in a profile after browser exit</span>
  </label>
  <label class="toggle-row">
    <input type="checkbox" bind:checked={storageSyncEnabled} onchange={toggleStorageSync} />
    <span>Two-way extension storage sync (Local, Sync, IndexedDB)</span>
  </label>

  {#if items.length > 0}
    <div class="ext-list">
      {#each items as item (item.key + item.source_label)}
        <div class="ext-row">
          <div class="ext-info">
            <strong>
              {item.name}
              {#if item.version}<small>v{item.version}</small>{/if}
              {#if item.manifest_version > 0}<small>MV{item.manifest_version}</small>{/if}
            </strong>
            <span class="meta">
              {sourceLabel(item.source_kind)} · {item.source_label}
              {#if item.detail} — {item.detail}{/if}
            </span>
          </div>
          <span class="st-chip {item.status}">{item.status}</span>
        </div>
      {/each}
    </div>
  {:else}
    <p class="empty-note">
      No extensions in <code>{status?.extensions_dir ?? 'SAMData/Extensions'}</code> yet. Drop <code>.crx</code>/<code>.zip</code> files, paste Chrome Web Store links above, or click <strong>Open Extensions Folder</strong>.
    </p>
  {/if}
</div>

<style>
  .ext-card {
    display: flex;
    flex-direction: column;
    gap: 11px;
  }
  .ext-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 10px;
  }
  .ext-head h3 { margin: 0 0 3px; font-size: 15px; color: var(--ink-1); }
  .sub { margin: 0; font-size: 12px; color: var(--ink-2); line-height: 1.45; }
  code { font-family: var(--font-mono); font-size: 11px; color: var(--accent); }

  .active-pill {
    font-size: 11px;
    font-weight: 700;
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--well);
    border: 1px solid var(--rim);
    color: var(--ink-2);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .active-pill.has-ext {
    background: var(--live-soft);
    border-color: var(--live-rim);
    color: var(--live);
  }

  .browser-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
    align-items: center;
  }
  .browser-sel { flex: 1 1 240px; min-width: 0; }

  .in, .area {
    background: var(--well);
    border: 1px solid var(--rim-hover);
    border-radius: 10px;
    color: var(--ink-1);
    padding: 8px 11px;
    font-size: 12.5px;
    outline: none;
    width: 100%;
    box-sizing: border-box;
  }
  .in { height: 36px; }
  .in:focus, .area:focus { border-color: var(--accent-rim); }

  .compat-line {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    color: var(--ink-2);
    padding: 7px 10px;
    border-radius: 10px;
    background: var(--well);
    border: 1px solid var(--rim);
  }
  .compat-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--live);
    flex-shrink: 0;
  }
  .compat-line.warn {
    border-color: var(--amber-rim-mid);
    background: var(--amber-soft);
    color: var(--amber);
  }
  .compat-line.warn .compat-dot { background: var(--amber); }

  .warn-banner {
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--amber-rim-mid);
    background: var(--amber-soft);
    color: var(--amber);
    font-size: 12px;
    line-height: 1.45;
  }

  .action-row {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .btn {
    height: 35px;
    padding: 0 13px;
    border-radius: 10px;
    border: 1px solid var(--rim);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn:disabled { opacity: 0.48; cursor: not-allowed; }
  .btn.primary { background: var(--cta-bg); color: var(--cta-ink); border: none; }
  .btn.ghost { background: var(--surface); color: var(--ink-1); }
  .btn.ghost:hover:not(:disabled) { background: var(--surface-hover); border-color: var(--rim-hover); }
  .btn.accent-btn { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); }

  .profile-box, .ext-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px;
    border-radius: 12px;
    background: var(--well);
    border: 1px solid var(--rim);
    max-height: 220px;
    overflow-y: auto;
  }
  .profile-box { border-color: var(--accent-rim); }
  .profile-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--accent);
  }

  .ext-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    padding: 7px 9px;
    border-radius: 9px;
    background: var(--surface);
    border: 1px solid var(--rim);
  }
  .ext-info { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .ext-info strong { font-size: 12.5px; color: var(--ink-1); display: flex; flex-wrap: wrap; gap: 6px; align-items: baseline; }
  .ext-info small { font-family: var(--font-mono); font-size: 10.5px; color: var(--ink-3); font-weight: 500; }
  .meta { font-size: 11px; color: var(--ink-3); word-break: break-word; }

  .st-chip {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    padding: 2px 8px;
    border-radius: 999px;
    flex-shrink: 0;
  }
  .st-chip.active { background: var(--live-soft); color: var(--live); border: 1px solid var(--live-rim); }
  .st-chip.duplicate { background: var(--amber-soft); color: var(--amber); border: 1px solid var(--amber-rim-mid); }
  .st-chip.error { background: var(--crimson-soft); color: var(--crimson); border: 1px solid var(--crimson-rim-mid); }

  .mini-btn {
    height: 27px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--accent-rim);
    background: var(--accent-soft);
    color: var(--accent);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }

  .link-paste {
    display: flex;
    gap: 8px;
    align-items: stretch;
  }
  .link-paste .area { flex: 1; resize: vertical; }

  .toggle-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--ink-2);
    cursor: pointer;
  }
  .empty-note { margin: 0; font-size: 12px; color: var(--ink-3); line-height: 1.45; }

  @media (max-width: 860px) {
    .link-paste { flex-direction: column; }
  }
</style>
