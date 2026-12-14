<!--
  Interactive 2FA / CAPTCHA / Passkey fallback prompt modal.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-13): Initial InteractiveChallengeModal component.
-->
<script lang="ts">
  import { EN } from '../i18n/en';
  import { appStore } from '../stores/app-state.svelte';

  let code = $state('');

  function close() {
    code = '';
    appStore.interactiveChallenge = null;
  }
</script>

{#if appStore.interactiveChallenge}
  <div class="overlay" role="dialog" aria-modal="true">
    <div class="modal-card">
      <span class="chip">{appStore.interactiveChallenge.challengeType.toUpperCase()}</span>
      <h2>{EN.modals.challengeTitle}</h2>
      <p class="desc">
        Account <strong>{appStore.interactiveChallenge.accountLabel}</strong>:
        {appStore.interactiveChallenge.reason}
      </p>

      {#if appStore.interactiveChallenge.challengeType === 'totp' || appStore.interactiveChallenge.challengeType === 'email'}
        <input
          type="text"
          class="code-input"
          bind:value={code}
          placeholder="Enter 6-digit verification code"
        />
      {/if}

      <div class="actions">
        <button type="button" class="btn ghost" onclick={close}>{EN.modals.cancel}</button>
        <button
          type="button"
          class="btn primary"
          onclick={() => {
            appStore.pushToast('info', 'Verification response recorded.');
            close();
          }}
        >
          {EN.modals.challengeSubmit}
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
    z-index: 82;
  }

  .modal-card {
    width: 100%;
    max-width: 440px;
    background: var(--sam-surface-elevated);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-lg);
    padding: 24px;
  }

  .chip {
    display: inline-block;
    padding: 4px 10px;
    border-radius: var(--sam-radius-pill);
    background: rgba(127, 178, 255, 0.14);
    color: var(--sam-blue);
    font-size: 11px;
    font-weight: 600;
    margin-bottom: 10px;
  }

  h2 {
    margin: 0 0 8px;
    font-size: 18px;
  }

  .desc {
    margin: 0 0 16px;
    color: var(--sam-muted);
    font-size: 13px;
    line-height: 1.5;
  }

  .code-input {
    width: 100%;
    height: 38px;
    padding: 0 12px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 14px;
    margin-bottom: 16px;
  }

  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }

  .btn {
    height: 36px;
    padding: 0 16px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }

  .btn.ghost {
    background: transparent;
    color: var(--sam-muted);
  }

  .btn.primary {
    background: var(--sam-blue);
    color: #050608;
    border: none;
  }
</style>
