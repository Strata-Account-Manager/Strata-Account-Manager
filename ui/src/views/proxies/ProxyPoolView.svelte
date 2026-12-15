<!--
  Per-Account Proxy Pool & Routing view with multi-format import, parallel health probing, and Non-VN filters.
  @version 1.0.5
  Changelog:
  - 1.0.5 (2026-12-16): Align mobile proxy card breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.4 (2026-12-15): Upgrade to Strata Liquid Glass surfaces and add native touch-friendly card list layout on mobile viewports (<= 820px) replacing horizontal table scroll.
  - 1.0.3 (2026-12-15): Wrap filter pills, preserve minimum table width inside touch-scrollable container, and avoid narrow-viewport action button clipping.
  - 1.0.2 (2026-12-15): Mark proxy import textarea data-no-persist to prevent credential leakage to localStorage and show toast feedback on proxy deletion.
  - 1.0.1 (2026-12-14): Make ProxyPoolView responsive below 820px with stacked import controls and touch-scrollable proxy table.
  - 1.0.0 (2026-12-13): Initial ProxyPoolView supporting HTTP/HTTPS/SOCKS4/SOCKS5 import, multi-check, and collision-safe assignment.
-->
<script lang="ts">
  import { EN } from '../../lib/i18n/en';
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';

  let importText = $state('');
  let filterMode = $state<'all' | 'online' | 'non_vn'>('all');
  let checking = $state(false);

  let visibleProxies = $derived.by(() => {
    return appStore.proxies.filter((p) => {
      if (filterMode === 'online') return p.health_state === 'online';
      if (filterMode === 'non_vn') return p.health_state === 'online' && p.country_code !== 'VN';
      return true;
    });
  });

  async function importProxies() {
    if (!importText.trim()) return;
    const res = await samApi.proxyImportLines(importText);
    if (res.ok && res.data) {
      importText = '';
      await appStore.refreshProxies();
      appStore.pushToast(
        'success',
        `Imported ${res.data.imported} proxies (${res.data.duplicates} duplicates skipped).`,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Proxy import failed.');
    }
  }

  async function runMultiCheck() {
    checking = true;
    const res = await samApi.proxyMultiCheck();
    checking = false;
    if (res.ok && res.data) {
      appStore.proxies = res.data;
      appStore.pushToast('success', `Checked ${res.data.length} proxy endpoint(s).`);
    }
  }

  async function assignDedicated(proxyId: string) {
    if (appStore.selectedAccountIds.length === 0) {
      appStore.pushToast('warn', 'Select accounts in Accounts Deck first.');
      return;
    }
    const res = await samApi.proxyAssignAccounts(appStore.selectedAccountIds, 'dedicated', proxyId);
    if (res.ok) {
      appStore.pushToast('success', `Assigned proxy to ${res.data} account(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Dedicated IP collision blocked.');
    }
  }
</script>

<section class="view">
  <header class="head">
    <div>
      <h1>{EN.proxies.title}</h1>
      <p>Native HTTP, HTTPS, SOCKS4, and SOCKS5 routing with local loopback auth relay, 6 pool algorithms, and dedicated IP collision protection.</p>
    </div>
    <button type="button" class="btn primary" disabled={checking} onclick={runMultiCheck}>
      {checking ? 'Probing…' : EN.proxies.multiCheckButton}
    </button>
  </header>

  <div class="import-box">
    <textarea
      rows="3"
      bind:value={importText}
      data-no-persist="true"
      placeholder="Paste proxies (socks5://user:pass@host:port, host:port:user:pass, [::1]:1080) — lines starting with # are ignored…"
    ></textarea>
    <button type="button" class="btn ghost" onclick={importProxies}>{EN.proxies.importButton}</button>
  </div>

  <div class="filters">
    <button type="button" class:active={filterMode === 'all'} onclick={() => (filterMode = 'all')}>
      {EN.proxies.filterAll} ({appStore.proxies.length})
    </button>
    <button type="button" class:active={filterMode === 'online'} onclick={() => (filterMode = 'online')}>
      {EN.proxies.filterOnline}
    </button>
    <button type="button" class:active={filterMode === 'non_vn'} onclick={() => (filterMode = 'non_vn')}>
      {EN.proxies.filterNonVn}
    </button>
  </div>

  <div class="table-wrap glass-surface desktop-table">
    <table>
      <thead>
        <tr>
          <th>Name</th>
          <th>Endpoint</th>
          <th>Auth</th>
          <th>Health</th>
          <th>Country</th>
          <th>Exit IP</th>
          <th>RTT</th>
          <th>Action</th>
        </tr>
      </thead>
      <tbody>
        {#each visibleProxies as p (p.id)}
          <tr>
            <td>{p.name}</td>
            <td class="mono">{p.display_endpoint}</td>
            <td>{p.has_auth ? 'Auth' : 'Open'}</td>
            <td><span class="state {p.health_state}">{p.health_state}</span></td>
            <td>{p.country_code ?? '—'}</td>
            <td class="mono">{p.exit_ip ?? '—'}</td>
            <td>{p.latency_ms !== null ? `${p.latency_ms} ms` : '—'}</td>
            <td>
              <button type="button" class="mini" onclick={() => assignDedicated(p.id)}>Assign</button>
              <button
                type="button"
                class="mini del"
                onclick={async () => {
                  await samApi.proxyDelete(p.id);
                  await appStore.refreshProxies();
                  appStore.pushToast('info', `Removed proxy "${p.name}".`);
                }}
              >
                Remove
              </button>
            </td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>

  <div class="mobile-proxy-cards">
    {#each visibleProxies as p (p.id)}
      <article class="proxy-card glass-card">
        <div class="pc-head">
          <strong>{p.name}</strong>
          <span class="state {p.health_state}">{p.health_state}</span>
        </div>
        <div class="mono pc-ep">{p.display_endpoint}</div>
        <div class="pc-meta">
          <span>{p.has_auth ? 'Auth' : 'Open'}</span>
          <span>Country: {p.country_code ?? '—'}</span>
          <span>RTT: {p.latency_ms !== null ? `${p.latency_ms} ms` : '—'}</span>
        </div>
        <div class="pc-actions">
          <button type="button" class="mini" onclick={() => assignDedicated(p.id)}>Assign Selected</button>
          <button
            type="button"
            class="mini del"
            onclick={async () => {
              await samApi.proxyDelete(p.id);
              await appStore.refreshProxies();
              appStore.pushToast('info', `Removed proxy "${p.name}".`);
            }}
          >
            Remove
          </button>
        </div>
      </article>
    {/each}
  </div>
</section>

<style>
  .view {
    height: 100%;
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow-y: auto;
  }

  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 12px;
  }
  .head h1 { margin: 0 0 4px; font-size: 20px; }
  .head p { margin: 0; color: var(--sam-muted); font-size: 13px; }

  .import-box {
    display: flex;
    gap: 10px;
    align-items: stretch;
  }

  textarea {
    flex: 1;
    background: var(--sam-surface);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-sm);
    color: var(--sam-ink);
    padding: 10px 12px;
    font-size: 12.5px;
    resize: vertical;
  }

  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .filters button {
    height: 28px;
    padding: 0 12px;
    border-radius: var(--sam-radius-pill);
    border: 1px solid var(--sam-border);
    background: var(--sam-surface);
    color: var(--sam-muted);
    font-size: 12px;
    cursor: pointer;
  }
  .filters button.active {
    background: rgba(127, 178, 255, 0.16);
    border-color: rgba(127, 178, 255, 0.4);
    color: var(--sam-ink);
  }

  .table-wrap {
    flex: 1;
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: var(--sam-radius-md);
    overflow: auto;
  }

  table {
    width: 100%;
    min-width: 640px;
    border-collapse: collapse;
    font-size: 12.5px;
  }

  th, td {
    padding: 10px 12px;
    text-align: left;
    border-bottom: 1px solid var(--sam-border);
  }

  th { color: var(--sam-dim); font-weight: 600; font-size: 11.5px; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }

  .state.online { color: var(--sam-green); }
  .state.offline, .state.timeout, .state.auth_failed { color: var(--sam-red); }

  .btn {
    height: 36px;
    padding: 0 16px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); }

  .mini {
    height: 26px;
    padding: 0 9px;
    border-radius: 6px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.05);
    color: var(--sam-ink);
    font-size: 11.5px;
    cursor: pointer;
    margin-right: 4px;
  }
  .mini.del { color: var(--sam-red); }

  .mobile-proxy-cards { display: none; }
  .proxy-card { padding: 13px; display: flex; flex-direction: column; gap: 7px; }
  .pc-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; }
  .pc-ep { font-size: 12px; color: var(--ink-2); word-break: break-all; }
  .pc-meta { display: flex; flex-wrap: wrap; gap: 8px; font-size: 11.5px; color: var(--ink-3); }
  .pc-actions { display: flex; gap: 8px; margin-top: 2px; }
  .pc-actions .mini { flex: 1; height: 36px; margin-right: 0; }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .head { flex-direction: column; }
    .head .btn, .import-box .btn { width: 100%; }
    .import-box { flex-direction: column; }
    .desktop-table { display: none; }
    .mobile-proxy-cards { display: flex; flex-direction: column; gap: 10px; }
  }
</style>
