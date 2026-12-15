<!--
  Redesigned sleek Dark Minimalist encrypted Vault unlock screen with Master Password (Argon2id) and Windows DPAPI modes.
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.4 (2026-12-15): Apply Strata Liquid Glass frosted modal surface (.glass-modal) to the desktop vault unlock card.
  - 1.0.3 (2026-12-15): Use dynamic OS keyringLabel in empty-password error, mark master password data-no-persist, and replace hardcoded dark surfaces for Clean Light compatibility.
  - 1.0.2 (2026-12-14): Show OS-accurate keystore label (iOS Keychain / Android Keystore / macOS Keychain / Linux Secret Service / Windows DPAPI) and make lock screen touch-scrollable on compact mobile viewports.
  - 1.0.1 (2026-12-13): Full visual redesign with Strata emblem, explicit Argon2id vs Windows DPAPI mode switch, and refined glass aesthetics.
  - 1.0.0 (2026-12-13): Initial VaultUnlockView supporting master password or OS key unlock.
-->
<script lang="ts">
  import { EN } from '../../lib/i18n/en';
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';

  let mode = $state<'dpapi' | 'password'>('dpapi');
  let password = $state('');
  let showPassword = $state(false);
  let busy = $state(false);
  let errorMsg = $state('');

  const osPlatform = $derived((appStore.runtimeSummary?.os_platform ?? 'windows').toLowerCase());
  const keyringLabel = $derived(
    osPlatform === 'ios'
      ? 'iOS Keychain'
      : osPlatform === 'android'
        ? 'Android Keystore'
        : osPlatform === 'macos'
          ? 'macOS Keychain'
          : osPlatform === 'linux'
            ? 'Linux Keyring'
            : 'Windows DPAPI Keyring',
  );
  const keyringDescription = $derived(
    osPlatform === 'ios'
      ? 'Generates a random 256-bit key protected by this device’s iOS Keychain. Only this device can decrypt'
      : osPlatform === 'android'
        ? 'Generates a random 256-bit key protected by Android Keystore. Only this device can decrypt'
        : osPlatform === 'macos'
          ? 'Generates a random 256-bit key sealed in your macOS Keychain. Only your user profile can decrypt'
          : osPlatform === 'linux'
            ? 'Generates a random 256-bit key sealed in your Linux Secret Service keyring. Only your profile can decrypt'
            : 'Generates a random 256-bit key sealed with Windows DPAPI (CurrentUser). Only your Windows account on this PC can decrypt',
  );

  async function handleUnlock(e: SubmitEvent) {
    e.preventDefault();
    if (mode === 'password' && !password.trim()) {
      errorMsg = `Enter your master password or switch to ${keyringLabel}.`;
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
      errorMsg = res.error?.message ?? 'Failed unlocking vault. Check password or mode.';
    }
  }
</script>

