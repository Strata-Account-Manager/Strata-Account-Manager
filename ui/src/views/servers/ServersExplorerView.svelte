<!--
  Strata Liquid Glass Quick Join & Server Explorer featuring:
  - Top 20 Most-Playing Experiences (silent 1-hour client-side cache + auto-evicted 150x150 icons + 1-click 5-OS Deep Link Join)
  - 1-Field Join by Link (VIP Private Server & Experience Invite links — zero Place ID / Universe ID required!)
  - Public Servers, Player Finder, Universe Sub-Places, and Batch Outfit/Avatar Inspector
  @version 1.0.12
  Changelog:
  - 1.0.12 (2026-12-16): Route multi-account Quick Join (Top 20, VIP/Invite Links, Public Servers) through sequential batch launch coordinator on Desktop when >= 2 live accounts are selected.
  - 1.0.11 (2026-12-16): Show a clear non-intrusive English guidance note in Top 20 Playing when Vietnam exit IP restricts Roblox Explore charts.
  - 1.0.10 (2026-12-16): Align mobile breakpoint to 860px and allow wide input to flex smoothly without clipping.
  - 1.0.9 (2026-12-15): Add Top 20 Playing silent-cached sub-tab with copyright notice, upgrade Join by Link to strictly 1 single link field supporting VIP + ExperienceInvite via serversResolveJoinLink, and wire 1-click 5-OS Deep Link launching across all tabs.
  - 1.0.8 (2026-12-15): Warn cleanly when Place ID is empty on server load and disable VIP action buttons while busy.
  - 1.0.4 (2026-12-14): Upgrade Outfit & Avatar Inspector to multi-account batch lookup.
  - 1.0.0 (2026-12-13): Initial ServersExplorerView.
