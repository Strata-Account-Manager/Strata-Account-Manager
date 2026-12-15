<!--
  Multi-Device E2E Sync workspace (Phone-PC, Phone-Phone, PC-PC) with same-LAN pairing,
  Two-Way / directional One-Way sync selection, cross-network E2E relay fallback, and unpair controls.
  @version 1.0.9
  Changelog:
  - 1.0.9 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.8 (2026-12-15): Update appStore.deviceName live when Device Name is saved or cleared, remove hardcoded personal name placeholder, and align copy with Hotbar navigation.
  - 1.0.7 (2026-12-15): Silence yellow sync failure toast popups and route peer unreachable errors cleanly to Live Console, browser console, and inline peer status cards.
  - 1.0.6 (2026-12-15): Use cross-platform copyTextToClipboard helper for pairing code JSON copy reliability across all desktop WebViews.
  - 1.0.5 (2026-12-15): Add native confirmation modal for Unpair, Unpair All, and Confirm Peer Disconnect, display dedicated DisconnectedByPeer alert cards with timestamps, and show Recent Disconnects history with Dismiss.
  - 1.0.4 (2026-12-14): Subscribe to live sync events + Host offer auto-refresh so both devices update instantly, auto-extract PIN without manual typing, add symmetric 2-sided direction propagation + Flip button, and display offline sync error badges.
  - 1.0.3 (2026-12-14): Auto-extract 6-digit PIN when pasting a Pairing Offer JSON and explain automatic firewall-proof P2P QUIC pairing fallback.
  - 1.0.2 (2026-12-14): Clamp DeviceSyncPanel grids, inputs, and peer direction selects cleanly below 820px for iOS/Android screens.
  - 1.0.1 (2026-12-14): Surface live P2P QUIC MagicSock + DERP Mesh badge and per-peer P2P cross-network readiness.
  - 1.0.0 (2026-12-14): Initial DeviceSyncPanel supporting full Remote Hub mode and compact Settings mode.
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

  interface Props {
    compact?: boolean;
  }

  let { compact = false }: Props = $props();

  let syncState = $state<DeviceSyncStateDto | null>(null);
  let deviceName = $state('');
  let autoSyncEnabled = $state(true);
  let syncIntervalSecs = $state(30);
  let relayUrl = $state('');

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
      relayUrl = res.data.default_relay_url ?? '';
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

  async function saveSettings(overrideAuto?: boolean) {
    const nextAuto = overrideAuto ?? autoSyncEnabled;
    const res = await samApi.syncUpdateSettings({
      deviceName: deviceName.trim(),
      autoSyncEnabled: nextAuto,
      syncIntervalSecs: Number(syncIntervalSecs) || 30,
      defaultRelayUrl: relayUrl.trim(),
    });
    if (res.ok && res.data) {
      syncState = res.data;
      deviceName = res.data.device_name;
      autoSyncEnabled = res.data.auto_sync_enabled;
      appStore.setDeviceNameLocal(res.data.device_name);
      appStore.pushToast('success', 'Multi-Device Sync settings saved.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving sync settings.');
    }
  }

  async function generateOffer() {
    busy = true;
    const res = await samApi.syncCreatePairingOffer(180);
    busy = false;
    if (res.ok && res.data) {
      hostOffer = res.data;
      await refreshState();
      appStore.pushToast('success', 'Generated 3-minute same-LAN pairing code & 6-digit PIN.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed generating pairing code.');
    }
  }

  async function copyOfferJson() {
    if (!hostOffer) return;
    const copied = await copyTextToClipboard(JSON.stringify(hostOffer));
    appStore.pushToast(copied ? 'info' : 'warn', copied ? 'Copied pairing code JSON to clipboard.' : 'Could not write to clipboard.');
  }

  function handleOfferPaste() {
    try {
      const parsed = JSON.parse(joinOfferJson.trim()) as Partial<DevicePairingOffer>;
      if (parsed.one_time_pin && /^\d{6}$/.test(parsed.one_time_pin)) {
        joinPin = parsed.one_time_pin;
      }
    } catch {
      // Ignore incomplete JSON while user types.
    }
  }

  async function joinDevice() {
    if (!joinOfferJson.trim()) {
      appStore.pushToast('warn', 'Paste the Pairing Code JSON from the host device first.');
      return;
    }
    const autoPin = parsedJoinOffer?.one_time_pin ?? '';
    const resolvedPin = joinPin.trim() || autoPin;
    if (!resolvedPin) {
      appStore.pushToast('warn', 'Pairing JSON is missing one_time_pin — enter the 6-digit PIN manually.');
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
      appStore.pushToast('error', res.error?.message ?? 'LAN pairing failed.');
    }
  }

  async function changePeerMode(sessionId: string, mode: SyncMode) {
    const res = await samApi.syncSetPeerMode(sessionId, mode);
    if (res.ok && res.data) {
      await refreshState();
      if (res.data.last_sync_error) {
        console.warn('[SAM Sync]', res.data.last_sync_error);
        void appStore.refreshLogs();
      } else {
        appStore.pushToast('success', `Synced new direction with "${res.data.peer_name}" on both devices.`);
      }
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating sync direction.');
    }
  }

  function flipDirection(sessionId: string, current: SyncMode) {
    const next: SyncMode =
      current === 'one_way_local_to_peer'
        ? 'one_way_peer_to_local'
        : current === 'one_way_peer_to_local'
          ? 'one_way_local_to_peer'
          : 'two_way';
    void changePeerMode(sessionId, next);
  }

  async function runSyncNow(sessionId?: string) {
    busy = true;
    const res = await samApi.syncRunNow(sessionId);
    busy = false;
    if (res.ok && res.data) {
      await refreshState();
      if (res.data.some((r) => r.local_modified)) {
        await appStore.refreshAccounts();
      }
      const failed = res.data.filter((r) => r.error);
      if (res.data.length === 0) {
        appStore.pushToast('info', 'No active (non-paused) paired devices to sync.');
      } else if (failed.length === 0) {
        const transports = [...new Set(res.data.map((r) => r.transport.toUpperCase()))].join('/');
        appStore.pushToast('success', `Synced ${res.data.length} device(s) via ${transports}.`);
      } else {
        console.warn('[SAM Sync]', `Sync partial: ${failed[0].peer_name} — ${failed[0].error}`);
        void appStore.refreshLogs();
      }
    } else {
      console.warn('[SAM Sync]', res.error?.message ?? 'Sync failed.');
      void appStore.refreshLogs();
    }
  }

  async function unpairPeer(sessionId: string, name: string) {
    const ok = await appStore.requestConfirm({
      title: `Disconnect "${name}"?`,
      message: `This immediately revokes sync access for "${name}" and notifies it that you disconnected.`,
      detail: 'If the device is offline, it will receive the disconnect notice the next time it tries to connect.',
      confirmLabel: 'Confirm Unpair',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.syncUnpairDevice(sessionId);
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      const ts = res.data?.disconnected_at_utc ? new Date(res.data.disconnected_at_utc).toLocaleTimeString() : 'now';
      appStore.pushToast('info', `Disconnected device "${name}" at ${ts}.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed unpairing device.');
    }
  }

  async function confirmPeerDisconnect(sessionId: string, name: string, byName: string | null) {
    const ok = await appStore.requestConfirm({
      title: `Confirm Disconnect from "${name}"?`,
      message: `"${byName ?? name}" disconnected from this device. Confirming will remove this pairing cleanly.`,
      confirmLabel: 'Confirm Disconnect',
      tone: 'warn',
    });
    if (!ok) return;
    const res = await samApi.syncConfirmPeerDisconnect(sessionId);
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      appStore.pushToast('info', `Confirmed disconnect and removed "${name}".`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed confirming disconnect.');
    }
  }

  async function dismissDisconnectNotice(sessionId?: string) {
    const res = await samApi.syncDismissDisconnectNotice(sessionId);
    if (res.ok) await refreshState();
  }

  async function unpairAll() {
    const count = syncState?.peers.length ?? 0;
    const ok = await appStore.requestConfirm({
      title: `Disconnect All ${count} Paired Device(s)?`,
      message: 'Every paired device will be immediately revoked and notified of the disconnect.',
      confirmLabel: 'Unpair All',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.syncUnpairAll();
    if (res.ok) {
      await refreshState();
      await appStore.refreshSyncBadgeCount();
      appStore.pushToast('info', `Disconnected ${res.data ?? 0} device(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed unpairing all devices.');
    }
  }

  const localLabel = $derived(syncState?.device_name || 'This Device');
</script>

<article class="sync-card">
  <header class="sync-head">
    <div>
      <h2>Multi-Device E2E Sync</h2>
      <p class="sub">
        Pair multiple devices (Phone ↔ PC, Phone ↔ Phone, PC ↔ PC) on the same LAN. Once paired, devices sync
        automatically via Direct LAN or zero-config P2P QUIC (UDP Hole Punching + DERP Relay) across different networks.
      </p>
    </div>
    <div class="badges">
      <span class="badge" class:ok={syncState?.p2p_ready}>
        {syncState?.p2p_ready ? 'P2P QUIC + DERP: Ready' : 'P2P QUIC: Starting…'}
      </span>
      <span class="badge" class:ok={syncState?.listener_running}>
        {syncState?.listener_running
          ? `LAN ${syncState.lan_ip}:${syncState.listen_port}`
          : 'LAN Listener Idle'}
      </span>
    </div>
  </header>

  <div class="settings-grid">
    <label class="toggle-row">
      <input
        type="checkbox"
        bind:checked={autoSyncEnabled}
        onchange={() => saveSettings(autoSyncEnabled)}
      />
      <span><strong>Automatic Background Sync</strong> (turn off for manual sync only)</span>
    </label>

    <div class="inline-fields">
      <label class="field">
        <span>This Device Name (updates greeting live)</span>
        <input class="input" type="text" bind:value={deviceName} placeholder="e.g. Studio-Workstation (blank = time-only greeting)" />
      </label>
      <label class="field small-field">
        <span>Interval (sec)</span>
        <input class="input" type="number" min="10" max="3600" bind:value={syncIntervalSecs} />
      </label>
      <label class="field wide-field">
        <span>Custom Blind Relay URL (optional advanced override)</span>
        <input
          class="input"
          type="url"
          bind:value={relayUrl}
          placeholder="Leave blank to use built-in P2P QUIC + DERP automatically"
        />
      </label>
      <button type="button" class="btn ghost" onclick={() => saveSettings()}>Save Sync Settings</button>
    </div>
  </div>

  {#if !compact}
    <div class="pair-grid">
      <div class="sub-card">
        <h3>1. Host Pairing (Same LAN Required)</h3>
        <p class="sub">Generate a one-time LAN code &amp; 6-digit PIN so another SAM device on this Wi-Fi/LAN can pair.</p>
        <div class="btn-row">
          <button type="button" class="btn primary" disabled={busy} onclick={generateOffer}>
            Generate LAN Pairing Code
          </button>
          {#if hostOffer}
            <button type="button" class="btn ghost" onclick={copyOfferJson}>Copy Pairing Code</button>
          {/if}
        </div>
        {#if hostOffer}
          <div class="offer-box">
            <div class="pin">6-Digit PIN: <strong>{hostOffer.one_time_pin}</strong></div>
            <div class="meta">Host: {hostOffer.host_name} ({hostOffer.host_kind}) • {hostOffer.lan_endpoint}</div>
            <textarea class="area mono" rows="3" readonly value={JSON.stringify(hostOffer)}></textarea>
          </div>
        {/if}
      </div>

      <div class="sub-card">
        <h3>2. Join Device on Same LAN</h3>
        <p class="sub">Just paste the Pairing Code JSON from the host device — the 6-digit PIN is extracted automatically.</p>
        <textarea
          class="area mono"
          rows="3"
          bind:value={joinOfferJson}
          oninput={handleOfferPaste}
          placeholder="Paste pairing code JSON here…"
        ></textarea>
        {#if parsedJoinOffer?.one_time_pin}
          <div class="auto-pin-badge">
            ✓ Host: <strong>{parsedJoinOffer.host_name ?? 'SAM Device'}</strong> • PIN auto-extracted
          </div>
        {/if}
        <div class="btn-row">
          {#if !parsedJoinOffer?.one_time_pin}
            <input class="input pin-input" type="text" maxlength="6" bind:value={joinPin} placeholder="6-digit PIN (auto)" />
          {/if}
          <button type="button" class="btn primary" disabled={busy || !joinOfferJson.trim()} onclick={joinDevice}>
            {busy ? 'Pairing & Merging…' : 'Pair Device on LAN'}
          </button>
        </div>
      </div>
    </div>
  {/if}

  <div class="peers-section">
    <div class="peers-head">
      <h3>Paired Devices ({syncState?.peers.length ?? 0})</h3>
      <div class="btn-row">
        <button
          type="button"
          class="btn ghost"
          disabled={busy || (syncState?.peers.length ?? 0) === 0}
          onclick={() => runSyncNow()}
        >
          Sync All Now
        </button>
        {#if (syncState?.peers.length ?? 0) > 0}
          <button type="button" class="btn danger" disabled={busy} onclick={unpairAll}>
            Unpair All
          </button>
        {/if}
      </div>
    </div>

    {#if !syncState || syncState.peers.length === 0}
      <p class="sub">
        No paired devices yet.
        {#if compact}
          Open <strong>Sync</strong> in the Hotbar to pair devices on the same LAN.
        {/if}
      </p>
    {:else}
      <div class="peer-list">
        {#each syncState.peers as peer (peer.session_id)}
          {@const remoteDisc = peer.peer_status === 'disconnected_by_peer'}
          <div class="peer-row" class:peer-disconnected={remoteDisc}>
            <div class="peer-info">
              <div class="peer-title">
                <span class="kind-tag">{peer.peer_kind === 'mobile' ? 'Mobile' : 'Desktop'}</span>
                <strong>{peer.peer_name}</strong>
                {#if remoteDisc}
                  <span class="disc-badge">Disconnected by Peer</span>
                {/if}
              </div>
              {#if remoteDisc}
                <div class="disc-banner">
                  Disconnected by <strong>{peer.disconnected_by_name ?? peer.peer_name}</strong>
                  {#if peer.disconnected_at_utc}
                    at <strong>{new Date(peer.disconnected_at_utc).toLocaleString()}</strong>
                  {/if}
                  — confirm to disconnect and remove this device.
                </div>
              {:else}
                <div class="meta">
                  LAN: {peer.lan_endpoint}
                  {#if peer.iroh_node_id}
                    • Cross-Net P2P Ready
                  {/if}
                  {#if peer.last_sync_utc}
                    • Last sync: {new Date(peer.last_sync_utc).toLocaleTimeString()} ({(peer.last_sync_transport ?? 'lan').toUpperCase()})
                  {:else}
                    • Not synced yet
                  {/if}
                </div>
                {#if peer.last_sync_error}
                  <div class="sync-err-line">⚠ {peer.last_sync_error}</div>
                {/if}
              {/if}
            </div>

            <div class="peer-controls">
              {#if remoteDisc}
                <button
                  type="button"
                  class="btn danger"
                  disabled={busy}
                  onclick={() => confirmPeerDisconnect(peer.session_id, peer.peer_name, peer.disconnected_by_name)}
                >
                  Confirm Disconnect
                </button>
              {:else}
                <select
                  class="select"
                  aria-label={`Sync direction for ${peer.peer_name}`}
                  value={peer.sync_mode}
                  onchange={(e) => changePeerMode(peer.session_id, e.currentTarget.value as SyncMode)}
                >
                  <option value="two_way">Two-Way Merge ({localLabel} ↔ {peer.peer_name})</option>
                  <option value="one_way_local_to_peer">One-Way ({localLabel} → {peer.peer_name})</option>
                  <option value="one_way_peer_to_local">One-Way ({peer.peer_name} → {localLabel})</option>
                  <option value="paused">Paused (Sync Off)</option>
                </select>
                {#if peer.sync_mode === 'one_way_local_to_peer' || peer.sync_mode === 'one_way_peer_to_local'}
                  <button
                    type="button"
                    class="mini"
                    disabled={busy}
                    title="Swap One-Way direction on both devices"
                    onclick={() => flipDirection(peer.session_id, peer.sync_mode)}
                  >
                    ⇄ Flip
                  </button>
                {/if}
                <button
                  type="button"
                  class="mini"
                  disabled={busy || peer.sync_mode === 'paused'}
                  onclick={() => runSyncNow(peer.session_id)}
                >
                  Sync
                </button>
                <button
                  type="button"
                  class="mini danger"
                  disabled={busy}
                  onclick={() => unpairPeer(peer.session_id, peer.peer_name)}
                >
                  Unpair
                </button>
              {/if}
            </div>
          </div>
        {/each}
      </div>
    {/if}

    {#if (syncState?.recent_disconnects?.length ?? 0) > 0}
      <div class="disconnect-history">
        <div class="peers-head">
          <h4>Recent Disconnect Notices</h4>
          <button type="button" class="mini" onclick={() => dismissDisconnectNotice()}>Clear All</button>
        </div>
        {#each syncState?.recent_disconnects ?? [] as notice (notice.session_id)}
          <div class="history-row">
            <span>
              Disconnected device <strong>{notice.peer_name}</strong>
              at <strong>{new Date(notice.disconnected_at_utc).toLocaleString()}</strong>
              (initiated by {notice.disconnected_by_name})
            </span>
            <button type="button" class="mini" onclick={() => dismissDisconnectNotice(notice.session_id)}>Dismiss</button>
          </div>
        {/each}
      </div>
    {/if}
  </div>
</article>

<style>
  .sync-card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: var(--sam-radius-md);
    padding: 20px;
    display: flex;
    flex-direction: column;
    gap: 16px;
  }

  .auto-pin-badge {
    font-size: 12px;
    color: var(--sam-green);
    background: rgba(48, 209, 88, 0.12);
    border: 1px solid rgba(48, 209, 88, 0.28);
    border-radius: 9px;
    padding: 6px 10px;
  }

  .sync-err-line {
    margin-top: 4px;
    font-size: 11.5px;
    color: var(--sam-amber);
    background: rgba(255, 159, 10, 0.1);
    border: 1px solid rgba(255, 159, 10, 0.28);
    border-radius: 8px;
    padding: 5px 8px;
  }

  .sync-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
    flex-wrap: wrap;
  }

  h2 { margin: 0 0 4px; font-size: 16px; }
  h3 { margin: 0; font-size: 13.5px; }
  .sub { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }

  .badges { display: flex; gap: 6px; flex-wrap: wrap; align-items: center; }

  .badge {
    font-size: 11.5px;
    padding: 4px 10px;
    border-radius: 999px;
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-muted);
    white-space: nowrap;
  }
  .badge.ok { color: var(--sam-green); background: rgba(48, 209, 88, 0.14); }

  .settings-grid { display: flex; flex-direction: column; gap: 10px; }
  .toggle-row { display: flex; align-items: center; gap: 8px; font-size: 13px; cursor: pointer; }

  .inline-fields {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    align-items: flex-end;
  }

  .field { display: flex; flex-direction: column; gap: 4px; font-size: 11.5px; color: var(--sam-muted); flex: 1 1 170px; }
  .small-field { flex: 0 1 110px; }
  .wide-field { flex: 2 1 260px; }

  .input, .area, .select {
    background: var(--sam-bg);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-sm);
    color: var(--sam-ink);
    padding: 7px 10px;
    font-size: 12.5px;
  }
  .input { height: 34px; }
  .pin-input { width: 120px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; }

  .pair-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 280px), 1fr));
    gap: 12px;
  }

  .sub-card {
    background: rgba(255, 255, 255, 0.025);
    border: 1px solid var(--sam-border);
    border-radius: var(--sam-radius-sm);
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .offer-box {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 10px;
    background: var(--sam-bg);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-sm);
  }
  .pin { font-size: 15px; color: var(--sam-green); }
  .meta { font-size: 11.5px; color: var(--sam-dim); }

  .peers-section { display: flex; flex-direction: column; gap: 10px; }
  .peers-head { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; }

  .peer-list { display: flex; flex-direction: column; gap: 8px; }
  .peer-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
    padding: 10px 12px;
    border-radius: var(--sam-radius-sm);
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
  }
  .peer-info { display: flex; flex-direction: column; gap: 3px; }
  .peer-title { display: flex; align-items: center; gap: 8px; font-size: 13px; }
  .kind-tag {
    font-size: 10.5px;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(127, 178, 255, 0.16);
    color: var(--sam-blue);
    font-weight: 600;
  }

  .peer-row.peer-disconnected {
    border-color: rgba(255, 69, 58, 0.55);
    background: rgba(255, 69, 58, 0.08);
  }
  .disc-badge {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 8px;
    border-radius: 999px;
    background: rgba(255, 69, 58, 0.2);
    color: var(--sam-red);
  }
  .disc-banner {
    margin-top: 4px;
    font-size: 12px;
    color: #ffb4ae;
    line-height: 1.4;
  }
  .disconnect-history {
    margin-top: 8px;
    padding: 10px 12px;
    border-radius: var(--sam-radius-sm);
    background: rgba(255, 159, 10, 0.06);
    border: 1px solid rgba(255, 159, 10, 0.28);
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .disconnect-history h4 { margin: 0; font-size: 12.5px; color: var(--sam-amber); }
  .history-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    font-size: 12px;
    color: var(--sam-muted);
  }

  .peer-controls { display: flex; align-items: center; gap: 8px; flex-wrap: wrap; }
  .btn-row { display: flex; gap: 8px; flex-wrap: wrap; align-items: center; }

  .btn {
    height: 34px;
    padding: 0 14px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border-strong);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  .btn.danger { background: rgba(255, 69, 58, 0.14); border-color: rgba(255, 69, 58, 0.4); color: var(--sam-red); }
  .btn:disabled { opacity: 0.5; cursor: not-allowed; }

  .mini {
    height: 30px;
    padding: 0 10px;
    border-radius: 6px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 12px;
    cursor: pointer;
  }
  .mini.danger { border-color: rgba(255, 69, 58, 0.4); background: transparent; color: var(--sam-red); }
  .mini:disabled { opacity: 0.45; cursor: not-allowed; }

  @media (max-width: 860px) {
    .sync-card { padding: 14px; gap: 12px; }
    .inline-fields { flex-direction: column; align-items: stretch; }
    .field, .small-field, .wide-field { flex: 1 1 auto; width: 100%; }
    .pair-grid { grid-template-columns: 1fr; }
    .pin-input { width: 100%; }
    .peer-controls { width: 100%; }
    .select { width: 100%; max-width: 100%; }
  }
</style>