<section class="lock-stage">
  <form class="lock-card glass-modal" onsubmit={handleUnlock}>
    <div class="emblem" aria-hidden="true">
      <span class="bar b1"></span>
      <span class="bar b2"></span>
      <span class="bar b3"></span>
    </div>

    <div class="title-block">
      <h1>{EN.vault.unlockTitle}</h1>
      <p>{EN.vault.unlockSubtitle}</p>
    </div>

    <div class="mode-switch" role="tablist" aria-label="Vault Protection Mode">
      <button
        type="button"
        class:active={mode === 'dpapi'}
        onclick={() => {
          mode = 'dpapi';
          errorMsg = '';
        }}
      >
        {keyringLabel}
      </button>
      <button
        type="button"
        class:active={mode === 'password'}
        onclick={() => {
          mode = 'password';
          errorMsg = '';
        }}
      >
        Master Password
      </button>
    </div>

    {#if mode === 'dpapi'}
      <div class="security-note">
        <strong>Hardware / Device-Bound Sealing</strong>
        <span>{keyringDescription} <code>vault.samv</code>.</span>
      </div>
    {:else}
      <div class="pw-group">
        <input
          type={showPassword ? 'text' : 'password'}
          class="pw-input"
          bind:value={password}
          placeholder={EN.vault.passwordPlaceholder}
          autocomplete="current-password"
          data-no-persist="true"
        />
        <button type="button" class="eye-btn" onclick={() => (showPassword = !showPassword)}>
          {showPassword ? 'Hide' : 'Show'}
        </button>
      </div>
      <div class="security-note">
        <strong>Argon2id (64 MiB) + AES-256-GCM</strong>
        <span>Portable across machines with zero plaintext secrets on disk and automatic memory zeroization.</span>
      </div>
    {/if}

    {#if errorMsg}
      <div class="err-banner">{errorMsg}</div>
    {/if}

    <button type="submit" class="unlock-btn" disabled={busy}>
      {#if busy}
        Decrypting Vault…
      {:else if appStore.vaultStatus.vault_exists}
        {EN.vault.unlockButton}
      {:else}
        {EN.vault.createButton}
      {/if}
    </button>

    <div class="trust-row">
      <span>AES-256-GCM</span>
      <span>•</span>
      <span>64B Header AAD</span>
      <span>•</span>
      <span>Atomic Backup</span>
    </div>

    <p class="disclaimer">{EN.brand.disclaimer}</p>
  </form>
</section>

<style>
  .lock-stage {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 28px;
    overflow-y: auto;
    -webkit-overflow-scrolling: touch;
    background: radial-gradient(50% 45% at 50% 20%, rgba(127, 178, 255, 0.08), transparent 70%);
  }

  .lock-card {
    width: 100%;
    max-width: 470px;
    background: var(--sam-surface-elevated, var(--sam-surface));
    border: 1px solid var(--sam-border-strong);
    border-radius: 26px;
    padding: 34px 32px 26px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    box-shadow: 0 32px 90px rgba(0, 0, 0, 0.55);
    backdrop-filter: blur(24px);
  }

  .emblem {
    width: 52px;
    height: 52px;
    border-radius: 16px;
    background: linear-gradient(155deg, #0d101b, #1d2238);
    border: 1px solid rgba(127, 178, 255, 0.28);
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 5px;
    margin: 0 auto;
    box-shadow: 0 10px 28px rgba(91, 108, 255, 0.22);
  }

  .bar {
    height: 4px;
    border-radius: 99px;
    background: linear-gradient(90deg, var(--sam-blue), var(--sam-purple));
  }
  .b1 { width: 24px; }
  .b2 { width: 18px; opacity: 0.88; }
  .b3 { width: 12px; opacity: 0.72; }

  .title-block {
    text-align: center;
  }
  .title-block h1 {
    margin: 0 0 6px;
    font-size: 22px;
    font-weight: 700;
    letter-spacing: -0.025em;
  }
  .title-block p {
    margin: 0;
    color: var(--sam-muted);
    font-size: 13px;
    line-height: 1.5;
  }

  .mode-switch {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    padding: 4px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
  }

  .mode-switch button {
    height: 36px;
    border: none;
    border-radius: 10px;
    background: transparent;
    color: var(--sam-muted);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.16s ease;
  }

  .mode-switch button.active {
    background: rgba(127, 178, 255, 0.18);
    color: var(--sam-ink);
    box-shadow: inset 0 0 0 1px rgba(127, 178, 255, 0.35);
  }

  .pw-group {
    display: flex;
    gap: 8px;
  }

  .pw-input {
    flex: 1;
    height: 44px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 14px;
    outline: none;
  }
  .pw-input:focus { border-color: var(--sam-blue); }

  .eye-btn {
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.05);
    color: var(--sam-muted);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  .security-note {
    padding: 12px 14px;
    border-radius: 14px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .security-note strong { font-size: 12px; color: var(--sam-green); }
  .security-note span { font-size: 12px; color: var(--sam-muted); line-height: 1.45; }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--sam-blue); }

  .err-banner {
    padding: 10px 12px;
    border-radius: 10px;
    background: rgba(255, 69, 58, 0.14);
    border: 1px solid rgba(255, 69, 58, 0.4);
    color: var(--sam-red);
    font-size: 12.5px;
  }

  .unlock-btn {
    height: 44px;
    border-radius: 12px;
    border: none;
    background: linear-gradient(135deg, var(--sam-blue), var(--sam-purple));
    color: #050608;
    font-size: 14px;
    font-weight: 700;
    cursor: pointer;
    transition: opacity 0.15s ease;
  }
  .unlock-btn:disabled { opacity: 0.6; cursor: wait; }

  .trust-row {
    display: flex;
    justify-content: center;
    gap: 8px;
    font-size: 11px;
    color: var(--sam-dim);
  }

  .disclaimer {
    margin: 0;
    text-align: center;
    font-size: 11px;
    color: var(--sam-dim);
    line-height: 1.45;
  }

  @media (max-width: 860px) {
    .lock-stage {
      padding: 14px 12px 24px;
      align-content: start;
    }

    .lock-card {
      padding: 20px 16px 18px;
      border-radius: 20px;
      gap: 14px;
    }

    .title-block h1 {
      font-size: 19px;
    }

    .mode-switch button {
      height: auto;
      min-height: 38px;
      padding: 6px 8px;
      font-size: 12px;
      line-height: 1.25;
    }

    .trust-row {
      flex-wrap: wrap;
      row-gap: 4px;
    }
  }
</style>
