<!--
  Canonical English Vietnam Region Login Guard modal.
  @version 1.0.6
  Changelog:
  - 1.0.6 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.5 (2026-12-15): Adopt Strata Liquid Glass frosted modal surface (.glass-modal) across all 3 themes.
  - 1.0.4 (2026-12-15): Display Geo-IP provider attribution and enforce max-height scrollable viewport clamp on all resolutions.
  - 1.0.3 (2026-12-15): Add Cancel button and Escape key dismissal to VietnamWarningModal.
  - 1.0.2 (2026-12-14): Forward bounded batch count (`vietnamPendingUses`) to authIssueVnContinueOnce and reset after consumption.
  - 1.0.1 (2026-12-14): Stack metadata grid and buttons cleanly on mobile viewports below 820px with touch-scrollable overlay.
  - 1.0.0 (2026-12-13): Initial VietnamWarningModal with Configure Proxy, Re-check Connection, and one-time Continue Anyway actions.
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { samApi } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';

  let checking = $state(false);

  async function recheckConnection() {
    if (!appStore.vietnamAdvisory) return;
    checking = true;
    const res = await samApi.authRecheckVietnamGuard(appStore.vietnamAdvisory.touchpoint);
    checking = false;
    if (res.ok && res.data) {
      if (res.data.verdict === 'allowed') {
        const cb = appStore.vietnamPendingCallback;
        appStore.vietnamAdvisory = null;
        appStore.vietnamPendingCallback = null;
        appStore.vietnamPendingUses = 1;
        appStore.regionCountry = res.data.observation.country_code;
        appStore.pushToast('success', `Connection verified outside Vietnam (${res.data.observation.country_code}).`);
        if (cb) await cb(undefined);
      } else {
        appStore.vietnamAdvisory = res.data;
        appStore.pushToast('warn', 'Connection is still exiting in Vietnam (VN).');
      }
    }
  }

  async function continueAnywayOnce() {
    if (!appStore.vietnamAdvisory) return;
    const uses = Math.max(1, appStore.vietnamPendingUses || 1);
    const tokenRes = await samApi.authIssueVnContinueOnce(appStore.vietnamAdvisory.touchpoint, undefined, uses);
    const cb = appStore.vietnamPendingCallback;
    appStore.vietnamAdvisory = null;
    appStore.vietnamPendingCallback = null;
    appStore.vietnamPendingUses = 1;
    if (tokenRes.ok && tokenRes.data && cb) {
      await cb(tokenRes.data.token_id);
    }
  }

  function dismissModal() {
    appStore.vietnamAdvisory = null;
    appStore.vietnamPendingCallback = null;
    appStore.vietnamPendingUses = 1;
  }

  function configureProxy() {
    dismissModal();
    appStore.activeTab = 'proxies';
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === 'Escape' && appStore.vietnamAdvisory) dismissModal(); }} />

{#if appStore.vietnamAdvisory}
  <div class="overlay" role="dialog" aria-modal="true" aria-labelledby="vn-modal-title">
    <div class="modal-card glass-modal">
      <span class="warn-chip">Region Advisory • Vietnam (VN)</span>
      <h2 id="vn-modal-title">{appStore.vietnamAdvisory.title || EN.modals.vnTitle}</h2>
      <p class="body">{appStore.vietnamAdvisory.body || EN.modals.vnDefaultBody}</p>

      <div class="meta-grid">
        <div>
          <span class="label">Connection Mode</span>
          <strong>{appStore.vietnamAdvisory.connection_mode}</strong>
        </div>
        <div>
          <span class="label">Detected Country</span>
          <strong>{appStore.vietnamAdvisory.detected_country_label}</strong>
        </div>
        <div>
          <span class="label">Exit IP</span>
          <strong>{appStore.vietnamAdvisory.masked_exit_ip}</strong>
        </div>
        {#if appStore.vietnamAdvisory.provider}
          <div class="provider-row">
            <span class="label">Geo-IP Source</span>
            <strong>{appStore.vietnamAdvisory.provider}</strong>
          </div>
        {/if}
      </div>

      <div class="actions">
        <button type="button" class="btn primary" onclick={configureProxy}>
          {EN.modals.vnConfigureProxy}
        </button>
        <button type="button" class="btn secondary" disabled={checking} onclick={recheckConnection}>
          {checking ? 'Checking…' : EN.modals.vnRecheck}
        </button>
        <button type="button" class="btn ghost" onclick={continueAnywayOnce}>
          {EN.modals.vnContinueOnce}
        </button>
        <button type="button" class="btn secondary" onclick={dismissModal}>
          Cancel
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
    z-index: 80;
  }

  .modal-card {
    width: 100%;
    max-width: 520px;
    max-height: min(90dvh, calc(100dvh - 24px));
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    background: var(--sam-surface-elevated);
    border: 1px solid rgba(255, 159, 10, 0.45);
    border-radius: var(--sam-radius-lg);
    padding: 26px 28px;
    box-shadow: 0 28px 72px rgba(0, 0, 0, 0.6);
  }
  .provider-row { grid-column: 1 / -1; }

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
    font-size: 19px;
    letter-spacing: -0.02em;
  }

  .body {
    margin: 0 0 18px;
    color: var(--sam-muted);
    font-size: 13.5px;
    line-height: 1.55;
  }

  .meta-grid {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 10px;
    padding: 12px 14px;
    border-radius: var(--sam-radius-sm);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    margin-bottom: 20px;
  }

  .label {
    display: block;
    font-size: 11px;
    color: var(--sam-dim);
    margin-bottom: 3px;
  }

  strong {
    font-size: 12.5px;
  }

  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .btn {
    height: 36px;
    padding: 0 14px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .btn.primary {
    background: var(--sam-blue);
    color: #050608;
    border-color: transparent;
  }

  .btn.secondary {
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
  }

  .btn.ghost {
    background: transparent;
    color: var(--sam-amber);
    border-color: rgba(255, 159, 10, 0.35);
  }

  @media (max-width: 860px) {
    .overlay { padding: 12px; overflow-y: auto; -webkit-overflow-scrolling: touch; }
    .modal-card { padding: 18px; border-radius: 18px; }
    .meta-grid { grid-template-columns: 1fr; }
    .btn { width: 100%; }
  }
</style>
