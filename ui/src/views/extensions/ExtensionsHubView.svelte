<!--
  Dedicated Desktop-Only Strata Liquid Glass Browser Extensions Hub (Windows / macOS / Linux).
  Provides Drag & Drop + File/Folder/Link/Profile Import with strict validation & ExtensionErrorModal,
  Chromium browser ranking + Chrome 137+ diagnostics, two-way storage & auto-import settings,
  KPI pills, search/filter chips, and Grid <-> Compact List views matching AccountsDeckView.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-16): Initial ExtensionsHubView for Desktop platforms.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { listen } from '@tauri-apps/api/event';
  import { getCurrentWebview } from '@tauri-apps/api/webview';
  import {
    isTauriRuntime,
    samApi,
    type ExtensionImportResultDto,
    type InstalledExtensionRecordDto,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import ExtensionCard from './ExtensionCard.svelte';

  type FilterChip = 'all' | 'active' | 'disabled' | 'error' | 'store' | 'archive' | 'unpacked';

  let busy = $state(false);
  let dragHover = $state(false);
  let searchQuery = $state('');
  let activeFilter = $state<FilterChip>('all');
  let viewMode = $state<'grid' | 'compact'>('grid');
  let linkInput = $state('');
  let selectedBrowser = $state('');
  let autoImport = $state(false);
  let storageSyncEnabled = $state(true);

  const status = $derived(appStore.extensionsStatus);
  const browsers = $derived(status?.browsers ?? []);
  const allItems = $derived(status?.summary.items ?? []);
  const activeCount = $derived(status?.summary.active_dirs.length ?? 0);
  const disabledCount = $derived(status?.summary.disabled_count ?? 0);
  const errorCount = $derived(allItems.filter((i) => i.status === 'error').length);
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

  const filteredItems = $derived.by(() => {
    const q = searchQuery.trim().toLowerCase();
    return allItems.filter((item) => {
      if (activeFilter === 'active' && item.status !== 'active') return false;
      if (activeFilter === 'disabled' && item.status !== 'disabled') return false;
      if (activeFilter === 'error' && item.status !== 'error') return false;
      if (activeFilter === 'store' && item.source_kind !== 'store_link' && item.source_kind !== 'direct_crx_link') return false;
      if (activeFilter === 'archive' && item.source_kind !== 'archive_crx' && item.source_kind !== 'archive_zip') return false;
      if (activeFilter === 'unpacked' && item.source_kind !== 'unpacked_folder') return false;
      if (!q) return true;
      return (
        item.name.toLowerCase().includes(q) ||
        item.source_label.toLowerCase().includes(q) ||
        (item.store_id ?? '').toLowerCase().includes(q) ||
        (item.description ?? '').toLowerCase().includes(q)
      );
    });
  });

  $effect(() => {
    if (status) {
      autoImport = status.auto_import_profile_extensions;
      storageSyncEnabled = status.storage_sync_enabled;
      if (!selectedBrowser && status.custom_browser_path) {
        selectedBrowser = status.custom_browser_path;
      }
    }
  });

  onMount(() => {
    let unlistenExt: (() => void) | null = null;
    let unlistenProf: (() => void) | null = null;
    let unlistenDrop: (() => void) | null = null;
    void refreshStatus(false);

    if (isTauriRuntime()) {
      void listen('sam://extensions-updated', () => void refreshStatus(false)).then((fn) => {
        unlistenExt = fn;
      });
      void listen('sam://profile-extensions-detected', () => void refreshStatus(false)).then((fn) => {
        unlistenProf = fn;
      });
      void getCurrentWebview()
        .onDragDropEvent((event) => {
          const kind = event.payload.type;
          if (kind === 'enter' || kind === 'over') {
            dragHover = true;
          } else if (kind === 'leave') {
            dragHover = false;
          } else if (kind === 'drop') {
            dragHover = false;
            const paths = event.payload.paths ?? [];
            if (paths.length > 0) {
              void handleDroppedPaths(paths);
            }
          }
        })
        .then((fn) => {
          unlistenDrop = fn;
        });
    }

    return () => {
      if (unlistenExt) unlistenExt();
      if (unlistenProf) unlistenProf();
      if (unlistenDrop) unlistenDrop();
    };
  });

  function presentImportOutcome(outcome: ExtensionImportResultDto, actionTitle: string) {
    appStore.extensionsStatus = outcome.status;
    if (outcome.failures.length > 0) {
      const subtitle = `${outcome.imported_count} imported · ${outcome.failures.length} failed${outcome.skipped_duplicates > 0 ? ` · ${outcome.skipped_duplicates} duplicate(s)` : ''}`;
      appStore.openExtensionErrorModal(actionTitle, subtitle, outcome.failures);
    } else if (outcome.imported_count > 0) {
      appStore.pushToast(
        'success',
        `Imported ${outcome.imported_count} extension(s) — ${outcome.status.summary.active_dirs.length} active.`,
      );
    } else if (outcome.skipped_duplicates > 0) {
      appStore.pushToast('info', `Skipped ${outcome.skipped_duplicates} identical extension(s) already present.`);
    }
  }

  async function refreshStatus(showSummaryModalOnError = false) {
    busy = true;
    const data = await appStore.refreshExtensionsStatus();
    busy = false;
    if (!data) return;
    if (showSummaryModalOnError) {
      if (data.summary.failure_details.length > 0) {
        appStore.openExtensionErrorModal(
          'Extension Sync & Load Issues',
          `${data.summary.active_dirs.length} active · ${data.summary.failure_details.length} issue(s) found`,
          data.summary.failure_details,
        );
      } else {
        appStore.pushToast(
          'success',
          `Synced ${data.summary.active_dirs.length} active extension(s) (${data.summary.disabled_count} disabled, ${data.summary.downloaded_count} downloaded).`,
        );
      }
    }
  }

  async function importFiles() {
    busy = true;
    const res = await samApi.extensionsPickAndImportFiles();
    busy = false;
    if (res.ok && res.data) {
      presentImportOutcome(res.data, 'Extension Import Failed');
    } else if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed importing extension files.');
    }
  }

  async function importFolder() {
    busy = true;
    const res = await samApi.extensionsPickAndImportFolder();
    busy = false;
    if (res.ok && res.data) {
      presentImportOutcome(res.data, 'Unpacked Extension Folder Invalid');
    } else if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed importing extension folder.');
    }
  }

  async function handleDroppedPaths(paths: string[]) {
    busy = true;
    const res = await samApi.extensionsImportDroppedPaths(paths);
    busy = false;
    if (res.ok && res.data) {
      presentImportOutcome(res.data, 'Dropped Extension Import Failed');
    } else if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed importing dropped files.');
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
        appStore.pushToast('success', `Saved links and synced ${res.data.summary.active_dirs.length} active extension(s).`);
      }
    } else {
      appStore.openExtensionErrorModal('Invalid Extension Link Input', '0 imported · 1 failed', [
        {
          source_label: linkInput.trim().slice(0, 120),
          category: 'unsupported_file',
          message: res.error?.message ?? 'No valid Chrome Web Store or direct .crx links were detected.',
          hint: 'Paste full URLs like https://chromewebstore.google.com/detail/<name>/<32-char-id> or https://.../ext.crx.',
        },
      ]);
    }
  }

  async function toggleExtensionEnabled(key: string, next: boolean) {
    busy = true;
    const res = await samApi.extensionsSetEnabled(key, next);
    busy = false;
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      appStore.pushToast('info', next ? 'Extension enabled for Chromium launches.' : 'Extension disabled (kept on disk).');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating extension state.');
    }
  }

  async function removeExtension(item: InstalledExtensionRecordDto) {
    const ok = await appStore.requestConfirm({
      title: `Remove "${item.name}"?`,
      message: 'This deletes the extension source file/link from SAMData/Extensions/ and cleans its unpacked folder.',
      detail: item.source_label,
      confirmLabel: 'Remove Extension',
      tone: 'danger',
    });
    if (!ok) return;
    busy = true;
    const res = await samApi.extensionsRemove(item.key);
    busy = false;
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      appStore.pushToast('info', `Removed "${item.name}".`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed removing extension.');
    }
  }

  function inspectItemError(item: InstalledExtensionRecordDto) {
    const matching = status?.summary.failure_details.filter((f) => f.source_label === item.source_label) ?? [];
    appStore.openExtensionErrorModal(
      'Extension Load Issue',
      `${item.source_label} could not be loaded`,
      matching.length > 0
        ? matching
        : [
            {
              source_label: item.source_label,
              category: 'invalid_extension',
              message: item.detail ?? 'Unknown extension validation error.',
              hint: 'Re-import a valid .crx/.zip package or open SAMData/Extensions/ to inspect or remove this item.',
            },
          ],
    );
  }

  async function openExtensionsFolder() {
    const res = await samApi.extensionsOpenFolder();
    if (!res.ok) appStore.pushToast('error', res.error?.message ?? 'Failed opening Extensions folder.');
  }

  async function openItemFolder(path: string) {
    const res = await samApi.extensionsOpenItemFolder(path);
    if (!res.ok) appStore.pushToast('error', res.error?.message ?? 'Failed opening unpacked folder.');
  }

  async function pickCustomBrowser() {
    const res = await samApi.extensionsPickCustomBrowser();
    if (res.ok && res.data) {
      selectedBrowser = res.data.path;
      await refreshStatus(false);
      appStore.pushToast('success', `Selected custom browser: ${res.data.display_name}.`);
    } else if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed selecting custom Chromium executable.');
    }
  }

  async function clearCustomBrowser() {
    const res = await samApi.extensionsClearCustomBrowser();
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      selectedBrowser = '';
      appStore.pushToast('info', 'Reverted to automatic Chromium browser ranking.');
    }
  }

  async function toggleAutoImport() {
    const res = await samApi.systemSetConfigValue('browser.auto_import_profile_extensions', autoImport);
    if (res.ok) {
      appStore.pushToast('info', `Auto-promote profile extensions after exit: ${autoImport ? 'Enabled' : 'Disabled'}.`);
    }
  }

  async function toggleStorageSync() {
    const res = await samApi.systemSetConfigValue('browser.extension_storage_sync_enabled', storageSyncEnabled);
    if (res.ok) {
      appStore.pushToast('info', `Two-way extension storage sync: ${storageSyncEnabled ? 'Enabled' : 'Disabled'}.`);
    }
  }

  async function promoteProfiles(ids?: string[]) {
    busy = true;
    const res = await samApi.extensionsImportFromProfile(ids);
    busy = false;
    if (res.ok && res.data) {
      appStore.extensionsStatus = res.data;
      appStore.pushToast('success', `Promoted profile extension(s) — ${res.data.summary.active_dirs.length} active across all accounts.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed importing profile extensions.');
    }
  }
</script>

<section class="hub-view">
  <header class="hero">
    <div class="hero-left">
      <h1>Browser Extensions &amp; External Chromium</h1>
      <div class="kpi-row">
        <span class="kpi">{allItems.length} Total</span>
        <span class="kpi live">{activeCount} Active</span>
        {#if disabledCount > 0}
          <span class="kpi amber">{disabledCount} Disabled</span>
        {/if}
        {#if errorCount > 0}
          <button
            type="button"
            class="kpi crimson clickable"
            onclick={() =>
              appStore.openExtensionErrorModal(
                'Extension Load Issues',
                `${activeCount} active · ${errorCount} error(s)`,
                status?.summary.failure_details ?? [],
              )}
          >
            {errorCount} Error{errorCount > 1 ? 's' : ''} · Inspect
          </button>
        {/if}
        {#if effectiveBrowser}
          <span class="kpi accent" title={effectiveBrowser.support_note}>
            Browser: {effectiveBrowser.display_name}
          </span>
        {/if}
      </div>
    </div>

    <div class="hero-actions">
      <div class="mode-seg" role="group" aria-label="Layout Mode">
        <button type="button" class:active={viewMode === 'grid'} onclick={() => (viewMode = 'grid')}>Grid</button>
        <button type="button" class:active={viewMode === 'compact'} onclick={() => (viewMode = 'compact')}>Compact</button>
      </div>
      <button type="button" class="btn-cta" disabled={busy} onclick={importFiles}>+ Import Files</button>
      <button type="button" class="btn-glass" disabled={busy} onclick={importFolder}>Import Folder</button>
      <button type="button" class="btn-glass" disabled={busy} onclick={() => refreshStatus(true)}>
        {busy ? 'Syncing…' : 'Sync Now'}
      </button>
      <button type="button" class="btn-glass" onclick={openExtensionsFolder}>Open Folder</button>
    </div>
  </header>

  <div class="config-strip glass-card">
    <div class="config-grid">
      <div class="cfg-col">
        <span class="cfg-label">External Chromium Browser (Desktop)</span>
        <div class="browser-row">
          <select class="field-select" bind:value={selectedBrowser} aria-label="Select External Chromium Browser">
            <option value="">Auto-select best compatible ({browsers.length} detected)</option>
            {#each browsers as b (b.path)}
              <option value={b.path}>
                {b.is_custom ? '[Custom] ' : ''}{b.display_name} — {b.load_support === 'chrome137_cdp_fallback' ? 'Chrome 137+ CDP' : 'CLI Flags OK'}
              </option>
            {/each}
          </select>
          <button type="button" class="btn-glass compact" onclick={pickCustomBrowser}>Browse…</button>
          {#if status?.custom_browser_path}
            <button type="button" class="btn-glass compact" onclick={clearCustomBrowser}>Reset Auto</button>
          {/if}
        </div>
        {#if showChrome137Notice}
          <div class="c137-banner">
            <strong>Chrome 137+ Notice:</strong>
            {appStore.lastExtensionWarning ?? 'Branded Google Chrome 137+ removed --load-extension; SAM uses loopback CDP and recommends Edge, Brave, Chromium, or Chrome for Testing.'}
          </div>
        {/if}
      </div>

      <div class="cfg-col">
        <span class="cfg-label">Synchronization Settings</span>
        <label class="toggle-line">
          <input type="checkbox" bind:checked={autoImport} onchange={toggleAutoImport} />
          <span>Auto-promote newly installed profile extensions after browser exit</span>
        </label>
        <label class="toggle-line">
          <input type="checkbox" bind:checked={storageSyncEnabled} onchange={toggleStorageSync} />
          <span>Two-way extension storage sync (Local, Sync, IndexedDB)</span>
        </label>
      </div>
    </div>

    <div class="drop-and-links" class:drag-active={dragHover}>
      <div class="drop-hint">
        <strong>Drag &amp; Drop</strong> <code>.crx</code>, <code>.zip</code>, unpacked folders, or link lists anywhere on this window — validated before acceptance.
      </div>
      <div class="link-form">
        <input
          class="field-input"
          type="text"
          bind:value={linkInput}
          placeholder="Paste Chrome Web Store URL (chromewebstore.google.com/detail/...) or direct .crx link…"
          onkeydown={(e) => { if (e.key === 'Enter') void addLinksAndSync(); }}
        />
        <button type="button" class="btn-glass accent" disabled={busy} onclick={addLinksAndSync}>
          Add Links &amp; Sync
        </button>
      </div>
    </div>
  </div>

  <div class="toolbar">
    <input
      class="search-in"
      type="text"
      bind:value={searchQuery}
      placeholder="Search extensions by name, 32-char ID, filename, or description…"
    />
    <div class="filter-chips">
      {#each [
        ['all', `All (${allItems.length})`],
        ['active', `Active (${activeCount})`],
        ['disabled', `Disabled (${disabledCount})`],
        ['error', `Error (${errorCount})`],
        ['store', 'Web Store'],
        ['archive', 'CRX / ZIP'],
        ['unpacked', 'Unpacked'],
      ] as [id, label]}
        <button
          type="button"
          class="chip"
          class:active={activeFilter === id}
          onclick={() => (activeFilter = id as FilterChip)}
        >
          {label}
        </button>
      {/each}
    </div>
  </div>

  <div class="scroll-body">
    {#if filteredItems.length === 0}
      <div class="empty-card glass-card">
        <h3>{allItems.length === 0 ? 'No browser extensions installed yet' : 'No extensions match this filter'}</h3>
        <p>
          {allItems.length === 0
            ? 'Drag & drop .crx/.zip archives or unpacked folders here, click + Import Files, or paste a Chrome Web Store link above.'
            : 'Clear the search query or switch back to All to inspect all synchronized extensions.'}
        </p>
      </div>
    {:else}
      <div class="ext-grid" class:compact-list={viewMode === 'compact'}>
        {#each filteredItems as item (item.key)}
          <ExtensionCard
            {item}
            compact={viewMode === 'compact'}
            {busy}
            onToggleEnabled={toggleExtensionEnabled}
            onOpenFolder={openItemFolder}
            onRemove={removeExtension}
            onInspectError={inspectItemError}
          />
        {/each}
      </div>
    {/if}

    {#if profileCandidates.length > 0}
      <section class="profile-box glass-card">
        <div class="prof-head">
          <div>
            <h2>Profile-Installed Extensions ({profileCandidates.length})</h2>
            <p class="muted">Detected inside isolated Chromium profiles — promote to share across every account.</p>
          </div>
          <button type="button" class="btn-glass accent" disabled={busy} onclick={() => promoteProfiles()}>
            Import All ({profileCandidates.length})
          </button>
        </div>
        <div class="prof-grid">
          {#each profileCandidates as cand (cand.extension_id)}
            <div class="prof-card">
              <div class="prof-icon">
                {#if cand.icon_data_uri}
                  <img src={cand.icon_data_uri} alt={cand.name} />
                {:else}
                  <span>{cand.name.slice(0, 2).toUpperCase()}</span>
                {/if}
              </div>
              <div class="prof-meta">
                <strong>{cand.name} <span class="ver">v{cand.version}</span></strong>
                <code>{cand.extension_id}</code>
                <span class="muted">From {cand.profile_name}</span>
              </div>
              <button
                type="button"
                class="btn-glass compact accent"
                disabled={busy}
                onclick={() => promoteProfiles([cand.extension_id])}
              >
                Promote
              </button>
            </div>
          {/each}
        </div>
      </section>
    {/if}
  </div>
</section>

<style>
  .hub-view {
    height: 100%;
    padding: 20px 24px 22px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow: hidden;
  }

  .hero {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .hero-left { display: flex; flex-direction: column; gap: 7px; min-width: 0; }
  h1 { margin: 0; font-family: var(--font-display); font-size: 22px; font-weight: 760; letter-spacing: -0.025em; color: var(--ink-1); }

  .kpi-row { display: flex; flex-wrap: wrap; gap: 7px; align-items: center; }
  .kpi {
    font-size: 11.5px;
    font-weight: 650;
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--well);
    border: 1px solid var(--rim);
    color: var(--ink-2);
  }
  .kpi.live { background: var(--live-soft); border-color: var(--live-rim); color: var(--live); }
  .kpi.amber { background: var(--amber-soft); border-color: var(--amber-rim-mid); color: var(--amber); }
  .kpi.crimson { background: var(--crimson-soft); border-color: var(--crimson-rim-mid); color: var(--crimson); }
  .kpi.accent { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); }
  .kpi.clickable { cursor: pointer; }

  .hero-actions { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .mode-seg {
    display: inline-flex;
    padding: 3px;
    border-radius: 12px;
    background: var(--well);
    border: 1px solid var(--rim);
  }
  .mode-seg button {
    height: 30px;
    padding: 0 11px;
    border-radius: 9px;
    border: none;
    background: transparent;
    color: var(--ink-2);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .mode-seg button.active { background: var(--surface-hover); color: var(--ink-1); }

  .btn-cta {
    height: 36px;
    padding: 0 15px;
    border-radius: 11px;
    border: none;
    background: var(--ink-1);
    color: var(--bg-0);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn-glass {
    height: 36px;
    padding: 0 13px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn-glass:hover:not(:disabled) { background: var(--surface-hover); border-color: var(--rim-hover); }
  .btn-glass.compact { height: 34px; padding: 0 11px; font-size: 12px; }
  .btn-glass.accent { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); }
  button:disabled { opacity: 0.55; cursor: not-allowed; }

  .config-strip {
    padding: 14px 16px;
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    flex-shrink: 0;
  }

  .config-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    gap: 14px;
    align-items: start;
  }
  .cfg-col { display: flex; flex-direction: column; gap: 7px; min-width: 0; }
  .cfg-label { font-size: 11px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.05em; color: var(--ink-3); }
  .browser-row { display: flex; gap: 7px; align-items: center; }

  .field-select,
  .field-input,
  .search-in {
    height: 36px;
    padding: 0 12px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 12.5px;
    outline: none;
    min-width: 0;
  }
  .field-select { flex: 1; }
  .field-input { flex: 1; }
  .field-select:focus,
  .field-input:focus,
  .search-in:focus { border-color: var(--accent-rim); }

  .c137-banner {
    padding: 8px 10px;
    border-radius: 10px;
    background: var(--amber-soft);
    border: 1px solid var(--amber-rim-mid);
    color: var(--amber);
    font-size: 11.5px;
    line-height: 1.4;
  }

  .toggle-line {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--ink-1);
    cursor: pointer;
  }
  .toggle-line input { accent-color: var(--accent); width: 15px; height: 15px; flex-shrink: 0; }

  .drop-and-links {
    padding: 10px 12px;
    border-radius: 13px;
    border: 1px dashed var(--rim-hover);
    background: var(--well);
    display: flex;
    flex-direction: column;
    gap: 8px;
    transition: border-color 140ms ease, background 140ms ease;
  }
  .drop-and-links.drag-active {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .drop-hint { font-size: 12px; color: var(--ink-2); }
  .drop-hint code { font-family: var(--font-mono); font-size: 11px; color: var(--accent); }
  .link-form { display: flex; gap: 8px; align-items: center; }

  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: center;
    flex-shrink: 0;
  }
  .search-in { flex: 1 1 260px; }
  .filter-chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip {
    height: 30px;
    padding: 0 11px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-2);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .chip.active { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); }

  .scroll-body {
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 16px;
    padding-right: 4px;
  }

  .ext-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 310px), 1fr));
    gap: 13px;
  }
  .ext-grid.compact-list {
    grid-template-columns: 1fr;
    gap: 8px;
  }

  .empty-card {
    padding: 32px 24px;
    text-align: center;
    border-radius: 18px;
  }
  .empty-card h3 { margin: 0 0 6px; font-size: 16px; color: var(--ink-1); }
  .empty-card p { margin: 0; font-size: 13px; color: var(--ink-2); }

  .profile-box {
    padding: 15px 16px;
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .prof-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    flex-wrap: wrap;
  }
  .prof-head h2 { margin: 0; font-size: 15px; }
  .muted { margin: 2px 0 0; font-size: 12px; color: var(--ink-2); }

  .prof-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 320px), 1fr));
    gap: 10px;
  }
  .prof-card {
    padding: 10px 12px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .prof-icon {
    width: 36px;
    height: 36px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--rim);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    font-size: 12px;
    font-weight: 700;
    color: var(--accent);
  }
  .prof-icon img { width: 28px; height: 28px; object-fit: contain; border-radius: 6px; }
  .prof-meta { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 2px; }
  .prof-meta strong { font-size: 12.5px; color: var(--ink-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .prof-meta .ver { font-weight: 500; color: var(--ink-3); font-family: var(--font-mono); font-size: 11px; }
  .prof-meta code { font-size: 10.5px; color: var(--ink-3); font-family: var(--font-mono); overflow: hidden; text-overflow: ellipsis; }

  @media (max-width: 1080px) {
    .hub-view { padding: 14px 16px; }
    .config-grid { grid-template-columns: 1fr; }
    .link-form { flex-wrap: wrap; }
  }
</style>
