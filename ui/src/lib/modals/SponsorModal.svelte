<!--
  Tasteful GPLv3 open-source sponsorship modal (strict 3-tier Header/Body/Footer layout across all 5 OSes).
  Displays verified VietQR (MB Bank) and Multi-Chain EVM Crypto support cards with 1-click Copy buttons,
  plus links to the official Donate page, GitHub repository, and Discord community.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Fix Donate link to official GitHub Pages #donate section, embed copyable VietQR (MB Bank) and EVM Crypto cards, and add official Discord community button.
  - 1.0.0 (2026-12-15): Initial SponsorModal allowing users to support open-source SAM maintenance voluntarily.
-->
<script lang="ts">
  import { samApi } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { copyTextToClipboard } from '../utils/clipboard';

  const REPO_URL = 'https://github.com/Strata-Account-Manager/Strata-Account-Manager';
  const DONATE_URL = 'https://strata-account-manager.github.io/Strata-Account-Manager/#donate';
  const DISCORD_URL = 'https://discord.com/invite/nhgSPAjbrb';

  const MB_ACCOUNT = '1114948631';
  const EVM_ADDRESS = '0x053604912E01Af67bfeE921Fd4c3BBAe0c3A523b';
  const EVM_CHAINS = ['Ethereum', 'BNB Chain', 'Polygon', 'Base', 'Arbitrum'];

  let copiedKey = $state<'bank' | 'evm' | null>(null);

  async function openExternal(url: string) {
    const res = await samApi.systemOpenExternalUrl(url);
    if (!res.ok || res.data === false) {
      window.open(url, '_blank', 'noopener,noreferrer');
    }
  }

  async function copyValue(kind: 'bank' | 'evm', value: string, label: string) {
    const ok = await copyTextToClipboard(value);
    if (ok) {
      copiedKey = kind;
      appStore.pushToast('success', `Copied ${label} to clipboard.`);
      setTimeout(() => {
        if (copiedKey === kind) copiedKey = null;
      }, 1800);
    } else {
      appStore.pushToast('error', `Could not copy ${label} to clipboard.`);
    }
  }
</script>

