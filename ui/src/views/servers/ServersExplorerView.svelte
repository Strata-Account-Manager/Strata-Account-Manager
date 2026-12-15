<!--
  Live Servers, VIP Links, Player Finder, Universe Sub-Places, and Outfit/Missing Assets Explorer wired to real backend commands.
  @version 1.0.8
  Changelog:
  - 1.0.8 (2026-12-15): Warn cleanly when Place ID is empty on server load and disable VIP action buttons while busy.
  - 1.0.7 (2026-12-14): Fix Universe Sub-Places row displaying Place ID (`sp.id` matching UniverseSubPlace) and add 1-click Copy ID button.
  - 1.0.6 (2026-12-14): Add mobile-responsive stacking and input clamping below 820px to prevent horizontal overflow on iOS/Android.
  - 1.0.5 (2026-12-14): Select only authenticated live accounts in activeAccountId() for Server Region Probe and 4-Step Outfit Equip.
  - 1.0.4 (2026-12-14): Upgrade Outfit & Avatar Inspector to multi-account batch lookup separated by comma, semicolon, slash, space, or newline with scrollable per-account rows showing username, userId, creation date, avatar headshot, and outfits.
  - 1.0.3 (2026-12-14): Auto-persist all explorer inputs to portable SAMData/explorer_state.json and support Username or User ID in Outfit/Avatar Inspector and Player Finder.
  - 1.0.2 (2026-12-14): Show live Current Avatar + headshot alongside Saved Outfits, render VIP server list, and show clear empty-state messages + toasts across all 5 sub-tabs.
  - 1.0.1 (2026-12-13): Wire all 5 sub-tabs directly to live servers_* Tauri IPC commands with real result tables.
  - 1.0.0 (2026-12-13): Initial ServersExplorerView combining public/VIP server browser, player finder, universe places, and outfit inspector.
