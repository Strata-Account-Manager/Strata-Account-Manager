<!--
  Reusable native SAM confirmation dialog (centered modal on Desktop, slide-up bottom sheet on Mobile)
  used for Unpair, Unpair All, Confirm Peer Disconnect, Delete Accounts, and destructive actions across all 5 OSes.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.3 (2026-12-15): Adopt Strata Liquid Glass frosted modal surface (.glass-modal) across all 3 themes.
  - 1.0.2 (2026-12-15): Enforce max-height scrollable viewport clamping so confirmation dialogs never clip on short screens.
  - 1.0.1 (2026-12-15): Use theme-aware surface variable instead of hardcoded dark hex for Clean Light theme compatibility.
  - 1.0.0 (2026-12-15): Initial ConfirmActionModal with full keyboard Escape support and touch-friendly Mobile bottom-sheet presentation.
-->
<script lang="ts">
  import { appStore } from '../stores/app-state.svelte';
</script>

{#if appStore.confirmDialog}
  {@const dlg = appStore.confirmDialog}
  <div
    class="backdrop"
    role="presentation"
    onclick={() => appStore.resolveConfirm(false)}
  >
    <div
      class="modal glass-modal"
      role="alertdialog"
      aria-modal="true"
      aria-labelledby="sam-confirm-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') appStore.resolveConfirm(false);
      }}
    >
      <div class="grabber" aria-hidden="true"></div>
      <div class="head">
        <span class="badge {dlg.tone}">
          {dlg.tone === 'danger' ? 'CONFIRM ACTION' : dlg.tone === 'warn' ? 'CONFIRMATION' : 'CONFIRM'}
        </span>
        <h2 id="sam-confirm-title">{dlg.title}</h2>
      </div>
      <p class="body">{dlg.message}</p>
      {#if dlg.detail}
        <div class="detail">{dlg.detail}</div>
      {/if}
      <div class="actions">
        <button type="button" class="btn ghost" onclick={() => appStore.resolveConfirm(false)}>
          {dlg.cancelLabel ?? 'Cancel'}
        </button>
        <button
          type="button"
          class="btn {dlg.tone}"
          onclick={() => appStore.resolveConfirm(true)}
        >
          {dlg.confirmLabel ?? 'Confirm'}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 140;
    background: rgba(5, 6, 8, 0.72);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
  }

  .modal {
    width: 100%;
    max-width: 440px;
    max-height: min(90dvh, calc(100dvh - 24px));
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border: 1px solid var(--sam-border-strong);
    border-radius: 20px;
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
    box-shadow: 0 24px 64px rgba(0, 0, 0, 0.55);
  }

  .grabber {
    display: none;
  }

  .head {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .badge {
    align-self: flex-start;
    font-size: 10.5px;
    font-weight: 700;
    letter-spacing: 0.05em;
    padding: 3px 9px;
    border-radius: 999px;
  }
  .badge.danger { background: rgba(255, 69, 58, 0.16); color: var(--sam-red); }
  .badge.warn { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }
  .badge.primary { background: rgba(127, 178, 255, 0.16); color: var(--sam-blue); }

  h2 {
    margin: 0;
    font-size: 16.5px;
    line-height: 1.3;
  }

  .body {
    margin: 0;
    font-size: 13.5px;
    color: var(--sam-muted);
    line-height: 1.5;
  }

  .detail {
    font-size: 12px;
    padding: 10px 12px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
    color: var(--sam-ink);
    word-break: break-word;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    margin-top: 6px;
  }

  .btn {
    height: 38px;
    padding: 0 16px;
    border-radius: 11px;
    border: 1px solid var(--sam-border-strong);
    font-size: 13px;
    font-weight: 700;
    cursor: pointer;
  }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  .btn.danger { background: var(--sam-red); color: #ffffff; border: none; }
  .btn.warn { background: var(--sam-amber); color: #050608; border: none; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }

  @media (max-width: 860px) {
    .backdrop {
      align-items: flex-end;
      padding: 0;
    }

    .modal {
      max-width: 100%;
      border-radius: 22px 22px 0 0;
      padding: 10px 18px calc(22px + env(safe-area-inset-bottom, 0px));
    }

    .grabber {
      display: block;
      width: 38px;
      height: 4px;
      border-radius: 99px;
      background: rgba(255, 255, 255, 0.22);
      margin: 0 auto 4px;
    }

    .actions {
      display: grid;
      grid-template-columns: 1fr 1fr;
      gap: 10px;
    }

    .btn {
      height: 46px;
      font-size: 14px;
    }
  }
</style>
