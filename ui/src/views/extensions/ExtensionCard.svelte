<!--
  Strata Liquid Glass Extension Card modeled after AccountsDeckView cards:
  real manifest icon (or glass monogram), optical status rim (Active / Disabled Amber / Error Crimson),
  32-char ID with 1-click copy, Enable/Disable toggle, Open Folder, View Error, and Remove.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-16): Initial ExtensionCard for Desktop ExtensionsHubView.
-->
<script lang="ts">
  import type { InstalledExtensionRecordDto } from '../../lib/api/tauri-client';
  import { copyTextToClipboard } from '../../lib/utils/clipboard';
  import { appStore } from '../../lib/stores/app-state.svelte';

  let {
    item,
    compact = false,
    busy = false,
    onToggleEnabled,
    onOpenFolder,
    onRemove,
    onInspectError,
  }: {
    item: InstalledExtensionRecordDto;
    compact?: boolean;
    busy?: boolean;
    onToggleEnabled: (key: string, next: boolean) => void;
    onOpenFolder: (path: string) => void;
    onRemove: (item: InstalledExtensionRecordDto) => void;
    onInspectError: (item: InstalledExtensionRecordDto) => void;
  } = $props();

  const rimClass = $derived(
    item.status === 'error'
      ? 'status-crimson'
      : item.status === 'disabled'
        ? 'status-amber'
        : '',
  );

  const initials = $derived(
    item.name
      .replace(/[^a-zA-Z0-9\s]/g, ' ')
      .trim()
      .split(/\s+/)
      .slice(0, 2)
      .map((p) => p[0]?.toUpperCase() ?? '')
      .join('') || 'EX',
  );

  const sourceBadge = $derived.by(() => {
    switch (item.source_kind) {
      case 'archive_crx': return 'CRX';
      case 'archive_zip': return 'ZIP';
      case 'store_link': return 'Web Store';
      case 'direct_crx_link': return 'Direct CRX';
      default: return 'Unpacked';
    }
  });

  const statusText = $derived(
    item.status === 'active'
      ? 'Active'
      : item.status === 'disabled'
        ? 'Disabled'
        : item.status === 'error'
          ? 'Error'
          : 'Duplicate',
  );

  async function copyIdentifier() {
    const val = item.store_id ?? item.source_label;
    await copyTextToClipboard(val);
    appStore.pushToast('info', `Copied ${item.store_id ? 'Extension ID' : 'source label'} to clipboard.`);
  }
</script>

