<!--
  Global Multi-Method Interactive 2FA / Challenge Verification Queue Modal (Desktop & Mobile).
  Displays the exact account identity (Display Name + @username) and dynamically lists only the
  verification methods supported by Roblox for that account, then replays the original tool seamlessly.
  @version 1.0.3
  Changelog:
  - 1.0.3 (2026-12-15): Display Live Roblox Session indicator, separate Browser Verification (ProofOfWork/CAPTCHA) from 2-Step Verification, add Refresh Challenge button on expiry/rejection, and auto-refresh queue for chained challenges.
  - 1.0.2 (2026-12-15): Clean up resend cooldown timer on destroy, snapshot pendingId before await to eliminate queue race, and mark 2FA code input data-no-persist.
  - 1.0.1 (2026-12-14): Full 7-method Roblox 2FA Queue Modal (Authenticator, Email, SMS, RecoveryCode, CrossDevice, Passkey, SecurityKey) with Send/Resend OTP, automatic tool replay, sequential multi-account progress, and responsive Desktop/Mobile optimization.
  - 1.0.0 (2026-12-13): Initial InteractiveChallengeModal component.
-->
<script lang="ts">
  import { onDestroy } from 'svelte';
  import {
    samApi,
    type ChallengeMethodOption,
    type TwoStepMediaType,
  } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';

  let current = $derived(appStore.challengeQueue[0] ?? null);
  let queueTotal = $derived(appStore.challengeQueue.length);

  let selectedMedia = $state<TwoStepMediaType>('authenticator');
  let codeInput = $state('');
  let submitting = $state(false);
  let sendingCode = $state(false);
  let refreshingChallenge = $state(false);
  let resendCooldown = $state(0);
  let statusMessage = $state('');
  let errorMessage = $state('');
  let lastPendingId = $state<string | null>(null);
  let cooldownTimer: ReturnType<typeof setInterval> | null = null;

  let isBrowserOnlyChallenge = $derived(
    Boolean(current && current.challenge_kind !== 'two_step_verification'),
  );

  let activeMethod = $derived<ChallengeMethodOption | null>(
    current?.available_methods.find((m) => m.media_type === selectedMedia) ??
      current?.available_methods[0] ??
      null,
  );

  $effect(() => {
    const item = current;
    if (!item) {
      lastPendingId = null;
      clearCooldown();
      return;
    }
    if (item.pending_id !== lastPendingId) {
      lastPendingId = item.pending_id;
      selectedMedia = item.available_methods[0]?.media_type ?? 'authenticator';
      codeInput = '';
      statusMessage = '';
      errorMessage = '';
      clearCooldown();
    }
  });

  function clearCooldown() {
    if (cooldownTimer) {
      clearInterval(cooldownTimer);
      cooldownTimer = null;
    }
    resendCooldown = 0;
  }

  onDestroy(() => {
    clearCooldown();
  });

  function startCooldown() {
    clearCooldown();
    resendCooldown = 30;
    cooldownTimer = setInterval(() => {
      resendCooldown -= 1;
      if (resendCooldown <= 0) clearCooldown();
    }, 1000);
  }

  async function sendCode() {
    if (!current || !activeMethod || sendingCode || resendCooldown > 0) return;
    sendingCode = true;
    errorMessage = '';
    const res = await samApi.challengeSendCode(current.pending_id, activeMethod.media_type);
    sendingCode = false;
    if (res.ok && res.data) {
      statusMessage = res.data;
      startCooldown();
    } else {
      errorMessage = res.error?.message ?? 'Failed sending verification code.';
    }
  }

  async function refreshActiveChallenge() {
    if (!current || refreshingChallenge || submitting) return;
    const pendingId = current.pending_id;
    refreshingChallenge = true;
    errorMessage = '';
    statusMessage = 'Requesting fresh challenge session from Roblox…';
    const res = await samApi.challengeRefresh(pendingId);
    refreshingChallenge = false;
    if (res.ok && res.data) {
      const updated = res.data;
      appStore.challengeQueue = appStore.challengeQueue.map((c) =>
        c.pending_id === pendingId ? updated : c,
      );
      codeInput = '';
      statusMessage = 'Fresh Roblox challenge established. Enter a new code to continue.';
    } else {
      statusMessage = '';
      errorMessage = res.error?.message ?? 'Failed refreshing challenge session.';
    }
  }

  async function submitVerification() {
    if (!current || !activeMethod || submitting) return;
    if (activeMethod.requires_browser) {
      const pendingId = current.pending_id;
      await appStore.openAccountBrowser(
        current.account_id,
        current.username,
        current.fallback_url ?? 'https://www.roblox.com/login',
      );
      await samApi.challengeDismiss(pendingId);
      appStore.challengeQueue = appStore.challengeQueue.filter((c) => c.pending_id !== pendingId);
      return;
    }
    if (activeMethod.requires_code_input && !codeInput.trim()) {
      errorMessage = 'Please enter the verification code first.';
      return;
    }

    const pendingId = current.pending_id;
    submitting = true;
    errorMessage = '';
    statusMessage = 'Verifying over live Roblox session and replaying action…';
    const res = await samApi.challengeSubmitAndReplay(
      pendingId,
      activeMethod.media_type,
      codeInput.trim(),
    );
    submitting = false;

    if (!res.ok || !res.data) {
      errorMessage = res.error?.message ?? 'Verification failed. Check your code and try again.';
      statusMessage = '';
      return;
    }

    const replay = res.data;
    appStore.challengeQueue = appStore.challengeQueue.filter(
      (c) => c.pending_id !== pendingId,
    );
    if (appStore.challengeReplayListener) {
      appStore.challengeReplayListener(replay);
    }
    if (replay.outcome.kind === 'interactive_challenge_required') {
      await appStore.refreshPendingChallenges();
    }
    await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);

    if (replay.outcome.kind === 'success') {
      appStore.pushToast('success', `@${replay.username}: ${replay.outcome.summary}`);
    } else if (replay.outcome.kind === 'failed') {
      appStore.pushToast('error', `@${replay.username}: ${replay.outcome.reason}`);
    } else {
      appStore.pushToast('info', `@${replay.username}: Verification completed.`);
    }
  }

  async function skipAccount() {
    if (!current) return;
    const id = current.pending_id;
    await samApi.challengeDismiss(id);
    appStore.challengeQueue = appStore.challengeQueue.filter((c) => c.pending_id !== id);
  }

  function handleKeydown(e: KeyboardEvent) {
    if (e.key === 'Enter' && activeMethod && !activeMethod.requires_browser) {
      e.preventDefault();
      void submitVerification();
    }
  }
