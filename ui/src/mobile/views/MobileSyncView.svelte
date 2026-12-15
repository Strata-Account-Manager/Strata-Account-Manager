<!--
  Purpose-built Mobile Multi-Device E2E Sync workspace (Phone-PC, Phone-Phone, PC-PC)
  with 1-tap Clipboard Paste + automatic 6-digit PIN extraction, P2P QUIC/DERP status,
  Two-Way / directional One-Way sync selector, and instant Unpair controls.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-15): Update appStore.deviceName live when Device Name is saved or cleared so the mobile greeting updates immediately.
  - 1.0.3 (2026-12-15): Fix iOS Device Name & Interval row CSS specificity bug that clipped Save off-screen, and silence yellow sync failure toasts (log quietly to Live Console & browser console).
  - 1.0.2 (2026-12-15): Add native bottom-sheet confirmation for Unpair, Unpair All, and Confirm Peer Disconnect, display DisconnectedByPeer alert cards & Recent Disconnects history, and add Mobile sync interval setting.
  - 1.0.1 (2026-12-14): Subscribe to live sync events + Host offer auto-refresh, zero-typing automatic PIN extraction from pasted JSON, symmetric two-sided direction propagation + Flip button, and offline sync error alerts.
  - 1.0.0 (2026-12-14): Initial MobileSyncView designed specifically for iOS & Android touch screens.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import {
    samApi,
    type DevicePairingOffer,
    type DeviceSyncStateDto,
    type SyncMode,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { copyTextToClipboard } from '../../lib/utils/clipboard';

  let syncState = $state<DeviceSyncStateDto | null>(null);
  let pairTab = $state<'join' | 'host'>('join');
  let deviceName = $state('');
  let autoSyncEnabled = $state(true);
  let syncIntervalSecs = $state(30);
  let hostOffer = $state<DevicePairingOffer | null>(null);
  let joinOfferJson = $state('');
  let joinPin = $state('');
  let busy = $state(false);

  const parsedJoinOffer = $derived.by(() => {
    const raw = joinOfferJson.trim();
    if (!raw.startsWith('{')) return null;
    try {
      const obj = JSON.parse(raw) as Partial<DevicePairingOffer>;
      if (obj.offer_id && obj.host_public_key_b64) return obj;
    } catch {
      // Ignore partial JSON while pasting.
    }
    return null;
  });

  async function refreshState() {
    const prevCount = syncState?.peers.length ?? 0;
    const res = await samApi.syncGetState();
    if (res.ok && res.data) {
      syncState = res.data;
      if (!deviceName) deviceName = res.data.device_name;
      autoSyncEnabled = res.data.auto_sync_enabled;
      syncIntervalSecs = res.data.sync_interval_secs;
      if (hostOffer && res.data.peers.length > prevCount) {
        hostOffer = null;
      }
    }
  }

  onMount(() => {
    void refreshState();
  });

  $effect(() => {
    const _tick = appStore.syncEventTick;
    void _tick;
    void refreshState();
  });

  $effect(() => {
    if (!hostOffer) return;
    const id = setInterval(() => {
      void refreshState();
    }, 2500);
    return () => clearInterval(id);
  });

  function extractPinFromOfferText(raw: string) {
    try {
      const parsed = JSON.parse(raw.trim()) as Partial<DevicePairingOffer>;
      if (parsed.one_time_pin && /^\d{6}$/.test(parsed.one_time_pin)) {
        joinPin = parsed.one_time_pin;
      }
    } catch {
      // Ignore partial JSON while typing.
    }
  }

  async function pasteFromClipboard() {
    try {
      const text = await navigator.clipboard.readText();
      if (!text.trim()) {
        appStore.pushToast('warn', 'Clipboard is empty.');
        return;
      }
      joinOfferJson = text.trim();
      extractPinFromOfferText(joinOfferJson);
      appStore.pushToast('info', 'Pasted pairing code from clipboard.');
    } catch {
      appStore.pushToast('warn', 'Tap inside the box and paste manually.');
    }
  }

  async function saveSettings(nextAuto?: boolean) {
    const res = await samApi.syncUpdateSettings({
      deviceName: deviceName.trim(),
      autoSyncEnabled: nextAuto ?? autoSyncEnabled,
      syncIntervalSecs: Number(syncIntervalSecs) || 30,
    });
    if (res.ok && res.data) {
      syncState = res.data;
      deviceName = res.data.device_name;
      autoSyncEnabled = res.data.auto_sync_enabled;
      appStore.setDeviceNameLocal(res.data.device_name);
      appStore.pushToast('success', 'Sync settings saved.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving sync settings.');
    }
  }

  async function createOffer() {
    busy = true;
    const res = await samApi.syncCreatePairingOffer(180);
    busy = false;
    if (res.ok && res.data) {
      hostOffer = res.data;
      await refreshState();
      await copyTextToClipboard(JSON.stringify(res.data));
      appStore.pushToast('success', 'Pairing code created & copied! Keep SAM open until the other device pairs.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed creating pairing code.');
    }
  }

  async function joinDevice() {
    if (!joinOfferJson.trim()) {
      appStore.pushToast('warn', 'Paste the pairing code JSON first.');
      return;
    }
    const resolvedPin = joinPin.trim() || parsedJoinOffer?.one_time_pin || '';
    if (!resolvedPin) {
      appStore.pushToast('warn', 'JSON is missing one_time_pin — enter the 6-digit PIN manually.');
      return;
    }
    busy = true;
    const res = await samApi.syncJoinPairingOffer(joinOfferJson.trim(), resolvedPin);
    busy = false;
    if (res.ok && res.data) {
      joinOfferJson = '';
      joinPin = '';
      await refreshState();
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Paired with "${res.data.peer_name}" — merging accounts in Two-Way mode.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Pairing failed.');
    }
  }

  async function changeMode(sessionId: string, mode: SyncMode) {
    const res = await samApi.syncSetPeerMode(sessionId, mode);
    if (res.ok && res.data) {
      await refreshState();
      if (res.data.last_sync_error) {
        console.warn('[SAM Sync]', res.data.last_sync_error);
        void appStore.refreshLogs();
      } else {
        appStore.pushToast('success', `Updated direction on both devices with "${res.data.peer_name}".`);
      }
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating direction.');
    }
  }

  function flipDirection(sessionId: string, current: SyncMode) {
    const next: SyncMode =
      current === 'one_way_local_to_peer'
        ? 'one_way_peer_to_local'
        : current === 'one_way_peer_to_local'
          ? 'one_way_local_to_peer'
          : 'two_way';
    void changeMode(sessionId, next);
  }

  async function syncNow(sessionId?: string) {
    busy = true;
    const res = await samApi.syncRunNow(sessionId);
    busy = false;
    if (res.ok && res.data) {
      await refreshState();
      if (res.data.some((r) => r.local_modified)) await appStore.refreshAccounts();
      const failed = res.data.filter((r) => r.error);
      if (res.data.length === 0) {
        appStore.pushToast('info', 'No active paired devices to sync.');
      } else if (failed.length === 0) {
        const tx = [...new Set(res.data.map((r) => r.transport.toUpperCase()))].join('/');
        appStore.pushToast('success', `Synced ${res.data.length} device(s) via ${tx}.`);
      } else {
        console.warn('[SAM Sync]', `${failed[0].peer_name}: ${failed[0].error}`);
        void appStore.refreshLogs();
      }
    } else {
      console.warn('[SAM Sync]', res.error?.message ?? 'Sync failed.');
      void appStore.refreshLogs();
    }
  }

  async function unpair(sessionId: string, name: string) {
    const ok = await appStore.requestConfirm({
      title: `Disconnect "${name}"?`,
      message: `Immediately revoke sync for "${name}" and notify it that you disconnected.`,
      detail: 'If the other device is offline, it will see the disconnect status as soon as it tries to reconnect.',
      confirmLabel: 'Confirm Unpair',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.syncUnpairDevice(sessionId);
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      const ts = res.data?.disconnected_at_utc ? new Date(res.data.disconnected_at_utc).toLocaleTimeString() : 'now';
      appStore.pushToast('info', `Disconnected "${name}" at ${ts}.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed unpairing device.');
    }
  }

  async function confirmPeerDisconnect(sessionId: string, name: string, byName: string | null) {
    const ok = await appStore.requestConfirm({
      title: `Confirm Disconnect from "${name}"?`,
      message: `"${byName ?? name}" disconnected from this device. Tap Confirm to remove this pairing.`,
      confirmLabel: 'Confirm Disconnect',
      tone: 'warn',
    });
    if (!ok) return;
    const res = await samApi.syncConfirmPeerDisconnect(sessionId);
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      appStore.pushToast('info', `Confirmed disconnect and removed "${name}".`);
    }
  }

  async function dismissDisconnectNotice(sessionId?: string) {
    const res = await samApi.syncDismissDisconnectNotice(sessionId);
    if (res.ok) await refreshState();
  }

  async function unpairAll() {
    const count = syncState?.peers.length ?? 0;
    const ok = await appStore.requestConfirm({
      title: `Disconnect All ${count} Device(s)?`,
      message: 'Every paired device will be immediately revoked and notified.',
      confirmLabel: 'Unpair All',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.syncUnpairAll();
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      appStore.pushToast('info', `Disconnected ${res.data ?? 0} device(s).`);
    }
  }

  const localName = $derived(syncState?.device_name || 'This Phone');
</script>

<section class="mob-sync">
  <div class="status-strip">
    <span class="pill" class:ok={syncState?.p2p_ready}>
      {syncState?.p2p_ready ? 'P2P QUIC + DERP Ready' : 'Starting P2P…'}
    </span>
    <span class="pill" class:ok={syncState?.listener_running}>
      LAN {syncState?.lan_ip ?? '…'}:{syncState?.listen_port ?? 7964}
    </span>
  </div>

  <article class="card">
    <label class="switch-row">
      <div>
        <strong>Automatic Background Sync</strong>
        <span>Syncs automatically on LAN or across 4G/Wi-Fi via P2P QUIC + DERP</span>
      </div>
      <input
        type="checkbox"
        bind:checked={autoSyncEnabled}
        onchange={() => saveSettings(autoSyncEnabled)}
      />
    </label>

    <div class="sync-fields">
      <label class="field-lbl">
        <span>Device Name (updates greeting live)</span>
        <input class="in" type="text" bind:value={deviceName} placeholder="Device Name (blank = time-only greeting)" />
      </label>
      <div class="interval-row">
        <label class="field-lbl int-field">
          <span>Interval (sec)</span>
          <input class="in int-in" type="number" min="10" max="3600" bind:value={syncIntervalSecs} aria-label="Sync interval seconds" />
        </label>
        <button type="button" class="btn ghost save-btn" onclick={() => saveSettings()}>Save</button>
      </div>
    </div>
  </article>

  <article class="card">
    <div class="seg">
      <button type="button" class:active={pairTab === 'join'} onclick={() => (pairTab = 'join')}>
        Join Device (Paste Code)
      </button>
      <button type="button" class:active={pairTab === 'host'} onclick={() => (pairTab = 'host')}>
        Host (Create Code)
      </button>
    </div>

    {#if pairTab === 'join'}
      <p class="sub">
        Connect both devices to the same Wi-Fi, paste the Pairing Code JSON below — the 6-digit PIN is extracted automatically.
      </p>
      <button type="button" class="btn ghost full" onclick={pasteFromClipboard}>Paste Code from Clipboard</button>
      <textarea
        class="area mono"
        rows="3"
        bind:value={joinOfferJson}
        oninput={() => extractPinFromOfferText(joinOfferJson)}
        placeholder="Paste pairing code JSON here…"
      ></textarea>
      {#if parsedJoinOffer?.one_time_pin}
        <div class="auto-pin">
          ✓ Host: <strong>{parsedJoinOffer.host_name ?? 'SAM Device'}</strong> • PIN auto-extracted
        </div>
      {:else}
        <input class="in" type="text" inputmode="numeric" maxlength="6" bind:value={joinPin} placeholder="6-digit PIN (auto-extracted from JSON)" />
      {/if}
      <button type="button" class="btn primary full" disabled={busy || !joinOfferJson.trim()} onclick={joinDevice}>
        {busy ? 'Pairing & Merging…' : 'Pair Device on Same LAN'}
      </button>
    {:else}
      <p class="sub">
        Generate a 3-minute code &amp; PIN. Keep SAM open in the foreground on this phone while the other device pairs.
      </p>
      <button type="button" class="btn primary full" disabled={busy} onclick={createOffer}>
        Generate &amp; Copy Pairing Code
      </button>
      {#if hostOffer}
        <div class="offer">
          <div class="pin-big">{hostOffer.one_time_pin}</div>
          <span class="meta">6-Digit PIN • {hostOffer.lan_endpoint}</span>
          <button
            type="button"
            class="btn ghost full"
            onclick={() => {
              if (hostOffer) void copyTextToClipboard(JSON.stringify(hostOffer));
              appStore.pushToast('info', 'Copied pairing code JSON.');
            }}
          >
            Copy Pairing Code Again
          </button>
        </div>
      {/if}
    {/if}
  </article>

  <article class="card">
    <div class="peers-top">
      <h3>Paired Devices ({syncState?.peers.length ?? 0})</h3>
      <div class="top-btns">
        <button type="button" class="mini" disabled={busy || (syncState?.peers.length ?? 0) === 0} onclick={() => syncNow()}>
          Sync All
        </button>
        {#if (syncState?.peers.length ?? 0) > 0}
          <button type="button" class="mini danger" disabled={busy} onclick={unpairAll}>Unpair All</button>
        {/if}
      </div>
    </div>

    {#if !syncState || syncState.peers.length === 0}
      <p class="sub">No paired devices yet. Pair with your PC or another phone on the same Wi-Fi above.</p>
    {:else}
      {#each syncState.peers as peer (peer.session_id)}
        {@const remoteDisc = peer.peer_status === 'disconnected_by_peer'}
        <div class="peer" class:peer-disc={remoteDisc}>
          <div class="peer-head">
            <span class="kind">{peer.peer_kind === 'mobile' ? 'Mobile' : 'Desktop'}</span>
            <strong>{peer.peer_name}</strong>
            {#if remoteDisc}
              <span class="disc-pill">Disconnected</span>
            {/if}
          </div>
          {#if remoteDisc}
            <div class="disc-msg">
              Disconnected by <strong>{peer.disconnected_by_name ?? peer.peer_name}</strong>
              {#if peer.disconnected_at_utc}
                at <strong>{new Date(peer.disconnected_at_utc).toLocaleString()}</strong>
              {/if}
              — tap below to confirm removal.
            </div>
            <button
              type="button"
              class="btn danger-full"
              disabled={busy}
              onclick={() => confirmPeerDisconnect(peer.session_id, peer.peer_name, peer.disconnected_by_name)}
            >
              Confirm Disconnect &amp; Remove
            </button>
          {:else}
            <span class="meta">
              {#if peer.iroh_node_id}Cross-Net P2P Ready • {/if}
              {peer.last_sync_utc
                ? `Synced ${new Date(peer.last_sync_utc).toLocaleTimeString()} (${(peer.last_sync_transport ?? 'p2p').toUpperCase()})`
                : 'Not synced yet'}
            </span>
            {#if peer.last_sync_error}
              <div class="sync-err">⚠ {peer.last_sync_error}</div>
            {/if}

            <select
              class="in"
              aria-label={`Sync direction for ${peer.peer_name}`}
              value={peer.sync_mode}
              onchange={(e) => changeMode(peer.session_id, e.currentTarget.value as SyncMode)}
            >
              <option value="two_way">Two-Way Merge ({localName} ↔ {peer.peer_name})</option>
              <option value="one_way_local_to_peer">One-Way ({localName} → {peer.peer_name})</option>
              <option value="one_way_peer_to_local">One-Way ({peer.peer_name} → {localName})</option>
              <option value="paused">Paused (Off)</option>
            </select>

            <div class="peer-btns">
              {#if peer.sync_mode === 'one_way_local_to_peer' || peer.sync_mode === 'one_way_peer_to_local'}
                <button type="button" class="mini" disabled={busy} onclick={() => flipDirection(peer.session_id, peer.sync_mode)}>
                  ⇄ Flip
                </button>
              {/if}
              <button type="button" class="mini" disabled={busy || peer.sync_mode === 'paused'} onclick={() => syncNow(peer.session_id)}>
                Sync Now
              </button>
              <button type="button" class="mini danger" disabled={busy} onclick={() => unpair(peer.session_id, peer.peer_name)}>
                Unpair
              </button>
            </div>
          {/if}
        </div>
      {/each}
    {/if}

    {#if (syncState?.recent_disconnects?.length ?? 0) > 0}
      <div class="disc-hist">
        <div class="peers-top">
          <h4>Recent Disconnects</h4>
          <button type="button" class="mini" onclick={() => dismissDisconnectNotice()}>Clear</button>
        </div>
        {#each syncState?.recent_disconnects ?? [] as notice (notice.session_id)}
          <div class="disc-hist-row">
            <span>
              Disconnected <strong>{notice.peer_name}</strong> at {new Date(notice.disconnected_at_utc).toLocaleString()}
            </span>
            <button type="button" class="mini" onclick={() => dismissDisconnectNotice(notice.session_id)}>OK</button>
          </div>
        {/each}
      </div>
    {/if}
  </article>
</section>

<style>
  .mob-sync {
    padding: 12px 12px 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .status-strip { display: flex; flex-wrap: wrap; gap: 6px; }
  .pill {
    font-size: 11.5px;
    font-weight: 600;
    padding: 5px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-muted);
  }
  .pill.ok { background: rgba(48, 209, 88, 0.14); color: var(--sam-green); }

  .auto-pin {
    font-size: 12.5px;
    color: var(--sam-green);
    background: rgba(48, 209, 88, 0.12);
    border: 1px solid rgba(48, 209, 88, 0.28);
    border-radius: 10px;
    padding: 8px 10px;
  }

  .sync-err {
    font-size: 12px;
    color: var(--sam-amber);
    background: rgba(255, 159, 10, 0.12);
    border: 1px solid rgba(255, 159, 10, 0.28);
    border-radius: 9px;
    padding: 7px 9px;
    line-height: 1.4;
  }

  .card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: 16px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .switch-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
  }
  .switch-row strong { display: block; font-size: 14px; }
  .switch-row span { display: block; font-size: 12px; color: var(--sam-muted); margin-top: 2px; }
  .switch-row input { width: 22px; height: 22px; flex-shrink: 0; }

  .sync-fields { display: flex; flex-direction: column; gap: 10px; }
  .field-lbl { display: flex; flex-direction: column; gap: 5px; font-size: 11.5px; color: var(--sam-muted); min-width: 0; }
  .interval-row { display: flex; align-items: flex-end; gap: 8px; }
  .int-field { flex: 1 1 120px; min-width: 0; }
  .save-btn { min-width: 92px; height: 42px; }
  .peer.peer-disc { border-color: rgba(255, 69, 58, 0.55); background: rgba(255, 69, 58, 0.09); }
  .disc-pill { font-size: 10.5px; font-weight: 700; padding: 2px 8px; border-radius: 999px; background: rgba(255, 69, 58, 0.22); color: var(--sam-red); margin-left: auto; }
  .disc-msg { font-size: 12.5px; color: #ffb4ae; line-height: 1.45; }
  .btn.danger-full { width: 100%; height: 44px; background: var(--sam-red); color: #fff; border: none; }
  .disc-hist { margin-top: 4px; padding: 10px; border-radius: 11px; background: rgba(255, 159, 10, 0.08); border: 1px solid rgba(255, 159, 10, 0.3); display: flex; flex-direction: column; gap: 8px; }
  .disc-hist h4 { margin: 0; font-size: 12.5px; color: var(--sam-amber); }
  .disc-hist-row { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 12px; color: var(--sam-muted); }
  .in, .area {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
    padding: 10px 12px;
    border-radius: 11px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
  }
  .in { height: 42px; }
  .in.int-in { text-align: center; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }

  .seg {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 6px;
    padding: 4px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.04);
    border: 1px solid var(--sam-border);
  }
  .seg button {
    min-height: 38px;
    border: none;
    border-radius: 9px;
    background: transparent;
    color: var(--sam-muted);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .seg button.active { background: rgba(127, 178, 255, 0.2); color: var(--sam-ink); }

  .sub { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }
  .meta { font-size: 11.5px; color: var(--sam-dim); }

  .offer {
    padding: 14px;
    border-radius: 12px;
    background: var(--sam-bg);
    border: 1px solid rgba(48, 209, 88, 0.35);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    text-align: center;
  }
  .pin-big { font-size: 30px; font-weight: 800; letter-spacing: 0.2em; color: var(--sam-green); }

  .peers-top { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  h3 { margin: 0; font-size: 14.5px; }
  .top-btns, .peer-btns { display: flex; gap: 6px; }

  .peer {
    padding: 12px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .peer-head { display: flex; align-items: center; gap: 8px; font-size: 14px; }
  .kind { font-size: 10.5px; font-weight: 700; padding: 2px 8px; border-radius: 999px; background: rgba(127, 178, 255, 0.16); color: var(--sam-blue); }
  .peer-btns .mini { flex: 1; height: 36px; }

  .btn {
    height: 42px;
    padding: 0 16px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    font-size: 13.5px;
    font-weight: 700;
    cursor: pointer;
    flex-shrink: 0;
  }
  .btn.full { width: 100%; height: 46px; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  .btn:disabled { opacity: 0.45; }

  .mini {
    height: 32px;
    padding: 0 12px;
    border-radius: 9px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .mini.danger { border-color: rgba(255, 69, 58, 0.45); background: transparent; color: var(--sam-red); }
  .mini:disabled { opacity: 0.4; }
</style>
