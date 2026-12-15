<!--
  One-time-per-version Update Available Popup styled in Strata Liquid Glass (100% English).
  Strictly 2 action buttons: Cancel (dismisses permanently for this version) and Update (opens GitHub Release).
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-15): Initial UpdateAvailableModal with 3-tier glass frame and strictly Cancel / Update buttons.
-->
<script lang="ts">
  import { appStore } from '../stores/app-state.svelte';
</script>

{#if appStore.updatePopupVisible && appStore.updateNotice?.update_available}
  {@const notice = appStore.updateNotice}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={() => appStore.dismissUpdatePopup()}
  >
    <div
      class="modal-shell glass-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="update-modal-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') appStore.dismissUpdatePopup();
      }}
    >
      <header class="modal-head">
        <div class="badge-row">
          <span class="update-pill">New Release Available</span>
          <span class="ver-compare">v{notice.current_version} → <strong>v{notice.latest_version}</strong></span>
        </div>
        <h2 id="update-modal-title">A newer version of Strata Account Manager is available</h2>
      </header>

      <div class="modal-body">
        <p class="lead">
          Update to <strong>v{notice.latest_version}</strong> to receive the latest bug fixes,
          security improvements, and new features from the SAM team.
        </p>

        {#if notice.summary}
          <div class="notes-card">
            <span class="notes-label">Release Highlights</span>
            <p>{notice.summary}</p>
          </div>
        {/if}

        <p class="hint">
          Selecting <strong>Update</strong> opens the official GitHub Release page so you can download
          the verified package for your operating system. Selecting <strong>Cancel</strong> dismisses this
          notice for v{notice.latest_version}.
        </p>
      </div>

      <footer class="modal-foot">
        <button
          type="button"
          class="btn-cancel"
          onclick={() => appStore.dismissUpdatePopup()}
        >
          Cancel
        </button>
        <button
          type="button"
          class="btn-cta"
          onclick={() => appStore.openUpdateRelease()}
        >
          Update
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 170;
    background: rgba(5, 7, 12, 0.68);
    backdrop-filter: blur(10px);
    -webkit-backdrop-filter: blur(10px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
  }

  .modal-shell {
    width: min(460px, calc(100vw - 32px));
    max-height: calc(100dvh - 32px);
    border-radius: 22px;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .modal-head {
    flex-shrink: 0;
    padding: 18px 20px 14px;
    border-bottom: 1px solid var(--rim);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .badge-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    flex-wrap: wrap;
  }

  .update-pill {
    font-size: 11px;
    font-weight: 700;
    padding: 3px 10px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-rim);
    color: var(--accent);
  }

  .ver-compare {
    font-family: var(--font-mono, ui-monospace, monospace);
    font-size: 12px;
    color: var(--ink-2);
  }
  .ver-compare strong {
    color: var(--live, #34d399);
  }

  .modal-head h2 {
    margin: 0;
    font-size: 16.5px;
    font-weight: 700;
    letter-spacing: -0.02em;
    line-height: 1.32;
    color: var(--ink-1);
  }

  .modal-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .lead {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--ink-1);
  }

  .notes-card {
    padding: 12px 14px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }

  .notes-label {
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: var(--ink-3);
  }

  .notes-card p {
    margin: 0;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--ink-2);
  }

  .hint {
    margin: 0;
    font-size: 12px;
    line-height: 1.48;
    color: var(--ink-3);
  }

  .modal-foot {
    flex-shrink: 0;
    padding: 14px 20px;
    border-top: 1px solid var(--rim);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
  }

  .btn-cancel {
    height: 38px;
    min-width: 96px;
    padding: 0 16px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 13px;
    font-weight: 560;
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }
  .btn-cancel:hover {
    background: var(--surface-hover);
    border-color: var(--rim-hover);
  }
</style>