{#if appStore.sponsorModalOpen}
  <div
    class="modal-backdrop"
    role="presentation"
    onclick={() => (appStore.sponsorModalOpen = false)}
  >
    <div
      class="modal-shell glass-modal"
      role="dialog"
      aria-modal="true"
      aria-labelledby="sponsor-title"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
      onkeydown={(e) => {
        if (e.key === 'Escape') appStore.sponsorModalOpen = false;
      }}
    >
      <header class="modal-head">
        <div class="head-copy">
          <span class="heart-pill">♡ Open Source · GNU GPLv3</span>
          <h2 id="sponsor-title">Support Strata Account Manager</h2>
        </div>
        <button
          type="button"
          class="icon-close"
          onclick={() => (appStore.sponsorModalOpen = false)}
          aria-label="Close"
        >
          ✕
        </button>
      </header>

      <div class="modal-body">
        <p class="lead">
          <strong>Strata Account Manager (SAM)</strong> is 100% free and open-source across Windows,
          macOS, Linux, Android, and iOS — with zero ads, zero paywalls, and zero hidden telemetry.
        </p>

        <div class="donate-grid">
          <div class="donate-card">
            <div class="card-top">
              <strong>VietQR / MB Bank</strong>
              <span class="sub-tag">Napas 24/7</span>
            </div>
            <div class="kv-list">
              <div><span>Bank</span><strong>MB Bank</strong></div>
              <div><span>Account</span><code>{MB_ACCOUNT}</code></div>
              <div><span>Name</span><strong>NGUYEN NHAT NAM THIEN</strong></div>
              <div><span>Memo</span><span>Support Strata Account Manager</span></div>
            </div>
            <button
              type="button"
              class="copy-btn"
              class:copied={copiedKey === 'bank'}
              onclick={() => void copyValue('bank', MB_ACCOUNT, 'MB Bank account number')}
            >
              {copiedKey === 'bank' ? 'Copied Account ✓' : 'Copy Account'}
            </button>
          </div>

          <div class="donate-card">
            <div class="card-top">
              <strong>EVM Crypto</strong>
              <span class="sub-tag">USDT / USDC / ETH</span>
            </div>
            <div class="chain-row">
              {#each EVM_CHAINS as chain (chain)}
                <span class="chain-pill">{chain}</span>
              {/each}
            </div>
            <div class="evm-box"><code>{EVM_ADDRESS}</code></div>
            <button
              type="button"
              class="copy-btn"
              class:copied={copiedKey === 'evm'}
              onclick={() => void copyValue('evm', EVM_ADDRESS, 'EVM wallet address')}
            >
              {copiedKey === 'evm' ? 'Copied Address ✓' : 'Copy Address'}
            </button>
          </div>
        </div>

        <p class="footnote">
          Starring on GitHub, joining our Discord community, or contributing voluntarily helps sustain
          5-OS CI builds and ongoing open-source maintenance.
        </p>
      </div>

      <footer class="modal-foot">
        <button type="button" class="btn-ghost" onclick={() => void openExternal(DISCORD_URL)}>
          Join Discord
        </button>
        <button type="button" class="btn-ghost" onclick={() => void openExternal(REPO_URL)}>
          Star on GitHub
        </button>
        <button type="button" class="btn-cta" onclick={() => void openExternal(DONATE_URL)}>
          ♡ Donate Page
        </button>
      </footer>
    </div>
  </div>
{/if}

<style>
  .modal-backdrop {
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

  .modal-shell {
    width: min(560px, calc(100vw - 28px));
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
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .head-copy { display: flex; flex-direction: column; gap: 6px; min-width: 0; }

  .heart-pill {
    align-self: flex-start;
    font-size: 11px;
    font-weight: 700;
    padding: 3px 10px;
    border-radius: 999px;
    background: rgba(244, 114, 182, 0.14);
    border: 1px solid rgba(244, 114, 182, 0.38);
    color: #f472b6;
  }

  .modal-head h2 {
    margin: 0;
    font-size: 17px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: var(--ink-1);
  }

  .icon-close {
    width: 30px;
    height: 30px;
    border-radius: 9px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-2);
    cursor: pointer;
    flex-shrink: 0;
  }

  .modal-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    -webkit-overflow-scrolling: touch;
    padding: 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .lead {
    margin: 0;
    font-size: 13px;
    line-height: 1.55;
    color: var(--ink-2);
  }

  .donate-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }

  .donate-card {
    padding: 14px;
    border-radius: 15px;
    background: var(--well);
    border: 1px solid var(--rim);
    box-shadow: var(--spec);
    display: flex;
    flex-direction: column;
    justify-content: space-between;
    gap: 10px;
    min-width: 0;
  }

  .card-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }
  .card-top strong { font-size: 13.5px; color: var(--ink-1); }
  .sub-tag {
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent);
  }

  .kv-list {
    display: flex;
    flex-direction: column;
    gap: 5px;
    font-size: 12px;
    color: var(--ink-2);
  }
  .kv-list > div {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }
  .kv-list > div > span:first-child {
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--ink-3);
  }
  .kv-list strong { color: var(--ink-1); font-size: 12px; }
  code {
    font-family: var(--font-mono);
    font-size: 12px;
    color: var(--accent);
    word-break: break-all;
  }

  .chain-row { display: flex; flex-wrap: wrap; gap: 5px; }
  .chain-pill {
    font-size: 10.5px;
    font-weight: 600;
    padding: 2px 7px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--rim);
    color: var(--ink-2);
  }

  .evm-box {
    padding: 9px 10px;
    border-radius: 10px;
    background: var(--surface);
    border: 1px solid var(--rim);
    line-height: 1.45;
  }

  .copy-btn {
    width: 100%;
    height: 36px;
    border-radius: 10px;
    border: 1px solid var(--rim-hover);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    transition: all 140ms ease;
  }
  .copy-btn:hover { background: var(--surface-hover); border-color: var(--accent-rim); }
  .copy-btn.copied {
    background: var(--live-soft);
    border-color: var(--live-rim);
    color: var(--live);
  }

  .footnote {
    margin: 0;
    font-size: 12px;
    color: var(--ink-3);
    line-height: 1.45;
  }

  .modal-foot {
    flex-shrink: 0;
    padding: 14px 20px calc(14px + env(safe-area-inset-bottom, 0px));
    border-top: 1px solid var(--rim);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
    flex-wrap: wrap;
  }

  .btn-ghost {
    height: 38px;
    padding: 0 14px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 560;
    cursor: pointer;
  }
  .btn-ghost:hover { background: var(--surface-hover); border-color: var(--rim-hover); }

  @media (max-width: 600px) {
    .donate-grid { grid-template-columns: 1fr; }
    .modal-foot { justify-content: stretch; }
    .modal-foot button { flex: 1 1 auto; }
  }
</style>