-->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import {
    samApi,
    type AndroidPackageSlotDto,
    type BatchUserInspectItemDto,
    type ResolvedJoinLinkDto,
    type TopPlayingExperienceDto,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { copyTextToClipboard, isAccountOperational } from '../../lib/utils/clipboard';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  type ExplorerSubTab = 'top' | 'link' | 'public' | 'finder' | 'universe' | 'outfit';
  let subTab = $state<ExplorerSubTab>('top');
  let placeId = $state('2753915549');
  let targetUserQuery = $state('');
  let joinLinkInput = $state('');
  let universeId = $state('');
  let outfitQuery = $state('');
  let hydrated = $state(false);
  let saveTimer: ReturnType<typeof setTimeout> | null = null;
  let busy = $state(false);
  let statusNote = $state('');

  // Top 20 Playing state (silent 1-hour cached)
  let topGames = $state<TopPlayingExperienceDto[]>([]);
  let topFetchedAt = $state<string | null>(null);
  let topLoading = $state(false);
  let androidSlots = $state<AndroidPackageSlotDto[]>([]);

  // 1-Field Join by Link state
  let resolvedJoinLink = $state<ResolvedJoinLinkDto | null>(null);

  let servers = $state<Array<{ id: string; maxPlayers: number; playing: number; ping?: number | null; machineIp?: string; tcpPing?: number | null }>>([]);
  let finderMatch = $state<{ job_id: string; servers_scanned: number } | null>(null);
  let subPlaces = $state<Array<{ id: number; universeId?: number; name: string; description: string }>>([]);
  let inspectedUsers = $state<BatchUserInspectItemDto[]>([]);
  let missingAssets = $state<Array<{ asset_id: number; name: string; price_robux: number | null }>>([]);

  const parsedQueryCount = $derived.by(() => {
    const tokens = outfitQuery
      .split(/[,;/\s]+/)
      .map((s) => s.replace(/^@+/, '').trim())
      .filter(Boolean);
    return new Set(tokens.map((t) => t.toLowerCase())).size;
  });

  function formatPlayerCount(n: number): string {
    if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
    if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
    return String(n);
  }

  function formatCreatedDate(iso: string | null): string {
    if (!iso) return 'Unknown';
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return iso.slice(0, 10);
    return `${d.getUTCFullYear()}-${String(d.getUTCMonth() + 1).padStart(2, '0')}-${String(d.getUTCDate()).padStart(2, '0')}`;
  }

  function isValidSubTab(raw: string): raw is ExplorerSubTab {
    return (
      raw === 'top' ||
      raw === 'link' ||
      raw === 'public' ||
      raw === 'finder' ||
      raw === 'universe' ||
      raw === 'outfit'
    );
  }

  function buildExplorerPayload() {
    return {
      sub_tab: subTab,
      place_id: placeId,
      target_user_query: targetUserQuery,
      vip_link: joinLinkInput,
      universe_id: universeId,
      outfit_query: outfitQuery,
    };
  }

  async function loadTopPlayingSilently(force = false) {
    topLoading = true;
    try {
      const res = await samApi.serversGetTopPlayingExperiences(force);
      if (res.ok && res.data) {
        topGames = res.data.items;
        topFetchedAt = res.data.fetched_at_utc;
      }
    } finally {
      topLoading = false;
    }
  }

  onMount(async () => {
    const res = await samApi.systemLoadExplorerState();
    if (res.ok && res.data) {
      if (isValidSubTab(res.data.sub_tab)) subTab = res.data.sub_tab;
      else if (res.data.sub_tab === 'vip') subTab = 'link';
      if (res.data.place_id) placeId = res.data.place_id;
      if (res.data.target_user_query) targetUserQuery = res.data.target_user_query;
      if (res.data.vip_link) joinLinkInput = res.data.vip_link;
      if (res.data.universe_id) universeId = res.data.universe_id;
      if (res.data.outfit_query) outfitQuery = res.data.outfit_query;
    }
    hydrated = true;
    void loadTopPlayingSilently(false);
    if (deviceProfile.osPlatform === 'android') {
      const slotsRes = await samApi.mobileListAndroidSlots();
      if (slotsRes.ok && slotsRes.data) androidSlots = slotsRes.data;
    }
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
      if (hydrated) void samApi.systemSaveExplorerState(buildExplorerPayload());
    }
  });

  function activeAccountIds(): string[] {
    const selectedLive = appStore.selectedAccountIds
      .map((id) => appStore.accounts.find((a) => a.account_id === id))
      .filter((a): a is NonNullable<typeof a> => Boolean(a && isAccountOperational(a)))
      .map((a) => a.account_id);
    if (selectedLive.length > 0) return selectedLive;
    const first = appStore.accounts.find(isAccountOperational);
    return first ? [first.account_id] : [];
  }

  function activeAccountId(): string | undefined {
    return activeAccountIds()[0];
  }

  async function dispatchTargetForSelection(target: Record<string, unknown>) {
    const ids = activeAccountIds();
    const os = (appStore.runtimeSummary?.os_platform ?? '').toLowerCase();
    const isDesktop = os !== 'android' && os !== 'ios';
    if (isDesktop && ids.length >= 2) {
      await appStore.launchAccountsBatch(ids.map((account_id) => ({ account_id, target })));
      return;
    }
    await appStore.launchGameUniversal(target, ids[0] ?? null);
  }

  async function joinPlaceDirect(pid: number, jobId?: string) {
    const target = jobId
      ? { mode: 'job', place_id: pid, job_id: jobId, is_teleport: false }
      : { mode: 'place', place_id: pid, is_teleport: false };
    await dispatchTargetForSelection(target);
  }

  async function resolveAndJoinSingleLink(launchImmediately: boolean) {
    const raw = joinLinkInput.trim();
    if (!raw) {
      appStore.pushToast('warn', 'Paste a VIP Server link or Experience Invite link first.');
      return;
    }
    busy = true;
    resolvedJoinLink = null;
    const res = await samApi.serversResolveJoinLink(raw, activeAccountId());
    busy = false;
    if (!res.ok || !res.data) {
      appStore.pushToast('error', res.error?.message ?? 'Could not resolve Roblox link.');
      return;
    }
    resolvedJoinLink = res.data;
    if (!launchImmediately) {
      appStore.pushToast('success', 'Resolved Roblox link metadata.');
      return;
    }
    const d = res.data;
    let target: Record<string, unknown> | null = null;
    if (d.kind === 'experience_invite' && d.place_id && d.instance_id) {
      target = { mode: 'job', place_id: d.place_id, job_id: d.instance_id, is_teleport: false };
    } else if (d.place_id && (d.private_server_link_code || d.access_code)) {
      target = {
        mode: 'private_server',
        place_id: d.place_id,
        access_code: d.access_code,
        link_code: d.private_server_link_code,
      };
    } else if (d.share_code) {
      target = {
        mode: 'share_link_fallback',
        share_code: d.share_code,
        share_type: d.share_type ?? 'Server',
      };
    } else if (d.place_id) {
      target = { mode: 'place', place_id: d.place_id, is_teleport: false };
    }
    if (!target) {
      appStore.pushToast('error', 'Link resolved without a joinable target.');
      return;
    }
    await dispatchTargetForSelection(target);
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
    <div>
      <h1>{EN.servers.title}</h1>
      <p>Top 20 Playing Experiences, 1-Field VIP &amp; Invite Link Join, 5-OS Native Deep Links, Server Explorer, Player Finder &amp; Outfit Inspector.</p>
    </div>
    {#if deviceProfile.osPlatform === 'android' && androidSlots.length > 0}
      <select
        class="pkg-select"
        value={appStore.androidSelectedPackage}
        onchange={(e) => appStore.setAndroidSelectedPackage(e.currentTarget.value)}
        aria-label="Target Android Roblox package"
      >
        {#each androidSlots as slot (slot.slot_id)}
          <option value={slot.package_name}>{slot.label}</option>
        {/each}
      </select>
    {/if}
  </header>

  <div class="subtabs">
    <button type="button" class:active={subTab === 'top'} onclick={() => (subTab = 'top')}>{EN.servers.topPlayingTab}</button>
    <button type="button" class:active={subTab === 'link'} onclick={() => (subTab = 'link')}>{EN.servers.joinLinkTab}</button>
    <button type="button" class:active={subTab === 'public'} onclick={() => (subTab = 'public')}>{EN.servers.publicTab}</button>
    <button type="button" class:active={subTab === 'finder'} onclick={() => (subTab = 'finder')}>{EN.servers.playerFinderTab}</button>
    <button type="button" class:active={subTab === 'universe'} onclick={() => (subTab = 'universe')}>{EN.servers.universeTab}</button>
    <button type="button" class:active={subTab === 'outfit'} onclick={() => (subTab = 'outfit')}>{EN.servers.outfitTab}</button>
  </div>

  <div class="panel glass-surface">
    {#if subTab === 'top'}
      <div class="top-head">
        <div>
          <strong>Top 20 Most-Playing Experiences</strong>
          <span class="sub-meta">
            {#if topFetchedAt}
              Client-cached {new Date(topFetchedAt).toLocaleTimeString()} · Auto-refreshes silently every 1h
            {:else}
              Live public Roblox charts (1h silent cache · auto-evicting thumbnails)
            {/if}
          </span>
        </div>
        <button type="button" class="btn ghost" disabled={topLoading} onclick={() => loadTopPlayingSilently(true)}>
          {topLoading ? 'Refreshing…' : 'Refresh'}
        </button>
      </div>

      {#if topGames.length === 0}
        <p class="empty-msg">
          {#if topLoading}
            Fetching Top 20 playing experiences silently…
          {:else if appStore.regionCountry === 'VN'}
            Roblox restricts global Top 20 charts on Vietnam (VN) exit IPs. Enable a VPN or assign a non-Vietnam proxy in Proxies, then click Refresh.
          {:else}
            No cached chart snapshot yet. Click Refresh when connected.
          {/if}
        </p>
      {:else}
        <div class="top-grid">
          {#each topGames as game (game.universe_id)}
            <article class="game-card glass-card">
              <div class="game-thumb">
                {#if game.icon_data_uri}
                  <img src={game.icon_data_uri} alt={game.name} loading="lazy" decoding="async" />
                {:else}
                  <span class="thumb-fallback">{game.name.slice(0, 2).toUpperCase()}</span>
                {/if}
                <span class="rank-badge">#{game.rank}</span>
              </div>
              <div class="game-info">
                <strong class="game-name" title={game.name}>{game.name}</strong>
                <div class="game-stats">
                  <span class="ccu">● {formatPlayerCount(game.player_count)} playing</span>
                  {#if game.genre}<span class="genre">{game.genre}</span>{/if}
                </div>
                <div class="game-btns">
                  <button
                    type="button"
                    class="btn-cta compact-cta"
                    onclick={() => joinPlaceDirect(game.root_place_id)}
                  >
                    Join
                  </button>
                  <button
                    type="button"
                    class="mini"
                    onclick={() => {
                      placeId = String(game.root_place_id);
                      subTab = 'public';
                      void loadServers(false, false);
                    }}
                  >
                    Servers
                  </button>
                </div>
              </div>
            </article>
          {/each}
        </div>
      {/if}

      <p class="legal-note">{EN.brand.mediaCopyrightNotice}</p>

    {:else if subTab === 'link'}
      <!-- Strictly 1 single link field — NO Place ID or Universe ID required -->
      <div class="link-hero">
        <strong>Join by Link — VIP Private Server or Experience Invite</strong>
        <p class="sub-meta">
          Paste any single Roblox share link below (no Place ID or Universe ID required). SAM automatically resolves
          classic VIP URLs, <code>/share?code=…&amp;type=Server</code>, <code>/share?code=…&amp;type=ExperienceInvite</code>, and <code>ro.blox.com</code> links.
        </p>
      </div>
      <div class="row">
        <input
          class="input wide"
          type="url"
          bind:value={joinLinkInput}
          placeholder={EN.servers.linkInputPlaceholder}
        />
        <button
          type="button"
          class="btn-cta"
          disabled={busy || !joinLinkInput.trim()}
          onclick={() => resolveAndJoinSingleLink(true)}
        >
          {busy ? 'Resolving…' : 'Join Link'}
        </button>
        <button
          type="button"
          class="btn ghost"
          disabled={busy || !joinLinkInput.trim()}
          onclick={() => resolveAndJoinSingleLink(false)}
        >
          Inspect Link
        </button>
      </div>

      {#if resolvedJoinLink}
        <div class="result-box mono">
          Type: <strong>{resolvedJoinLink.kind.replaceAll('_', ' ')}</strong>
          {#if resolvedJoinLink.place_id} · Place: {resolvedJoinLink.place_id}{/if}
          {#if resolvedJoinLink.instance_id} · Instance: {resolvedJoinLink.instance_id}{/if}
          {#if resolvedJoinLink.private_server_link_code} · LinkCode: {resolvedJoinLink.private_server_link_code}{/if}
          {#if resolvedJoinLink.access_code} · AccessCode: {resolvedJoinLink.access_code}{/if}
          {#if resolvedJoinLink.share_deep_link_fallback} · Fallback: {resolvedJoinLink.share_deep_link_fallback}{/if}
        </div>
      {/if}

    {:else if subTab === 'public'}
      <div class="row">
        <input class="input" bind:value={placeId} placeholder="Place ID" />
        <button type="button" class="btn-cta" disabled={busy} onclick={() => loadServers(false, false)}>
          {busy ? 'Loading…' : 'Load Public Servers'}
        </button>
        <button type="button" class="btn ghost" disabled={busy} onclick={() => loadServers(false, true)}>
          {EN.servers.joinSmallServer}
        </button>
        <button type="button" class="btn ghost" disabled={busy} onclick={() => loadServers(true, false)}>
          List Account VIPs
        </button>
      </div>
      {#if servers.length > 0}
        <div class="list">
          {#each servers as srv (srv.id)}
            <div class="list-row">
              <span class="mono">{srv.id}</span>
              <span>{srv.playing}/{srv.maxPlayers} players</span>
              <span>{srv.tcpPing != null ? `${srv.tcpPing} ms (${srv.machineIp})` : srv.ping != null ? `${srv.ping} ms` : '—'}</span>
              <div class="row-btns">
                <button type="button" class="mini" onclick={() => probeServer(srv.id)}>Probe IP/Ping</button>
                <button type="button" class="mini accent" onclick={() => joinPlaceDirect(Number(placeId.trim()), srv.id)}>Join</button>
              </div>
            </div>
          {/each}
        </div>
      {/if}

    {:else if subTab === 'finder'}
      <div class="row">
        <input class="input" bind:value={placeId} placeholder="Place ID" />
        <input class="input wide" bind:value={targetUserQuery} placeholder="Target Username or User ID" />
        <button type="button" class="btn-cta" disabled={busy} onclick={runPlayerFinder}>
          {busy ? 'Scanning…' : 'Scan Servers'}
        </button>
      </div>
      {#if finderMatch}
        <div class="result-box match-row">
          <span>Matched Server JobId: <strong class="mono">{finderMatch.job_id}</strong> (scanned {finderMatch.servers_scanned} server(s))</span>
          <button
            type="button"
            class="btn-cta compact-cta"
            onclick={() => joinPlaceDirect(Number(placeId.trim()), finderMatch?.job_id)}
          >
            Join Server
          </button>
        </div>
      {/if}

    {:else if subTab === 'universe'}
      <div class="row">
        <input class="input" bind:value={universeId} placeholder="Universe ID" />
        <button type="button" class="btn-cta" disabled={busy} onclick={loadUniversePlaces}>Inspect Sub-Places</button>
      </div>
      {#each subPlaces as sp (sp.id)}
        <div class="list-row">
          <strong>{sp.name}</strong>
          <span class="mono">Place {sp.id}</span>
          <div class="row-btns">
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
            <button type="button" class="mini accent" onclick={() => joinPlaceDirect(sp.id)}>Join</button>
          </div>
        </div>
      {/each}

    {:else}
      <div class="batch-input-wrap">
        <textarea
          class="batch-area"
          rows="3"
          bind:value={outfitQuery}
          placeholder="Enter usernames or User IDs separated by comma (,), semicolon (;), slash (/), space, or newline&#10;Example: builderman, 156; Roblox / Shedletsky"
        ></textarea>
        <div class="row batch-actions">
          <button type="button" class="btn-cta" disabled={busy} onclick={loadOutfits}>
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
                      {#each item.outfits as o (o.id)}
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
          {#each missingAssets as ma (ma.asset_id)}
            <div>{ma.name} (#{ma.asset_id}) — {ma.price_robux != null ? `${ma.price_robux} R$` : 'Off-sale'}</div>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .view { height: 100%; padding: 20px 24px; display: flex; flex-direction: column; gap: 15px; overflow-y: auto; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; flex-wrap: wrap; }
  .head h1 { margin: 0 0 4px; font-family: var(--font-display); font-size: 22px; letter-spacing: -0.025em; }
  .head p { margin: 0; color: var(--ink-2); font-size: 13px; }
  .pkg-select { height: 36px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--rim); background: var(--surface); color: var(--ink-1); font-size: 12.5px; }

  .subtabs { display: flex; flex-wrap: wrap; gap: 7px; }
  .subtabs button {
    height: 34px; padding: 0 14px; border-radius: 999px;
    border: 1px solid var(--rim); background: var(--surface); color: var(--ink-2); font-size: 12.5px; font-weight: 560; cursor: pointer;
  }
  .subtabs button.active { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--ink-1); }

  .panel { padding: 18px; display: flex; flex-direction: column; gap: 14px; }
  .top-head { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; }
  .sub-meta { display: block; font-size: 12px; color: var(--ink-3); margin-top: 2px; line-height: 1.45; }
  .link-hero strong { font-size: 15px; color: var(--ink-1); }
  .link-hero code { font-family: var(--font-mono); font-size: 11.5px; color: var(--accent); }

  .top-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(255px, 1fr));
    gap: 11px;
  }

  .game-card {
    padding: 11px;
    display: flex;
    align-items: center;
    gap: 12px;
  }

  .game-thumb {
    position: relative;
    width: 64px;
    height: 64px;
    border-radius: 13px;
    overflow: hidden;
    background: var(--well);
    border: 1px solid var(--rim);
    flex-shrink: 0;
    display: flex;
    align-items: center;
    justify-content: center;
  }
  .game-thumb img { width: 100%; height: 100%; object-fit: cover; display: block; }
  .thumb-fallback { font-size: 15px; font-weight: 700; color: var(--accent); }
  .rank-badge {
    position: absolute;
    top: 4px;
    left: 4px;
    font-size: 10px;
    font-weight: 700;
    padding: 1px 6px;
    border-radius: 6px;
    background: rgba(9, 11, 16, 0.78);
    color: #fff;
    font-family: var(--font-mono);
  }

  .game-info {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .game-name {
    font-size: 13.5px;
    font-weight: 650;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .game-stats { display: flex; align-items: center; gap: 7px; font-size: 11.5px; }
  .ccu { color: var(--live); font-weight: 600; }
  .genre { color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .game-btns { display: flex; gap: 6px; align-items: center; }

  .compact-cta { height: 29px; padding: 0 12px; font-size: 12px; border-radius: 8px; }
  .legal-note { margin: 4px 0 0; font-size: 11px; color: var(--ink-3); line-height: 1.48; }
  .empty-msg { margin: 0; font-size: 13px; color: var(--ink-2); }

  .row { display: flex; flex-wrap: wrap; gap: 9px; align-items: center; }
  .row-btns { display: flex; gap: 6px; align-items: center; }
  .match-row { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; }

  .input { height: 38px; padding: 0 12px; border-radius: 11px; border: 1px solid var(--rim); background: var(--well); color: var(--ink-1); font-size: 13px; }
  .input.wide { flex: 1 1 200px; min-width: 0; }
  .list { display: flex; flex-direction: column; gap: 7px; max-height: 380px; overflow-y: auto; }
  .list-row { display: flex; justify-content: space-between; align-items: center; gap: 10px; padding: 10px 12px; border-radius: 11px; background: var(--well); border: 1px solid var(--rim); font-size: 12.5px; }
  .result-box { padding: 12px 14px; border-radius: 12px; background: var(--accent-soft); border: 1px solid var(--accent-rim); font-size: 12.5px; color: var(--ink-1); }
  .mono { font-family: var(--font-mono); }

  .btn { height: 38px; padding: 0 15px; border-radius: 11px; border: 1px solid var(--rim); font-size: 13px; font-weight: 600; cursor: pointer; }
  .btn.ghost { background: var(--surface); color: var(--ink-1); }
  .mini { height: 29px; padding: 0 11px; border-radius: 8px; border: 1px solid var(--rim); background: var(--surface); color: var(--ink-1); font-size: 11.5px; font-weight: 560; cursor: pointer; white-space: nowrap; }
  .mini.accent { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); font-weight: 650; }

  .batch-input-wrap { display: flex; flex-direction: column; gap: 10px; }
  .batch-area { width: 100%; padding: 10px 12px; border-radius: 12px; border: 1px solid var(--rim); background: var(--well); color: var(--ink-1); font-size: 13px; font-family: inherit; resize: vertical; min-height: 76px; outline: none; }
  .inspect-scroll { display: flex; flex-direction: column; gap: 10px; max-height: 440px; overflow-y: auto; padding-right: 4px; }
  .inspect-row { display: flex; align-items: flex-start; gap: 14px; padding: 12px 14px; border-radius: 13px; background: var(--well); border: 1px solid var(--rim); }
  .inspect-row.row-err { border-color: var(--crimson-rim-mid); background: var(--crimson-soft); }
  .av-img { width: 64px; height: 64px; border-radius: 12px; object-fit: cover; border: 1px solid var(--rim); flex-shrink: 0; }
  .av-placeholder { width: 64px; height: 64px; border-radius: 12px; background: var(--surface); border: 1px solid var(--rim); display: grid; place-items: center; font-weight: 700; color: var(--ink-2); flex-shrink: 0; }
  .av-info { flex: 1; display: flex; flex-direction: column; gap: 6px; min-width: 0; }
  .meta-line { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .uname-main { font-size: 14px; color: var(--ink-1); }
  .disp-name { font-size: 12px; color: var(--ink-2); }
  .tag { font-size: 11.5px; padding: 2px 8px; border-radius: 999px; background: var(--surface); color: var(--ink-1); border: 1px solid var(--rim); }
  .tag-ok { background: var(--live-soft); color: var(--live); border-color: var(--live-rim); }
  .tag-ban { background: var(--crimson-soft); color: var(--crimson); border-color: var(--crimson-rim-mid); }
  .av-ids { margin: 0; font-size: 11.5px; color: var(--ink-2); word-break: break-all; }
  .outfit-chips { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 2px; }
  .outfit-pill { display: inline-flex; align-items: center; gap: 8px; padding: 3px 4px 3px 10px; border-radius: 8px; background: var(--accent-soft); border: 1px solid var(--accent-rim); font-size: 11.5px; }
  .dim-note { font-size: 11.5px; color: var(--ink-3); }
  .err-msg { margin: 0; font-size: 12px; color: var(--crimson); }
  .copy-btn { align-self: center; }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .panel { padding: 14px; }
    .input, .input.wide { min-width: 0; width: 100%; }
    .list-row, .inspect-row { flex-wrap: wrap; }
    .inspect-scroll, .list { max-height: none; overflow: visible; }
    .top-grid { grid-template-columns: 1fr; }
  }
</style>
