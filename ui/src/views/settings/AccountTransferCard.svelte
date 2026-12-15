<!--
  Settings card for 6-format portable Account Export & Import organized into two 3-button rows:
  Row 1 (Plain / Document): .tsv, .docx, .json
  Row 2 (Compressed Archives): .zip, .tar.gz, .zstd
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-15): Update export subtitle to reflect native Save File location picker support across all 5 OSes (Windows, macOS, Linux, Android SAF, iOS Files).
  - 1.0.3 (2026-12-15): Support native iOS/Android 6-format account import via file input -> vaultImportAccountsBytes, hide desktop-only Open Exports Folder button on mobile, and use 2-column format grid below 480px.
  - 1.0.2 (2026-12-14): Remove unused code CSS selector for zero-warning svelte-check.
  - 1.0.1 (2026-12-14): Invoke native OS Save As and Open File dialogs directly via Rust commands for all 6 Export and Import buttons.
  - 1.0.0 (2026-12-14): Initial AccountTransferCard with 2x3 button layout, Export/Import mode switch, native OS file picker, and Exports folder launcher.
-->
<script lang="ts">
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  interface FormatSpec {
    id: 'tsv' | 'docx' | 'json' | 'zip' | 'tar.gz' | 'zstd';
    extLabel: string;
    subtitle: string;
  }

  const PLAIN_FORMATS: FormatSpec[] = [
    { id: 'tsv', extLabel: '.tsv', subtitle: 'Tab-Separated' },
    { id: 'docx', extLabel: '.docx', subtitle: 'Word Table' },
    { id: 'json', extLabel: '.json', subtitle: 'SAM JSON' },
  ];

  const ARCHIVE_FORMATS: FormatSpec[] = [
    { id: 'zip', extLabel: '.zip', subtitle: 'ZIP Bundle' },
    { id: 'tar.gz', extLabel: '.tar.gz', subtitle: 'GZIP TAR' },
    { id: 'zstd', extLabel: '.zstd', subtitle: 'Zstandard' },
  ];

  let mode = $state<'export' | 'import'>('export');
  let includePasswords = $state(true);
  let includeCookies = $state(true);
  let busy = $state(false);
  let lastResult = $state('');
  let pendingMobileFormat = $state<FormatSpec | null>(null);
  let mobileFileInput = $state<HTMLInputElement | null>(null);

  function formatBytes(n: number): string {
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / (1024 * 1024)).toFixed(2)} MB`;
  }

  async function ensureUnlocked(): Promise<boolean> {
    if (appStore.vaultStatus.unlocked) return true;
    const res = await samApi.vaultUnlockOrCreate();
    if (res.ok && res.data) {
      appStore.vaultStatus = res.data;
      await appStore.refreshAccounts();
      return true;
    }
    appStore.pushToast('warn', 'Unlock your vault in Accounts Deck first.');
    return false;
  }

  async function handleFormatClick(fmt: FormatSpec) {
    if (!(await ensureUnlocked())) return;
    busy = true;
    lastResult = '';
    try {
      if (mode === 'export') {
        const res = await samApi.vaultExportAccountsWithDialog(fmt.id, includePasswords, includeCookies);
        if (!res.ok) {
          appStore.pushToast('error', res.error?.message ?? `Failed exporting ${fmt.extLabel}.`);
          return;
        }
        if (!res.data) {
          // User cancelled the Save As dialog cleanly.
          return;
        }
        lastResult = `Saved ${res.data.account_count} account(s) -> ${res.data.file_path} (${formatBytes(res.data.size_bytes)})`;
        appStore.pushToast('success', `Exported ${res.data.account_count} account(s) to ${res.data.file_name}.`);
        await appStore.refreshLogs();
      } else {
        if (deviceProfile.isNativeMobile) {
          pendingMobileFormat = fmt;
          busy = false;
          mobileFileInput?.click();
          return;
        }
        const res = await samApi.vaultImportAccountsWithDialog(fmt.id);
        if (!res.ok) {
          appStore.pushToast('error', res.error?.message ?? `Failed importing ${fmt.extLabel}.`);
          return;
        }
        if (!res.data) {
          // User cancelled the Open File dialog cleanly.
          return;
        }
        await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);
        lastResult = `Imported ${res.data.imported_count} account(s) from ${res.data.file_name} (.${res.data.format}).`;
        appStore.pushToast('success', lastResult);
      }
    } finally {
      busy = false;
    }
  }

  async function handleMobileFilePicked(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    const fmt = pendingMobileFormat;
    input.value = '';
    pendingMobileFormat = null;
    if (!file || !fmt) return;
    busy = true;
    try {
      const buf = new Uint8Array(await file.arrayBuffer());
      const res = await samApi.vaultImportAccountsBytes(fmt.id, file.name, Array.from(buf));
      if (res.ok && res.data) {
        await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);
        lastResult = `Imported ${res.data.imported_count} account(s) from ${res.data.file_name} (.${res.data.format}).`;
        appStore.pushToast('success', lastResult);
      } else {
        appStore.pushToast('error', res.error?.message ?? `Failed importing ${fmt.extLabel}.`);
      }
    } finally {
      busy = false;
    }
  }

  async function openExportsDir() {
    const res = await samApi.systemOpenExportsFolder();
    if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Could not open Exports folder.');
    }
  }
</script>

<article class="card transfer-card">
  <div class="card-head">
    <div>
      <h2>Account Export &amp; Import</h2>
      <p class="muted">
        {mode === 'export'
          ? 'Choose any format below to open your OS Save File picker (Windows, macOS, Linux, Android Files, or iOS Files) and pick where to save.'
          : 'Choose any format below to open the file picker and import accounts into your encrypted vault.'}
      </p>
    </div>
    <div class="mode-switch" role="tablist">
      <button type="button" class:active={mode === 'export'} onclick={() => (mode = 'export')}>
        Export
      </button>
      <button type="button" class:active={mode === 'import'} onclick={() => (mode = 'import')}>
        Import
      </button>
    </div>
  </div>

  {#if mode === 'export'}
    <div class="opt-row">
      <label class="toggle-row">
        <input type="checkbox" bind:checked={includePasswords} />
        <span>Include Passwords (UserPass)</span>
      </label>
      <label class="toggle-row">
        <input type="checkbox" bind:checked={includeCookies} />
        <span>Include Cookies</span>
      </label>
    </div>
  {/if}

  <div class="format-section">
    <span class="row-label">Documents &amp; Data</span>
    <div class="fmt-grid">
      {#each PLAIN_FORMATS as fmt (fmt.id)}
        <button
          type="button"
          class="fmt-btn"
          disabled={busy}
          onclick={() => handleFormatClick(fmt)}
        >
          <span class="fmt-ext">{mode === 'export' ? 'Export' : 'Import'} {fmt.extLabel}</span>
          <span class="fmt-sub">{fmt.subtitle}</span>
        </button>
      {/each}
    </div>
  </div>

  <div class="format-section">
    <span class="row-label">Compressed Archives</span>
    <div class="fmt-grid">
      {#each ARCHIVE_FORMATS as fmt (fmt.id)}
        <button
          type="button"
          class="fmt-btn archive"
          disabled={busy}
          onclick={() => handleFormatClick(fmt)}
        >
          <span class="fmt-ext">{mode === 'export' ? 'Export' : 'Import'} {fmt.extLabel}</span>
          <span class="fmt-sub">{fmt.subtitle}</span>
        </button>
      {/each}
    </div>
  </div>

  <input
    bind:this={mobileFileInput}
    type="file"
    class="hidden-file"
    accept=".tsv,.docx,.json,.zip,.gz,.tgz,.zstd,.zst,*/*"
    onchange={handleMobileFilePicked}
  />

  <div class="card-foot">
    {#if !deviceProfile.isNativeMobile}
      <button type="button" class="btn ghost" onclick={openExportsDir}>Open Default Exports Folder</button>
    {/if}
    {#if lastResult}
      <span class="status-ok">{lastResult}</span>
    {/if}
  </div>
</article>

<style>
  .card { background: var(--sam-surface); border: 1px solid var(--sam-border); border-radius: var(--sam-radius-md); padding: 20px; display: flex; flex-direction: column; gap: 12px; }
  .transfer-card { grid-column: 1 / -1; }
  .card-head { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .card h2 { margin: 0 0 4px; font-size: 15px; }
  .muted { margin: 0; color: var(--sam-muted); font-size: 12.5px; }

  .mode-switch { display: inline-flex; padding: 3px; border-radius: 10px; background: var(--sam-bg); border: 1px solid var(--sam-border-strong); gap: 3px; }
  .mode-switch button { height: 28px; padding: 0 14px; border-radius: 7px; border: none; background: transparent; color: var(--sam-muted); font-size: 12px; font-weight: 600; cursor: pointer; }
  .mode-switch button.active { background: var(--sam-blue); color: #050608; }

  .opt-row { display: flex; flex-wrap: wrap; gap: 16px; }
  .toggle-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; cursor: pointer; color: var(--sam-muted); }

  .format-section { display: flex; flex-direction: column; gap: 6px; }
  .row-label { font-size: 11px; font-weight: 600; text-transform: uppercase; letter-spacing: 0.05em; color: var(--sam-dim); }
  .fmt-grid { display: grid; grid-template-columns: repeat(3, 1fr); gap: 10px; }

  .fmt-btn {
    padding: 12px 10px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(127, 178, 255, 0.06);
    color: var(--sam-ink);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 3px;
    cursor: pointer;
    transition: all 0.15s ease;
  }
  .fmt-btn.archive {
    background: rgba(199, 184, 255, 0.06);
    border-color: rgba(199, 184, 255, 0.28);
  }
  .fmt-btn:hover:not(:disabled) {
    border-color: var(--sam-blue);
    background: rgba(127, 178, 255, 0.16);
    transform: translateY(-1px);
  }
  .fmt-btn.archive:hover:not(:disabled) {
    border-color: var(--sam-purple);
    background: rgba(199, 184, 255, 0.16);
  }
  .fmt-btn:disabled { opacity: 0.5; cursor: not-allowed; }
  .fmt-ext { font-size: 13px; font-weight: 700; }
  .fmt-sub { font-size: 11px; color: var(--sam-muted); }

  .card-foot { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 10px; }
  .btn { height: 34px; padding: 0 14px; border-radius: var(--sam-radius-sm); border: 1px solid var(--sam-border); font-size: 12.5px; font-weight: 600; cursor: pointer; }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  .status-ok { font-size: 12px; color: var(--sam-green); word-break: break-word; }
  .hidden-file { display: none; }

  @media (max-width: 480px) {
    .fmt-grid { grid-template-columns: repeat(2, 1fr); gap: 8px; }
  }
</style>
