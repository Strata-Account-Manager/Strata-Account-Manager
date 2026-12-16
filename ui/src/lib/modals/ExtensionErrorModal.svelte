<!--
  Three-tier Strata Liquid Glass modal reporting Browser Extension import, validation, sync, or load failures.
  Pinned Header (Crimson Liquid Rim) + independently scrollable Body + pinned Footer (never clips buttons).
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Add tabindex="-1" on dialog container for WCAG/Svelte a11y compliance.
  - 1.0.0 (2026-12-16): Initial ExtensionErrorModal with category badges, remediation tips, copy details, and 3-theme responsive layout.
-->
<script lang="ts">
  import { samApi, type ExtensionErrorCategory } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { copyTextToClipboard } from '../utils/clipboard';

  let copied = $state(false);
  const payload = $derived(appStore.extensionErrorModal);

  function categoryBadge(cat: ExtensionErrorCategory): string {
    switch (cat) {
      case 'corrupted_archive': return 'Corrupted Archive';
      case 'missing_manifest': return 'Missing manifest.json';
      case 'invalid_extension': return 'Not a Valid Extension';
      case 'download_failed': return 'Download Failed';
      case 'unsupported_file': return 'Unsupported File';
      case 'load_blocked': return 'Load Blocked';
      default: return 'I/O Error';
    }
  }

  function closeModal() {
    copied = false;
    appStore.closeExtensionErrorModal();
  }

  async function copyDetails() {
    if (!payload) return;
    const text = [
      `${payload.title} — ${payload.subtitle}`,
      ...payload.failures.map(
        (f, idx) => `${idx + 1}. [${categoryBadge(f.category)}] ${f.source_label}\n   Reason: ${f.message}\n   Tip: ${f.hint}`,
      ),
    ].join('\n\n');
    await copyTextToClipboard(text);
    copied = true;
    appStore.pushToast('info', 'Copied extension error report to clipboard.');
    setTimeout(() => { copied = false; }, 1800);
  }

  async function openExtensionsFolder() {
    const res = await samApi.extensionsOpenFolder();
    if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed opening SAMData/Extensions folder.');
    }
  }
</script>

{#if payload}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="overlay" onclick={closeModal}>
    <div
      class="modal glass-modal status-crimson"
      role="dialog"
      tabindex="-1"
      aria-modal="true"
      aria-labelledby="ext-err-title"
      onclick={(e) => e.stopPropagation()}
    >
      <header class="modal-head">
        <div class="head-left">
          <div class="warn-orb" aria-hidden="true">!</div>
          <div class="head-copy">
            <h2 id="ext-err-title">{payload.title}</h2>
            <p class="subtitle">{payload.subtitle}</p>
          </div>
        </div>
        <button type="button" class="icon-close" onclick={closeModal} aria-label="Close modal">✕</button>
      </header>

      <div class="modal-body">
        {#each payload.failures as fail, idx (`${fail.source_label}-${idx}`)}
          <article class="fail-card">
            <div class="fail-top">
              <strong class="src-name" title={fail.source_label}>{fail.source_label}</strong>
              <span class="cat-badge" data-cat={fail.category}>{categoryBadge(fail.category)}</span>
            </div>
            <p class="fail-msg">{fail.message}</p>
            <p class="fail-hint"><strong>Tip:</strong> {fail.hint}</p>
          </article>
        {/each}
      </div>

      <footer class="modal-foot">
        <button type="button" class="btn-ghost" onclick={copyDetails}>
          {copied ? '✓ Copied Details' : 'Copy Error Details'}
        </button>
        <button type="button" class="btn-ghost" onclick={openExtensionsFolder}>
          Open Extensions Folder
        </button>
        <button type="button" class="btn-cta" onclick={closeModal}>Close</button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    z-index: 160;
    background: rgba(5, 7, 12, 0.68);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
  }

  .modal {
    width: min(620px, 100%);
    max-height: calc(100vh - 32px);
    border-radius: 22px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    color: var(--ink-1);
    box-shadow: 0 24px 60px rgba(0, 0, 0, 0.45);
  }

  .modal-head {
    flex-shrink: 0;
    padding: 18px 20px 14px;
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
    border-bottom: 1px solid var(--rim);
  }

  .head-left { display: flex; align-items: flex-start; gap: 12px; min-width: 0; }
  .warn-orb {
    width: 38px;
    height: 38px;
    border-radius: 12px;
    flex-shrink: 0;
    display: grid;
    place-items: center;
    font-size: 18px;
    font-weight: 800;
    color: var(--crimson);
    background: var(--crimson-soft);
    border: 1px solid var(--crimson-rim-mid);
  }
  .head-copy { min-width: 0; }
  h2 { margin: 0; font-size: 16.5px; font-weight: 700; color: var(--ink-1); }
  .subtitle { margin: 3px 0 0; font-size: 12.5px; color: var(--ink-2); }

  .icon-close {
    width: 32px;
    height: 32px;
    border-radius: 10px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-2);
    font-size: 14px;
    cursor: pointer;
    flex-shrink: 0;
  }
  .icon-close:hover { background: var(--surface-hover); color: var(--ink-1); }

  .modal-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .fail-card {
    padding: 12px 14px;
    border-radius: 14px;
    background: var(--well);
    border: 1px solid var(--crimson-rim-soft, var(--rim));
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .fail-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .src-name {
    font-size: 13px;
    font-weight: 650;
    color: var(--ink-1);
    word-break: break-all;
    flex: 1 1 200px;
  }

  .cat-badge {
    font-size: 11px;
    font-weight: 700;
    padding: 3px 9px;
    border-radius: 999px;
    white-space: nowrap;
    background: var(--crimson-soft);
    color: var(--crimson);
    border: 1px solid var(--crimson-rim-mid);
  }
  .cat-badge[data-cat='load_blocked'],
  .cat-badge[data-cat='unsupported_file'] {
    background: var(--amber-soft);
    color: var(--amber);
    border-color: var(--amber-rim-mid);
  }

  .fail-msg {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.45;
    color: var(--ink-1);
    word-break: break-word;
  }

  .fail-hint {
    margin: 0;
    font-size: 12px;
    line-height: 1.45;
    color: var(--ink-2);
  }
  .fail-hint strong { color: var(--accent); }

  .modal-foot {
    flex-shrink: 0;
    padding: 14px 20px;
    border-top: 1px solid var(--rim);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    flex-wrap: wrap;
    background: var(--well);
  }

  .btn-ghost {
    height: 36px;
    padding: 0 14px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn-ghost:hover { background: var(--surface-hover); border-color: var(--rim-hover); }

  .btn-cta {
    height: 36px;
    padding: 0 18px;
    border-radius: 11px;
    border: none;
    background: var(--ink-1);
    color: var(--bg-0);
    font-size: 12.5px;
    font-weight: 700;
    cursor: pointer;
    white-space: nowrap;
  }
</style>
