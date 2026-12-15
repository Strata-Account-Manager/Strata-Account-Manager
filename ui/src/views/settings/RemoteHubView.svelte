<!--
  Multi-Device E2E Sync, Mobile Companion QR Pairing, and hardened Local Loopback HTTP API hub.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.3 (2026-12-15): Hydrate active Loopback API state & paired companion devices on mount so switching tabs never resets server toggle status.
  - 1.0.2 (2026-12-14): Clamp grid minimum width and stack inputs/permissions cleanly below 820px for mobile viewports.
  - 1.0.1 (2026-12-14): Mount full DeviceSyncPanel for multi-device LAN pairing, Two-Way / directional One-Way sync, cross-network E2E relay, and unpair controls.
  - 1.0.0 (2026-12-13): Initial RemoteHubView for X25519 QR pairing and 127.0.0.1 Bearer API controls.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import { samApi, type QrPairingPayload } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import DeviceSyncPanel from './DeviceSyncPanel.svelte';

  let qrOffer = $state<QrPairingPayload | null>(null);
  let pairedDevices = $state<Array<[string, string]>>([]);

  let loopbackEnabled = $state(false);
  let loopbackPort = $state(7963);
  let bearerToken = $state('');
  let allowGetAccounts = $state(true);
  let allowLaunch = $state(false);
  let allowEdit = $state(false);
  let allowGetCookie = $state(false);
  let boundAddr = $state<string | null>(null);

  onMount(async () => {
    const [sumRes, listRes] = await Promise.all([
      samApi.systemGetRuntimeSummary(),
      samApi.systemListPairedDevices(),
    ]);
    if (sumRes.ok && sumRes.data) {
      appStore.runtimeSummary = sumRes.data;
      loopbackEnabled = sumRes.data.loopback_api_running;
      boundAddr = sumRes.data.loopback_api_addr;
    }
    if (listRes.ok && listRes.data) {
      pairedDevices = listRes.data;
    }
  });

  async function createQrOffer() {
    const res = await samApi.systemCreateMobilePairingQr(180);
    if (res.ok && res.data) {
      qrOffer = res.data;
      appStore.pushToast('success', 'Generated one-time X25519 QR pairing offer.');
    }
    const list = await samApi.systemListPairedDevices();
    if (list.ok && list.data) pairedDevices = list.data;
  }

  async function toggleLoopback() {
    const next = !loopbackEnabled;
    const res = await samApi.systemToggleLoopbackApi(next, loopbackPort, bearerToken || undefined, {
      allow_get_accounts: allowGetAccounts,
      allow_launch: allowLaunch,
      allow_edit: allowEdit,
      allow_get_cookie: allowGetCookie,
    });
    if (res.ok) {
      loopbackEnabled = next;
      boundAddr = res.data;
      appStore.pushToast('info', next ? `Loopback API active on http://${boundAddr}` : 'Loopback API stopped.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed toggling Loopback API.');
    }
  }
</script>

<section class="view">
  <h1>{EN.remote.title}</h1>

  <DeviceSyncPanel />

  <div class="grid">
    <article class="card">
      <h2>{EN.remote.qrTitle}</h2>
      <p>{EN.remote.qrSubtitle}</p>
      <button type="button" class="btn primary" onclick={createQrOffer}>{EN.remote.generateQr}</button>

      {#if qrOffer}
        <div class="qr-box">
          <div class="pin">PIN: <strong>{qrOffer.one_time_pin}</strong></div>
          <div class="meta">Endpoint: {qrOffer.desktop_endpoint}</div>
          <div class="meta mono">PubKey: {qrOffer.desktop_public_key_b64.slice(0, 28)}…</div>
        </div>
      {/if}

      {#if pairedDevices.length > 0}
        <div class="devices">
          {#each pairedDevices as [sid, name]}
            <div class="dev-row">
              <span>{name}</span>
              <button
                type="button"
                class="mini"
                onclick={async () => {
                  await samApi.systemRevokePairedDevice(sid);
                  pairedDevices = pairedDevices.filter((d) => d[0] !== sid);
                }}
              >
                Revoke
              </button>
            </div>
          {/each}
        </div>
      {/if}
    </article>

    <article class="card">
      <h2>{EN.remote.loopbackTitle}</h2>
      <p>{EN.remote.loopbackSubtitle}</p>

      <div class="form-row">
        <input class="input" type="number" bind:value={loopbackPort} min="1024" max="65535" />
        <input
          class="input wide"
          type="password"
          bind:value={bearerToken}
          placeholder="Bearer Token (auto-generated if blank)"
        />
      </div>

      <div class="perms">
        <label><input type="checkbox" bind:checked={allowGetAccounts} /> AllowGetAccounts</label>
        <label><input type="checkbox" bind:checked={allowLaunch} /> AllowLaunch</label>
        <label><input type="checkbox" bind:checked={allowEdit} /> AllowEdit</label>
        <label><input type="checkbox" bind:checked={allowGetCookie} /> AllowGetCookie</label>
      </div>

      <button type="button" class="btn" class:primary={!loopbackEnabled} onclick={toggleLoopback}>
        {loopbackEnabled ? `Stop Server (${boundAddr ?? '127.0.0.1'})` : 'Start Loopback API'}
      </button>
    </article>
  </div>
</section>

<style>
  .view {
    height: 100%;
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    gap: 16px;
    overflow-y: auto;
  }

  h1 { margin: 0; font-size: 20px; }

  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 340px), 1fr));
    gap: 16px;
  }

  .card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: var(--sam-radius-md);
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .card h2 { margin: 0; font-size: 16px; }
  .card p { margin: 0; font-size: 13px; color: var(--sam-muted); line-height: 1.5; }

  .qr-box {
    padding: 14px;
    border-radius: var(--sam-radius-sm);
    background: var(--sam-bg);
    border: 1px solid var(--sam-border-strong);
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pin { font-size: 16px; color: var(--sam-green); }
  .meta { font-size: 12px; color: var(--sam-muted); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }

  .form-row { display: flex; gap: 8px; }
  .input {
    height: 36px;
    padding: 0 12px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 13px;
    width: 110px;
  }
  .input.wide { flex: 1; }

  .perms {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
    font-size: 12.5px;
    color: var(--sam-muted);
  }

  .btn {
    height: 36px;
    padding: 0 16px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    align-self: flex-start;
  }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }

  .dev-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: 8px 10px;
    border-radius: 8px;
    background: rgba(255, 255, 255, 0.04);
    font-size: 12.5px;
  }

  .mini {
    height: 26px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid rgba(255, 69, 58, 0.4);
    background: transparent;
    color: var(--sam-red);
    cursor: pointer;
  }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .grid { grid-template-columns: 1fr; }
    .card { padding: 14px; }
    .form-row { flex-direction: column; }
    .input { width: 100%; }
    .perms { grid-template-columns: 1fr; }
  }
</style>