<article class="ext-card glass-card {rimClass}" class:compact>
  <div class="card-head">
    <div class="icon-frame" class:is-error={item.status === 'error'} class:is-disabled={item.status === 'disabled'}>
      {#if item.icon_data_uri}
        <img src={item.icon_data_uri} alt={item.name} decoding="async" />
      {:else}
        <span class="monogram">{initials}</span>
      {/if}
      <span
        class="status-dot"
        class:live={item.status === 'active'}
        class:amber={item.status === 'disabled'}
        class:crimson={item.status === 'error'}
      ></span>
    </div>

    <div class="title-col">
      <div class="title-row">
        <strong class="ext-name" title={item.name}>{item.name}</strong>
        <span class="status-pill" data-status={item.status}>{statusText}</span>
      </div>
      <div class="meta-pills">
        {#if item.version}
          <span class="meta-chip">v{item.version}</span>
        {/if}
        {#if item.manifest_version > 0}
          <span class="meta-chip accent">MV{item.manifest_version}</span>
        {/if}
        <span class="meta-chip">{sourceBadge}</span>
      </div>
    </div>
  </div>

  {#if !compact && item.description}
    <p class="ext-desc">{item.description}</p>
  {/if}

  {#if item.status === 'error' && item.detail}
    <p class="ext-err-line">{item.detail}</p>
  {/if}

  <div class="id-bar">
    {#if item.store_id}
      <span class="id-label">ID</span>
      <code class="id-code" title={item.store_id}>{item.store_id}</code>
    {:else}
      <span class="id-label">SRC</span>
      <code class="id-code" title={item.source_label}>{item.source_label}</code>
    {/if}
    <button type="button" class="copy-mini" onclick={copyIdentifier} title="Copy ID or source">Copy</button>
  </div>

  <div class="card-actions">
    {#if item.status === 'active' || item.status === 'disabled'}
      <button
        type="button"
        class="act-btn"
        class:toggle-on={item.enabled}
        disabled={busy}
        onclick={() => onToggleEnabled(item.key, !item.enabled)}
      >
        {item.enabled ? 'Enabled' : 'Disabled'}
      </button>
    {/if}
    {#if item.status === 'error'}
      <button type="button" class="act-btn danger-soft" onclick={() => onInspectError(item)}>
        View Error
      </button>
    {/if}
    {#if item.unpacked_dir}
      <button type="button" class="act-btn" onclick={() => onOpenFolder(item.unpacked_dir!)}>
        Open Folder
      </button>
    {/if}
    <button
      type="button"
      class="act-btn danger-ghost"
      disabled={busy}
      onclick={() => onRemove(item)}
    >
      Remove
    </button>
  </div>
</article>

<style>
  .ext-card {
    padding: 15px 16px;
    border-radius: 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .ext-card.compact {
    flex-direction: row;
    align-items: center;
    flex-wrap: wrap;
    gap: 10px 14px;
    padding: 11px 14px;
  }
  .ext-card.compact .card-head { flex: 1 1 240px; }
  .ext-card.compact .id-bar { flex: 0 1 240px; }
  .ext-card.compact .card-actions { flex-shrink: 0; }

  .card-head {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .icon-frame {
    position: relative;
    width: 44px;
    height: 44px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: grid;
    place-items: center;
    flex-shrink: 0;
    overflow: visible;
  }
  .icon-frame img {
    width: 34px;
    height: 34px;
    object-fit: contain;
    border-radius: 8px;
  }
  .icon-frame.is-disabled { border-color: var(--amber-rim-mid); }
  .icon-frame.is-error { border-color: var(--crimson-rim-mid); }

  .monogram {
    font-family: var(--font-display);
    font-size: 14px;
    font-weight: 700;
    color: var(--accent);
  }

  .status-dot {
    position: absolute;
    right: -3px;
    bottom: -3px;
    width: 11px;
    height: 11px;
    border-radius: 50%;
    border: 2px solid var(--bg-1, #0d111a);
    background: var(--ink-3);
  }
  .status-dot.live { background: var(--live); }
  .status-dot.amber { background: var(--amber); }
  .status-dot.crimson { background: var(--crimson); }

  .title-col {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .title-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .ext-name {
    font-size: 14px;
    font-weight: 680;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .status-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 999px;
    white-space: nowrap;
    flex-shrink: 0;
    background: var(--well);
    color: var(--ink-2);
    border: 1px solid var(--rim);
  }
  .status-pill[data-status='active'] { background: var(--live-soft); color: var(--live); border-color: var(--live-rim); }
  .status-pill[data-status='disabled'] { background: var(--amber-soft); color: var(--amber); border-color: var(--amber-rim-mid); }
  .status-pill[data-status='error'] { background: var(--crimson-soft); color: var(--crimson); border-color: var(--crimson-rim-mid); }

  .meta-pills { display: flex; flex-wrap: wrap; gap: 5px; }
  .meta-chip {
    font-size: 11px;
    font-family: var(--font-mono);
    padding: 2px 7px;
    border-radius: 7px;
    background: var(--well);
    border: 1px solid var(--rim);
    color: var(--ink-2);
  }
  .meta-chip.accent { color: var(--accent); background: var(--accent-soft); border-color: var(--accent-rim); }

  .ext-desc {
    margin: 0;
    font-size: 12px;
    color: var(--ink-2);
    line-height: 1.45;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .ext-err-line {
    margin: 0;
    font-size: 11.5px;
    color: var(--crimson);
    line-height: 1.4;
    word-break: break-word;
  }

  .id-bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    border-radius: 10px;
    background: var(--well);
    border: 1px solid var(--rim);
    min-width: 0;
  }
  .id-label {
    font-size: 10px;
    font-weight: 700;
    color: var(--ink-3);
    letter-spacing: 0.04em;
    flex-shrink: 0;
  }
  .id-code {
    flex: 1;
    min-width: 0;
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--ink-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .copy-mini {
    height: 22px;
    padding: 0 8px;
    border-radius: 7px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 10.5px;
    font-weight: 600;
    cursor: pointer;
    flex-shrink: 0;
  }
  .copy-mini:hover { background: var(--surface-hover); border-color: var(--rim-hover); }

  .card-actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    margin-top: auto;
  }

  .act-btn {
    height: 30px;
    padding: 0 11px;
    border-radius: 9px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .act-btn:hover:not(:disabled) { background: var(--surface-hover); border-color: var(--rim-hover); }
  .act-btn:disabled { opacity: 0.55; cursor: not-allowed; }
  .act-btn.toggle-on { background: var(--live-soft); border-color: var(--live-rim); color: var(--live); }
  .act-btn.danger-soft { background: var(--crimson-soft); border-color: var(--crimson-rim-mid); color: var(--crimson); }
  .act-btn.danger-ghost { color: var(--crimson); margin-left: auto; }
  .act-btn.danger-ghost:hover:not(:disabled) { background: var(--crimson-soft); border-color: var(--crimson-rim-mid); }
</style>