</script>

{#if current}
  <div class="overlay" role="dialog" aria-modal="true" aria-label="Account security verification">
    <div class="modal-card">
      <header class="top-bar">
        <div class="badges">
          <span class="chip" class:browser-chip={isBrowserOnlyChallenge}>
            {isBrowserOnlyChallenge ? 'BROWSER VERIFICATION' : '2-STEP VERIFICATION'}
          </span>
          <span class="queue-pill">Remaining: {queueTotal}</span>
          {#if current.live_session_connected}
            <span class="live-pill" title="Live keep-alive Roblox session stays open until verification succeeds or you close this window">
              ● Live Session ({current.live_transport_label})
            </span>
          {/if}
        </div>
        <span class="tool-tag">{current.tool_id.replaceAll('_', ' ')}</span>
      </header>

      <div class="identity-card">
        <div class="id-label">Verifying Account</div>
        <div class="id-main">
          <strong class="display-name">{current.display_name}</strong>
          <span class="username-pill">@{current.username}</span>
        </div>
        <p class="reason">{current.reason}</p>
      </div>

      <div class="methods-block">
        <span class="sec-label">Available Verification Methods ({current.available_methods.length})</span>
        <div class="methods-grid">
          {#each current.available_methods as method (method.media_type)}
            <button
              type="button"
              class="method-btn"
              class:active={activeMethod?.media_type === method.media_type}
              onclick={() => {
                selectedMedia = method.media_type;
                errorMessage = '';
              }}
            >
              <span class="m-title">{method.label}</span>
              {#if method.is_primary}
                <span class="m-primary">Primary</span>
              {/if}
            </button>
          {/each}
        </div>
      </div>

      {#if activeMethod}
        <div class="input-panel">
          {#if activeMethod.supports_send_code}
            <div class="send-row">
              <span class="hint-text">
                {activeMethod.media_type === 'cross_device'
                  ? 'Approve the Roblox security prompt on your trusted phone/device, then tap Verify.'
                  : 'Request a fresh verification code from Roblox if you have not received one.'}
              </span>
              <button
                type="button"
                class="btn secondary"
                disabled={sendingCode || resendCooldown > 0}
                onclick={sendCode}
              >
                {#if sendingCode}
                  Sending…
                {:else if resendCooldown > 0}
                  Resend ({resendCooldown}s)
                {:else}
                  {activeMethod.media_type === 'cross_device' ? 'Resend Prompt' : 'Send Code'}
                {/if}
              </button>
            </div>
          {/if}

          {#if activeMethod.requires_code_input}
            <label class="code-field">
              <span>
                {activeMethod.media_type === 'recovery_code'
                  ? 'Enter 9-Character Recovery Backup Code'
                  : 'Enter 6-Digit Verification Code'}
              </span>
              <input
                type="text"
                class="code-input"
                inputmode={activeMethod.media_type === 'recovery_code' ? 'text' : 'numeric'}
                autocomplete="one-time-code"
                data-no-persist="true"
                bind:value={codeInput}
                onkeydown={handleKeydown}
                placeholder={activeMethod.media_type === 'recovery_code' ? 'XXXX-XXXXX' : '000000'}
              />
            </label>
          {:else if activeMethod.requires_browser}
            <div class="browser-notice">
              This method requires native browser WebAuthn / interactive verification. Open the isolated
              browser for <strong>@{current.username}</strong> to finish verification.
            </div>
          {/if}
        </div>
      {/if}

      {#if statusMessage}
        <div class="msg ok">{statusMessage}</div>
      {/if}
      {#if errorMessage}
        <div class="msg err">{errorMessage}</div>
      {/if}

      <footer class="actions">
        <button type="button" class="btn ghost" disabled={submitting || refreshingChallenge} onclick={skipAccount}>
          {queueTotal > 1 ? 'Skip Account' : 'Cancel'}
        </button>
        {#if !isBrowserOnlyChallenge}
          <button
            type="button"
            class="btn secondary"
            disabled={submitting || refreshingChallenge}
            onclick={refreshActiveChallenge}
            title="Re-request a fresh Roblox challenge ID on the live session if the previous one expired"
          >
            {refreshingChallenge ? 'Refreshing…' : 'Refresh Challenge'}
          </button>
        {/if}
        <button
          type="button"
          class="btn primary"
          disabled={submitting || refreshingChallenge || !activeMethod}
          onclick={submitVerification}
        >
          {#if submitting}
            Verifying…
          {:else if activeMethod?.requires_browser}
            Open Browser (Auto-Capture)
          {:else}
            Verify &amp; Continue
          {/if}
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: rgba(5, 6, 8, 0.82);
    backdrop-filter: blur(12px);
    display: grid;
    place-items: center;
    padding: 16px;
    z-index: 95;
  }

  .modal-card {
    width: 100%;
    max-width: 520px;
    max-height: 90dvh;
    overflow-y: auto;
    -webkit-overflow-scrolling: touch;
    background: var(--sam-surface-elevated);
    border: 1px solid var(--sam-border-strong);
    border-radius: 20px;
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    box-shadow: 0 28px 80px rgba(0, 0, 0, 0.72);
  }

  .top-bar {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .badges { display: flex; align-items: center; gap: 8px; }
  .chip {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(127, 178, 255, 0.16);
    color: var(--sam-blue);
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.04em;
  }
  .chip.browser-chip {
    background: rgba(255, 159, 10, 0.16);
    color: var(--sam-amber);
  }
  .live-pill {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(48, 209, 88, 0.14);
    border: 1px solid rgba(48, 209, 88, 0.32);
    color: var(--sam-green);
    font-size: 11px;
    font-weight: 600;
  }
  .queue-pill {
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(255, 159, 10, 0.16);
    color: var(--sam-amber);
    font-size: 11px;
    font-weight: 700;
  }
  .tool-tag {
    font-size: 11.5px;
    color: var(--sam-dim);
    text-transform: capitalize;
  }

  .identity-card {
    padding: 13px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .id-label { font-size: 11px; text-transform: uppercase; letter-spacing: 0.06em; color: var(--sam-dim); }
  .id-main { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .display-name { font-size: 16px; color: var(--sam-ink); word-break: break-word; }
  .username-pill {
    padding: 2px 9px;
    border-radius: 999px;
    background: rgba(127, 178, 255, 0.14);
    color: var(--sam-blue);
    font-size: 12px;
    font-weight: 600;
  }
  .reason { margin: 2px 0 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }

  .methods-block { display: flex; flex-direction: column; gap: 8px; }
  .sec-label { font-size: 12px; font-weight: 600; color: var(--sam-muted); }
  .methods-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(175px, 1fr));
    gap: 8px;
  }
  .method-btn {
    min-height: 44px;
    padding: 8px 12px;
    border-radius: 12px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.03);
    color: var(--sam-ink);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .method-btn.active {
    background: rgba(127, 178, 255, 0.16);
    border-color: var(--sam-blue);
  }
  .m-primary {
    font-size: 10px;
    padding: 2px 6px;
    border-radius: 999px;
    background: rgba(48, 209, 88, 0.18);
    color: var(--sam-green);
    flex-shrink: 0;
  }

  .input-panel { display: flex; flex-direction: column; gap: 10px; }
  .send-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 10px 12px;
    border-radius: 12px;
    background: rgba(127, 178, 255, 0.06);
    border: 1px solid rgba(127, 178, 255, 0.22);
  }
  .hint-text { font-size: 12px; color: var(--sam-muted); line-height: 1.4; }
  .code-field { display: flex; flex-direction: column; gap: 6px; font-size: 12px; color: var(--sam-muted); }
  .code-input {
    width: 100%;
    height: 44px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 16px;
    font-weight: 600;
    letter-spacing: 0.14em;
    outline: none;
  }
  .code-input:focus { border-color: var(--sam-blue); }

  .browser-notice {
    padding: 12px;
    border-radius: 12px;
    background: rgba(255, 159, 10, 0.1);
    border: 1px solid rgba(255, 159, 10, 0.35);
    font-size: 12.5px;
    color: var(--sam-muted);
    line-height: 1.45;
  }

  .msg {
    padding: 10px 12px;
    border-radius: 10px;
    font-size: 12px;
    line-height: 1.4;
  }
  .msg.ok { background: rgba(48, 209, 88, 0.12); color: var(--sam-green); border: 1px solid rgba(48, 209, 88, 0.3); }
  .msg.err { background: rgba(255, 69, 58, 0.12); color: var(--sam-red); border: 1px solid rgba(255, 69, 58, 0.35); }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 10px;
    padding-top: 2px;
  }
  .btn {
    min-height: 42px;
    padding: 0 16px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn.ghost { background: transparent; color: var(--sam-muted); }
  .btn.secondary { background: rgba(255, 255, 255, 0.08); color: var(--sam-ink); min-height: 36px; padding: 0 12px; font-size: 12px; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }

  @media (max-width: 640px) {
    .overlay { padding: 10px; align-items: end; }
    .modal-card {
      max-height: 92dvh;
      border-radius: 20px 20px 16px 16px;
      padding: 16px 14px calc(16px + env(safe-area-inset-bottom, 0px));
      gap: 12px;
    }
    .methods-grid { grid-template-columns: 1fr; }
    .send-row { flex-direction: column; align-items: stretch; }
    .actions { flex-direction: column-reverse; }
    .actions .btn { width: 100%; min-height: 46px; }
  }
</style>
