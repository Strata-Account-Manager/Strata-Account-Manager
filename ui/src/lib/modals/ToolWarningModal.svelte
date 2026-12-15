<!--
  English warning popup modal shown when a password-dependent tool (such as Copy Password or Change Password)
  is invoked on an account signed in via Cookie, Quick Login, or Browser Interactive session.
  @version 1.0.6
  Changelog:
  - 1.0.6 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.5 (2026-12-15): Adopt Strata Liquid Glass frosted modal surface (.glass-modal) across all 3 themes.
  - 1.0.4 (2026-12-15): Format actual_login_source cleanly across all 6 Roblox login methods and enforce viewport max-height scrollability.
  - 1.0.3 (2026-12-15): Add Escape key dismissal to ToolWarningModal.
  - 1.0.2 (2026-12-14): Stack detail grid cleanly on narrow mobile viewports below 820px.
  - 1.0.1 (2026-12-13): Bind tool_id and actual_login_source directly from backend ToolWarningPopup.
  - 1.0.0 (2026-12-13): Initial ToolWarningModal enforcing clear user feedback for credential-dependent tools.
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { appStore } from '../stores/app-state.svelte';
  import { formatLoginSource } from '../utils/login-source-labels';
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape' && appStore.toolWarning) appStore.toolWarning = null; }} />

{#if appStore.toolWarning}
  <div class="overlay" role="alertdialog" aria-modal="true" aria-labelledby="tool-warn-title">
    <div class="modal-card glass-modal">
      <span class="warn-chip">WARN • Password-Only Tool</span>
      <h2 id="tool-warn-title">{appStore.toolWarning.title || EN.modals.toolWarnDefaultTitle}</h2>
      <p class="body">{appStore.toolWarning.message}</p>

      <div class="details">
        <div>
          <span class="k">Tool</span>
          <strong>{appStore.toolWarning.tool_id}</strong>
        </div>
        <div>
          <span class="k">Account</span>
          <strong>{appStore.toolWarning.account_label}</strong>
        </div>
        <div>
          <span class="k">Login Method</span>
          <strong>{formatLoginSource(appStore.toolWarning.actual_login_source)}</strong>
        </div>
      </div>

      <div class="footer">
        <button type="button" class="ack-btn" onclick={() => (appStore.toolWarning = null)}>
          {EN.modals.toolWarnAcknowledge}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(5, 6, 8, 0.78);
    backdrop-filter: blur(10px);
    display: grid;
    place-items: center;
    padding: 20px;
    z-index: 85;
  }

  .modal-card {
    width: 100%;
    max-width: 470px;
    max-height: min(90dvh, calc(100dvh - 24px));
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    background: var(--sam-surface-elevated);
    border: 1px solid rgba(255, 159, 10, 0.5);
    border-radius: var(--sam-radius-lg);
    padding: 24px 26px;
    box-shadow: 0 28px 72px rgba(0, 0, 0, 0.62);
  }

  .warn-chip {
    display: inline-block;
    padding: 4px 10px;
    border-radius: var(--sam-radius-pill);
    background: rgba(255, 159, 10, 0.14);
    color: var(--sam-amber);
    font-size: 11px;
    font-weight: 600;
    margin-bottom: 12px;
  }

  h2 {
    margin: 0 0 10px;
    font-size: 18px;
  }

  .body {
    margin: 0 0 16px;
    color: var(--sam-muted);
    font-size: 13.5px;
    line-height: 1.55;
  }

  .details {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
    padding: 12px;
    border-radius: var(--sam-radius-sm);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    margin-bottom: 18px;
  }

  .k {
    display: block;
    font-size: 11px;
    color: var(--sam-dim);
  }

  strong {
    font-size: 12px;
  }

  .footer {
    display: flex;
    justify-content: flex-end;
  }

  .ack-btn {
    height: 36px;
    padding: 0 18px;
    border-radius: var(--sam-radius-sm);
    border: none;
    background: var(--sam-amber);
    color: #050608;
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  @media (max-width: 860px) {
    .overlay { padding: 12px; overflow-y: auto; -webkit-overflow-scrolling: touch; }
    .modal-card { padding: 18px; border-radius: 18px; }
    .details { grid-template-columns: 1fr; }
    .ack-btn { width: 100%; }
  }
</style>
