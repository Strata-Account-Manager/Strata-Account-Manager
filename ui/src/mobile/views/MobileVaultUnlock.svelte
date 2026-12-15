<!--
  Purpose-built Mobile Vault Unlock screen adapting cleanly to iPhone SE (375px), Pro Max (430px), Android, and Tablets.
  @version 1.0.2
  Changelog:
  - 1.0.2 (2026-12-15): Apply Strata Liquid Glass frosted modal surface (.glass-modal) to the mobile vault unlock card.
  - 1.0.1 (2026-12-15): Mark master password input data-no-persist and use theme-aware surface/input backgrounds for Clean Light compatibility.
  - 1.0.0 (2026-12-14): Initial MobileVaultUnlock with OS-accurate iOS Keychain / Android Keystore labeling and thumb-friendly controls.
-->
<script lang="ts">
  import { EN } from '../../lib/i18n/en';
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { deviceProfile } from '../device-profile.svelte';

  let mode = $state<'keyring' | 'password'>('keyring');
  let password = $state('');
  let showPassword = $state(false);
  let busy = $state(false);
  let errorMsg = $state('');

  async function handleUnlock(e: SubmitEvent) {
    e.preventDefault();
    if (mode === 'password' && !password.trim()) {
      errorMsg = `Enter your master password or switch to ${deviceProfile.keyringLabel}.`;
      return;
    }
    busy = true;
    errorMsg = '';
    const res = await samApi.vaultUnlockOrCreate(mode === 'password' ? password : undefined);
    busy = false;
    if (res.ok && res.data) {
      appStore.vaultStatus = res.data;
      password = '';
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Vault unlocked (${res.data.account_count} account(s)).`);
    } else {
      errorMsg = res.error?.message ?? 'Failed unlocking vault.';
    }
  }
</script>

<section class="mob-unlock" class:compact={deviceProfile.sizeClass === 'compact'}>
  <form class="card glass-modal" onsubmit={handleUnlock}>
    <div class="emblem" aria-hidden="true">
      <span class="b b1"></span>
      <span class="b b2"></span>
      <span class="b b3"></span>
    </div>

    <div class="head">
      <h2>{EN.vault.unlockTitle}</h2>
      <p>Encrypted locally with AES-256-GCM and {deviceProfile.keyringLabel}.</p>
    </div>

    <div class="seg" role="tablist" aria-label="Vault Protection Mode">
      <button type="button" class:active={mode === 'keyring'} onclick={() => { mode = 'keyring'; errorMsg = ''; }}>
        {deviceProfile.keyringLabel}
      </button>
      <button type="button" class:active={mode === 'password'} onclick={() => { mode = 'password'; errorMsg = ''; }}>
        Master Password
      </button>
    </div>

    {#if mode === 'keyring'}
      <div class="note">
        <strong>Device-Bound Encryption</strong>
        <span>{deviceProfile.keyringDescription}</span>
      </div>
    {:else}
      <div class="pw-row">
        <input
          type={showPassword ? 'text' : 'password'}
          class="input"
          bind:value={password}
          placeholder="Enter master password…"
          autocomplete="current-password"
          data-no-persist="true"
        />
        <button type="button" class="toggle-btn" onclick={() => (showPassword = !showPassword)}>
          {showPassword ? 'Hide' : 'Show'}
        </button>
      </div>
      <div class="note">
        <strong>Argon2id (64 MiB) + AES-256-GCM</strong>
        <span>Portable encrypted vault with zero plaintext secrets on disk.</span>
      </div>
    {/if}

    {#if errorMsg}
      <div class="err">{errorMsg}</div>
    {/if}

    <button type="submit" class="primary-btn" disabled={busy}>
      {#if busy}
        Decrypting Vault…
      {:else if appStore.vaultStatus.vault_exists}
        {EN.vault.unlockButton}
      {:else}
        {EN.vault.createButton}
      {/if}
    </button>

    <div class="chips">
      <span>AES-256-GCM</span>
      <span>64B Header AAD</span>
      <span>Atomic Backup</span>
    </div>

    <p class="disc">{EN.brand.disclaimer}</p>
  </form>
</section>

<style>
  .mob-unlock {
    padding: 16px 14px 28px;
    display: flex;
    flex-direction: column;
    align-items: center;
  }

  .mob-unlock.compact {
    padding: 12px 10px 24px;
  }

  .card {
    width: 100%;
    max-width: 460px;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border: 1px solid var(--sam-border-strong);
    border-radius: 22px;
    padding: 22px 18px 20px;
    display: flex;
    flex-direction: column;
    gap: 15px;
  }

  .mob-unlock.compact .card {
    padding: 18px 14px 16px;
    gap: 12px;
  }

  .emblem {
    width: 48px;
    height: 48px;
    border-radius: 15px;
    background: linear-gradient(155deg, #0d101b, #1d2238);
    border: 1px solid rgba(127, 178, 255, 0.3);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    margin: 0 auto;
  }

  .b { height: 3.5px; border-radius: 99px; background: linear-gradient(90deg, var(--sam-blue), var(--sam-purple)); }
  .b1 { width: 22px; }
  .b2 { width: 16px; opacity: 0.88; }
  .b3 { width: 11px; opacity: 0.72; }

  .head { text-align: center; }
  .head h2 { margin: 0 0 6px; font-size: 20px; font-weight: 700; letter-spacing: -0.02em; }
  .head p { margin: 0; font-size: 13px; color: var(--sam-muted); line-height: 1.45; }

  .seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    padding: 4px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
  }

  .seg button {
    min-height: 40px;
    padding: 6px 8px;
    border: none;
    border-radius: 10px;
    background: transparent;
    color: var(--sam-muted);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .seg button.active {
    background: rgba(127, 178, 255, 0.2);
    color: var(--sam-ink);
    box-shadow: inset 0 0 0 1px rgba(127, 178, 255, 0.4);
  }

  .pw-row { display: flex; gap: 8px; }
  .input {
    flex: 1;
    min-width: 0;
    height: 46px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    outline: none;
  }
  .toggle-btn {
    height: 46px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-muted);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .note {
    padding: 12px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .note strong { font-size: 12.5px; color: var(--sam-green); }
  .note span { font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }

  .err {
    padding: 10px 12px;
    border-radius: 12px;
    background: rgba(255, 69, 58, 0.14);
    border: 1px solid rgba(255, 69, 58, 0.4);
    color: var(--sam-red);
    font-size: 12.5px;
  }

  .primary-btn {
    width: 100%;
    height: 48px;
    border-radius: 14px;
    border: none;
    background: linear-gradient(135deg, var(--sam-blue), var(--sam-purple));
    color: #050608;
    font-size: 15px;
    font-weight: 700;
    cursor: pointer;
  }
  .primary-btn:disabled { opacity: 0.6; }

  .chips {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
  }
  .chips span {
    font-size: 11px;
    padding: 3px 9px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.04);
    color: var(--sam-dim);
  }

  .disc {
    margin: 0;
    text-align: center;
    font-size: 11px;
    color: var(--sam-dim);
    line-height: 1.45;
  }
</style>