-->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import { samApi, type BatchUserInspectItemDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { copyTextToClipboard, isAccountOperational } from '../../lib/utils/clipboard';

  type ExplorerSubTab = 'public' | 'vip' | 'finder' | 'universe' | 'outfit';
  let subTab = $state<ExplorerSubTab>('public');
  let placeId = $state('2753915549');
  let targetUserQuery = $state('');
  let vipLink = $state('');
  let universeId = $state('');
  let outfitQuery = $state('');
  let hydrated = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let busy = $state(false);
  let statusNote = $state('');

  let servers = $state<Array<{ id: string; maxPlayers: number; playing: number; ping?: number | null; machineIp?: string; tcpPing?: number | null }>>([]);
  let resolvedVip = $state<{ place_id: number | null; private_server_link_code: string | null; access_code: string | null } | null>(null);
  let finderMatch = $state<{ job_id: string; servers_scanned: number } | null>(null);
  let subPlaces = $state<Array<{ id: number; universeId?: number; name: string; description: string }>>([]);
  let inspectedUsers = $state<BatchUserInspectItemDto[]>([]);
  let missingAssets = $state<Array<{ asset_id: number; name: string; price_robux: number | null }>>([]);

  let parsedQueryCount = $derived.by(() => {
    const tokens = outfitQuery
      .split(/[,;/\s]+/)
      .map((s) => s.replace(/^@+/, '').trim())
      .filter(Boolean);
    return new Set(tokens.map((t) => t.toLowerCase())).size;
  });

  function formatCreatedDate(iso: string | null): string {
    if (!iso) return 'Unknown';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
    const yyyy = d.getUTCFullYear();
    const mm = String(d.getUTCMonth() + 1).padStart(2, '0');
    const dd = String(d.getUTCDate()).padStart(2, '0');
    return `${yyyy}-${mm}-${dd}`;
  }

  function isValidSubTab(raw: string): raw is ExplorerSubTab {
    return raw === 'public' || raw === 'vip' || raw === 'finder' || raw === 'universe' || raw === 'outfit';
  }

  function buildExplorerPayload() {
    return {
      sub_tab: subTab,
      place_id: placeId,
      target_user_query: targetUserQuery,
      vip_link: vipLink,
      universe_id: universeId,
      outfit_query: outfitQuery,
    };
  }

  onMount(async () => {
    const res = await samApi.systemLoadExplorerState();
    if (res.ok && res.data) {
      if (isValidSubTab(res.data.sub_tab)) subTab = res.data.sub_tab;
      if (res.data.place_id) placeId = res.data.place_id;
      if (res.data.target_user_query) targetUserQuery = res.data.target_user_query;
      if (res.data.vip_link) vipLink = res.data.vip_link;
      if (res.data.universe_id) universeId = res.data.universe_id;
      if (res.data.outfit_query) outfitQuery = res.data.outfit_query;
    }
    hydrated = true;
  });

  $effect(() => {
    const payload = buildExplorerPayload();
    if (!hydrated) return;
    if (saveTimer) clearTimeout(saveTimer);
    saveTimer = setTimeout(() => {
      void samApi.systemSaveExplorerState(payload);
    }, 350);
  });

  onDestroy(() => {
    if (saveTimer) {
      clearTimeout(saveTimer);
      saveTimer = null;
      if (hydrated) {
        void samApi.systemSaveExplorerState(buildExplorerPayload());
      }
    }
  });

  function activeAccountId(): string | undefined {
    const selectedLive = appStore.selectedAccountIds
      .map((id) => appStore.accounts.find((a) => a.account_id === id))
      .find((a) => a && isAccountOperational(a));
    if (selectedLive) return selectedLive.account_id;
    return appStore.accounts.find(isAccountOperational)?.account_id;
  }

  async function loadServers(vip: boolean, ascending: boolean) {
    const pid = Number(placeId.trim());
    if (!pid) {
      appStore.pushToast('warn', 'Enter a numeric Place ID first.');
      return;
    }
    busy = true;
    const res = await samApi.serversFetchList({
      placeId: pid,
      vip,
      ascending,
      excludeFull: true,
      accountId: activeAccountId(),
    });
    busy = false;
    if (res.ok && res.data) {
      servers = res.data.data;
      appStore.pushToast('success', `Loaded ${servers.length} server(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed loading servers.');
    }
  }

  async function probeServer(jobId: string) {
    const aid = activeAccountId();
    if (!aid) {
      appStore.pushToast('warn', 'Select an authenticated account first.');
      return;
    }
    const res = await samApi.serversProbeRegionPing(aid, Number(placeId.trim()), jobId, false);
    if (res.ok && res.data) {
      servers = servers.map((s) =>
        s.id === jobId ? { ...s, machineIp: res.data?.machine_address, tcpPing: res.data?.tcp_ping_ms } : s,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Region ping probe failed.');
    }
  }

  async function resolveVip() {
    const res = await samApi.serversResolveVipLink(vipLink);
    if (res.ok && res.data) {
      resolvedVip = res.data;
      appStore.pushToast('success', 'Parsed private server link.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Invalid VIP URL.');
    }
  }

  async function runPlayerFinder() {
    const pid = Number(placeId.trim());
    const q = targetUserQuery.trim();
    if (!pid || !q) {
      appStore.pushToast('warn', 'Enter a numeric Place ID and target Username or User ID.');
      return;
    }
    busy = true;
    finderMatch = null;
    const res = await samApi.serversPlayerFinderScan(pid, q);
    busy = false;
    if (res.ok && res.data) {
      finderMatch = res.data;
      appStore.pushToast('success', `Found target in server ${res.data.job_id}!`);
    } else if (res.ok) {
      appStore.pushToast('info', 'Target player not found in current public server list.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Player Finder scan failed.');
    }
  }

  async function loadUniversePlaces() {
    const uid = Number(universeId.trim());
    if (!uid) {
      appStore.pushToast('warn', 'Enter a numeric Universe ID.');
      return;
    }
    busy = true;
    statusNote = '';
    const res = await samApi.serversListUniversePlaces(uid, activeAccountId());
    busy = false;
    if (res.ok && res.data) {
      subPlaces = res.data;
      statusNote = `Found ${subPlaces.length} sub-place(s) in Universe ${uid}.`;
      appStore.pushToast('info', statusNote);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Universe lookup failed.');
    }
  }

  async function loadOutfits() {
    const q = outfitQuery.trim();
    if (!q) {
      appStore.pushToast('warn', 'Enter one or more usernames or User IDs (separated by , ; / space or newline).');
      return;
    }
    busy = true;
    missingAssets = [];
    inspectedUsers = [];
    statusNote = '';
    const res = await samApi.serversInspectUsersBatch(q, activeAccountId());
    busy = false;
    if (res.ok && res.data) {
      inspectedUsers = res.data;
      const okCount = res.data.filter((u) => u.ok).length;
      const failCount = res.data.length - okCount;
      statusNote =
        failCount > 0
          ? `Inspected ${res.data.length} account(s): ${okCount} resolved, ${failCount} failed.`
          : `Inspected ${okCount} account(s) successfully.`;
      appStore.pushToast(okCount > 0 ? 'success' : 'warn', statusNote);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed inspecting accounts.');
    }
  }

  async function copyInspectRow(item: BatchUserInspectItemDto) {
    const line = item.ok
      ? `${item.resolved_username || item.query} | ${item.resolved_user_id} | Created: ${formatCreatedDate(item.created_utc)}${item.is_banned ? ' | BANNED' : ''}`
      : `${item.query} | ERROR: ${item.error ?? 'Not found'}`;
    const ok = await copyTextToClipboard(line);
    appStore.pushToast(ok ? 'success' : 'error', ok ? 'Copied account summary.' : 'Clipboard copy failed.');
  }

  async function copyAllInspected() {
    if (inspectedUsers.length === 0) return;
    const lines = inspectedUsers.map((item) =>
      item.ok
        ? `${item.resolved_username || item.query} | ${item.resolved_user_id} | Created: ${formatCreatedDate(item.created_utc)}${item.is_banned ? ' | BANNED' : ''}`
        : `${item.query} | ERROR: ${item.error ?? 'Not found'}`,
    );
    const ok = await copyTextToClipboard(lines.join('\n'));
    appStore.pushToast(ok ? 'success' : 'error', ok ? `Copied ${lines.length} account row(s).` : 'Clipboard copy failed.');
  }

  async function equipOutfit(outfitId: number) {
    const aid = activeAccountId();
    if (!aid) {
      appStore.pushToast('warn', 'Select an account first.');
      return;
    }
    const res = await samApi.serversEquipOutfit(aid, outfitId);
    if (res.ok && res.data) {
      missingAssets = res.data.missing_assets;
      appStore.pushToast(
        'success',
        `Equipped ${res.data.equipped_assets} asset(s) (${res.data.missing_assets.length} missing).`,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Outfit equip failed.');
    }
  }
</script>

<section class="view">
  <header class="head">
    <h1>{EN.servers.title}</h1>
    <p>Live Public/VIP Server Explorer, TCP RTT Region Probe, 48x48 Player Finder, Universe Sub-Places, and 4-Step Outfit Equip.</p>
  </header>

  <div class="subtabs">
    <button type="button" class:active={subTab === 'public'} onclick={() => (subTab = 'public')}>{EN.servers.publicTab}</button>
    <button type="button" class:active={subTab === 'vip'} onclick={() => (subTab = 'vip')}>{EN.servers.vipTab}</button>
    <button type="button" class:active={subTab === 'finder'} onclick={() => (subTab = 'finder')}>{EN.servers.playerFinderTab}</button>
    <button type="button" class:active={subTab === 'universe'} onclick={() => (subTab = 'universe')}>{EN.servers.universeTab}</button>
    <button type="button" class:active={subTab === 'outfit'} onclick={() => (subTab = 'outfit')}>{EN.servers.outfitTab}</button>
  </div>

  <div class="panel">
    {#if subTab === 'public'}
      <div class="row">
        <input class="input" bind:value={placeId} placeholder="Place ID" />
        <button type="button" class="btn primary" disabled={busy} onclick={() => loadServers(false, false)}>
          {busy ? 'Loading…' : 'Load Public Servers'}
        </button>
        <button type="button" class="btn ghost" disabled={busy} onclick={() => loadServers(false, true)}>
          {EN.servers.joinSmallServer}
        </button>
      </div>
      {#if servers.length > 0}
        <div class="list">
          {#each servers as srv}
            <div class="list-row">
              <span class="mono">{srv.id}</span>
              <span>{srv.playing}/{srv.maxPlayers} players</span>
              <span>{srv.tcpPing != null ? `${srv.tcpPing} ms (${srv.machineIp})` : srv.ping != null ? `${srv.ping} ms` : '—'}</span>
              <button type="button" class="mini" onclick={() => probeServer(srv.id)}>Probe IP/Ping</button>
            </div>
          {/each}
        </div>
      {/if}
    {:else if subTab === 'vip'}
      <div class="row">
        <input class="input wide" bind:value={vipLink} placeholder="Paste Roblox VIP / Private Server share URL…" />
        <button type="button" class="btn primary" disabled={busy} onclick={resolveVip}>Parse VIP Link</button>
        <button type="button" class="btn ghost" disabled={busy} onclick={() => loadServers(true, false)}>List Account VIPs</button>
      </div>
      {#if resolvedVip}
        <div class="result-box mono">
          Place: {resolvedVip.place_id ?? '—'} • LinkCode: {resolvedVip.private_server_link_code ?? '—'} • AccessCode: {resolvedVip.access_code ?? '—'}
        </div>
      {/if}
      {#if servers.length > 0}
        <div class="list">
          {#each servers as srv}
            <div class="list-row">
              <span class="mono">{srv.id}</span>
              <span>{srv.playing}/{srv.maxPlayers} players</span>
              <button type="button" class="mini" onclick={() => probeServer(srv.id)}>Probe IP/Ping</button>
            </div>
          {/each}
        </div>
      {/if}
    {:else if subTab === 'finder'}
      <div class="row">
        <input class="input" bind:value={placeId} placeholder="Place ID" />
        <input class="input wide" bind:value={targetUserQuery} placeholder="Target Username or User ID" />
        <button type="button" class="btn primary" disabled={busy} onclick={runPlayerFinder}>
          {busy ? 'Scanning…' : 'Scan Servers'}
        </button>
      </div>
      {#if finderMatch}
        <div class="result-box">Matched Server JobId: <strong class="mono">{finderMatch.job_id}</strong> (scanned {finderMatch.servers_scanned} server(s))</div>
      {/if}
    {:else if subTab === 'universe'}
      <div class="row">
        <input class="input" bind:value={universeId} placeholder="Universe ID" />
        <button type="button" class="btn primary" disabled={busy} onclick={loadUniversePlaces}>Inspect Sub-Places</button>
      </div>
      {#each subPlaces as sp (sp.id)}
        <div class="list-row">
          <strong>{sp.name}</strong>
          <span class="mono">Place {sp.id}</span>
          <button
            type="button"
            class="mini"
            onclick={async () => {
              const ok = await copyTextToClipboard(String(sp.id));
              appStore.pushToast(ok ? 'success' : 'error', ok ? `Copied Place ID ${sp.id}` : 'Copy failed.');
            }}
          >
            Copy ID
          </button>
        </div>
      {/each}
    {:else}
      <div class="batch-input-wrap">
        <textarea
          class="batch-area"
          rows="3"
          bind:value={outfitQuery}
          placeholder="Enter usernames or User IDs separated by comma (,), semicolon (;), slash (/), space, or newline&#10;Example: therealshiroz1, 4191951669; Roblox / builderman"
        ></textarea>
        <div class="row batch-actions">
          <button type="button" class="btn primary" disabled={busy} onclick={loadOutfits}>
            {busy ? `Inspecting ${parsedQueryCount}…` : `Inspect Accounts (${parsedQueryCount})`}
          </button>
          <button type="button" class="btn ghost" disabled={inspectedUsers.length === 0} onclick={copyAllInspected}>
            Copy All ({inspectedUsers.length})
          </button>
          {#if outfitQuery.trim().length > 0}
            <button
              type="button"
              class="btn ghost"
              disabled={busy}
              onclick={() => {
                outfitQuery = '';
                inspectedUsers = [];
                statusNote = '';
                missingAssets = [];
              }}
            >
              Clear
            </button>
          {/if}
        </div>
      </div>

      {#if statusNote}
        <div class="result-box">{statusNote}</div>
      {/if}

      {#if inspectedUsers.length > 0}
        <div class="inspect-scroll">
          {#each inspectedUsers as item, idx (item.query + '-' + idx)}
            <article class="inspect-row" class:row-err={!item.ok}>
              {#if item.ok && item.current_avatar?.headshot_url}
                <img class="av-img" src={item.current_avatar.headshot_url} alt={item.resolved_username || item.query} />
              {:else}
                <div class="av-placeholder">{item.ok ? '?' : '!'}</div>
              {/if}

              <div class="av-info">
                {#if item.ok}
                  <div class="meta-line">
                    <strong class="uname-main">@{item.resolved_username || item.query}</strong>
                    {#if item.resolved_display_name && item.resolved_display_name !== item.resolved_username}
                      <span class="disp-name">({item.resolved_display_name})</span>
                    {/if}
                    <span class="tag mono">ID: {item.resolved_user_id}</span>
                    <span class="tag">Created: {formatCreatedDate(item.created_utc)}</span>
                    <span class="tag" class:tag-ban={item.is_banned} class:tag-ok={!item.is_banned}>
                      {item.is_banned ? 'Banned' : 'Active'}
                    </span>
                  </div>
                  {#if item.current_avatar}
                    <p class="mono av-ids">
                      {item.current_avatar.avatar_type} • {item.current_avatar.wearing_asset_ids.length} worn asset(s): {item.current_avatar.wearing_asset_ids.join(', ') || 'None'}
                    </p>
                  {/if}
                  {#if item.outfits.length > 0}
                    <div class="outfit-chips">
                      {#each item.outfits as o}
                        <span class="outfit-pill">
                          <span>{o.name} (#{o.id})</span>
                          <button type="button" class="mini" onclick={() => equipOutfit(o.id)}>4-Step Equip</button>
                        </span>
                      {/each}
                    </div>
                  {:else}
                    <span class="dim-note">0 saved outfits</span>
                  {/if}
                {:else}
                  <div class="meta-line">
                    <strong class="uname-main">{item.query}</strong>
                    <span class="tag tag-ban">Failed</span>
                  </div>
                  <p class="err-msg">{item.error ?? 'User not found'}</p>
                {/if}
              </div>

              <button type="button" class="mini copy-btn" onclick={() => copyInspectRow(item)}>Copy</button>
            </article>
          {/each}
        </div>
      {/if}

      {#if missingAssets.length > 0}
        <div class="result-box">
          <strong>Missing Assets ({missingAssets.length}):</strong>
          {#each missingAssets as ma}
            <div>{ma.name} (#{ma.asset_id}) — {ma.price_robux != null ? `${ma.price_robux} R$` : 'Off-sale'}</div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .view { height: 100%; padding: 22px 26px; display: flex; flex-direction: column; gap: 16px; overflow-y: auto; }
  .head h1 { margin: 0 0 4px; font-size: 20px; }
  .head p { margin: 0; color: var(--sam-muted); font-size: 13px; }
  .subtabs { display: flex; flex-wrap: wrap; gap: 8px; }
  .subtabs button {
    height: 32px; padding: 0 14px; border-radius: var(--sam-radius-pill);
    border: 1px solid var(--sam-border); background: var(--sam-surface); color: var(--sam-muted); font-size: 12.5px; cursor: pointer;
  }
  .subtabs button.active { background: rgba(127, 178, 255, 0.16); border-color: rgba(127, 178, 255, 0.42); color: var(--sam-ink); }
  .panel { background: var(--sam-surface); border: 1px solid var(--sam-border); border-radius: var(--sam-radius-md); padding: 20px; display: flex; flex-direction: column; gap: 12px; }
  .row { display: flex; flex-wrap: wrap; gap: 10px; }
  .input { height: 36px; padding: 0 12px; border-radius: var(--sam-radius-sm); border: 1px solid var(--sam-border-strong); background: var(--sam-bg); color: var(--sam-ink); font-size: 13px; }
  .input.wide { flex: 1; min-width: 240px; }
  .list { display: flex; flex-direction: column; gap: 6px; max-height: 360px; overflow-y: auto; }
  .list-row { display: flex; justify-content: space-between; align-items: center; gap: 10px; padding: 9px 12px; border-radius: 10px; background: rgba(255, 255, 255, 0.03); font-size: 12.5px; }
  .result-box { padding: 12px; border-radius: 10px; background: rgba(127, 178, 255, 0.08); border: 1px solid rgba(127, 178, 255, 0.25); font-size: 12.5px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .btn { height: 36px; padding: 0 16px; border-radius: var(--sam-radius-sm); border: 1px solid var(--sam-border); font-size: 13px; font-weight: 600; cursor: pointer; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); }
  .mini { height: 26px; padding: 0 10px; border-radius: 6px; border: 1px solid var(--sam-border); background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); font-size: 11.5px; cursor: pointer; white-space: nowrap; }
  .batch-input-wrap { display: flex; flex-direction: column; gap: 10px; }
  .batch-area { width: 100%; padding: 10px 12px; border-radius: var(--sam-radius-sm); border: 1px solid var(--sam-border-strong); background: var(--sam-bg); color: var(--sam-ink); font-size: 13px; font-family: inherit; resize: vertical; min-height: 76px; outline: none; }
  .batch-area:focus { border-color: var(--sam-blue); }
  .batch-actions { align-items: center; }
  .inspect-scroll { display: flex; flex-direction: column; gap: 10px; max-height: 440px; overflow-y: auto; padding-right: 4px; }
  .inspect-row { display: flex; align-items: flex-start; gap: 14px; padding: 12px 14px; border-radius: 12px; background: rgba(255, 255, 255, 0.03); border: 1px solid var(--sam-border-strong); }
  .inspect-row.row-err { border-color: rgba(255, 69, 58, 0.4); background: rgba(255, 69, 58, 0.06); }
  .av-img { width: 68px; height: 68px; border-radius: 12px; object-fit: cover; border: 1px solid var(--sam-border); flex-shrink: 0; }
  .av-placeholder { width: 68px; height: 68px; border-radius: 12px; background: rgba(255, 255, 255, 0.05); border: 1px solid var(--sam-border); display: grid; place-items: center; font-weight: 700; color: var(--sam-muted); flex-shrink: 0; }
  .av-info { flex: 1; display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .meta-line { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .uname-main { font-size: 14px; color: var(--sam-ink); }
  .disp-name { font-size: 12px; color: var(--sam-muted); }
  .tag { font-size: 11.5px; padding: 2px 8px; border-radius: 999px; background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); border: 1px solid var(--sam-border); }
  .tag-ok { background: rgba(48, 209, 88, 0.14); color: var(--sam-green); border-color: rgba(48, 209, 88, 0.35); }
  .tag-ban { background: rgba(255, 69, 58, 0.16); color: var(--sam-red); border-color: rgba(255, 69, 58, 0.4); }
  .av-ids { margin: 0; font-size: 11.5px; color: var(--sam-muted); word-break: break-all; }
  .outfit-chips { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 2px; }
  .outfit-pill { display: inline-flex; align-items: center; gap: 8px; padding: 3px 4px 3px 10px; border-radius: 8px; background: rgba(127, 178, 255, 0.08); border: 1px solid rgba(127, 178, 255, 0.25); font-size: 11.5px; }
  .dim-note { font-size: 11.5px; color: var(--sam-dim); }
  .err-msg { margin: 0; font-size: 12px; color: var(--sam-red); }
  .copy-btn { align-self: center; }

  @media (max-width: 820px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .panel { padding: 14px; }
    .input, .input.wide { min-width: 0; width: 100%; }
    .list-row, .inspect-row { flex-wrap: wrap; }
    .inspect-scroll, .list { max-height: none; overflow: visible; }
  }
</style>
