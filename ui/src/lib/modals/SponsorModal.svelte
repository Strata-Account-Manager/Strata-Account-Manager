<!--
  Tasteful GPLv3 open-source sponsorship modal (strict 3-tier Header/Body/Footer layout).
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-15): Initial SponsorModal allowing users to support open-source SAM maintenance voluntarily.
-->
<script lang="ts">
  import { samApi } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';

  const REPO_URL = 'https://github.com/Strata-Account-Manager/Strata-Account-Manager';
  const SPONSOR_URL = 'https://github.com/sponsors/ShirozNguyen';

  async function openExternal(url: string) {
    const res = await samApi.systemOpenExternalUrl(url);
    if (!res.ok || res.data === false) {
      window.open(url, '_blank', 'noopener,noreferrer');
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
          <span class="heart-pill">♡ Open Source</span>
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
          <strong>Strata Account Manager (SAM)</strong> is 100% free, transparent, and open-source
          under GNU GPLv3 — with zero ads, zero paywalls, and zero hidden telemetry.
        </p>

        <div class="perks-box">
          <div class="perk">
            <strong>5-OS Native Builds</strong>
            <span>CI-signed portable builds for Windows, macOS, Linux (Sober), Android, and iOS.</span>
          </div>
          <div class="perk">
            <strong>Community-First Security</strong>
            <span>Argon2id + AES-256-GCM vault, E2E P2P device sync, and zero-leak credential hygiene.</span>
          </div>
        </div>

        <p class="footnote">
          Starring the repository or sponsoring helps cover CI macOS/iOS build minutes and ongoing maintenance.
        </p>
      </div>

      <footer class="modal-foot">
        <button
          type="button"
          class="btn-ghost"
          onclick={() => openExternal(REPO_URL)}
        >
          Star on GitHub
        </button>
        <button
          type="button"
          class="btn-cta"
          onclick={() => openExternal(SPONSOR_URL)}
        >
          ♡ Sponsor Project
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
    background: rgba(5, 7, 12, 0.66);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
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
    align-items: flex-start;
    justify-content: space-between;
    gap: 12px;
  }

  .head-copy {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .heart-pill {
    align-self: flex-start;
    font-size: 11px;
    font-weight: 700;
    padding: 3px 9px;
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
    padding: 16px 20px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .lead {
    margin: 0;
    font-size: 13.5px;
    line-height: 1.55;
    color: var(--ink-2);
  }

  .perks-box {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .perk {
    padding: 12px 14px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .perk strong { font-size: 13px; color: var(--ink-1); }
  .perk span { font-size: 12px; color: var(--ink-2); line-height: 1.45; }

  .footnote {
    margin: 0;
    font-size: 12px;
    color: var(--ink-3);
    line-height: 1.45;
  }

  .modal-foot {
    flex-shrink: 0;
    padding: 14px 20px;
    border-top: 1px solid var(--rim);
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    flex-wrap: wrap;
  }

  .btn-ghost {
    height: 38px;
    padding: 0 15px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 13px;
    font-weight: 560;
    cursor: pointer;
  }
</style>
