<!--
  26-Tool Account Automation Studio with in-view Target Account Selector and centered Popup Execution Modal.
  @version 1.0.10
  Changelog:
  - 1.0.10 (2026-12-16): Align mobile breakpoint to 860px and clamp search input and tool grid columns cleanly on narrow desktop windows.
  - 1.0.9 (2026-12-15): Use shared isStatusAgnosticTool & formatLoginSource helpers (unlocking formatted_text_export & copy_full_credentials), support 26th tool Open Multi-Browser (2+) min-2 enforcement, and polish narrow mobile filter bars.
  - 1.0.8 (2026-12-15): Clarify 0-live-accounts banner (local copy/Check Live remain available) and add toast feedback when cancelling an active batch job.
  - 1.0.7 (2026-12-15): Include copy_username, copy_password, and copy_credentials as status-agnostic local vault tools so expired UserPass accounts can still copy credentials safely.
  - 1.0.6 (2026-12-14): Allow selecting accounts in any status for Check Live Status and Get Cookies, highlight Variables support on both Change Display Name and Change Password, and display all 25 built-in tools.
  - 1.0.5 (2026-12-14): Add single-column mobile card grid and full-width search bar below 820px.
  - 1.0.4 (2026-12-14): Lock unauthenticated/error/cookie-less accounts in the Target Accounts picker and block all tools when no live authenticated account is selected.
  - 1.0.3 (2026-12-14): Add Batch vs Single capacity filter pills, color-coded Batch/Single badges, auto-dim Single-Only tools when >1 account is selected, and highlight Change Display Name template support.
  - 1.0.2 (2026-12-14): Add dedicated Target Account Selector bar inside Tools Studio, fix category & badge enums, and launch every tool via ToolExecutionModal popup.
  - 1.0.1 (2026-12-13): Wire all 24 tools through tools_execute_single with contextual parameter inputs and WarningPopup handling.
  - 1.0.0 (2026-12-13): Initial ToolsStudioView displaying all 24 registered tools and enforcing password-only warning popups.
-->
<script lang="ts">
  import { EN } from '../../lib/i18n/en';
  import { samApi, type ToolMetadata } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { accountDotClass, accountDotTooltip, isAccountOperational } from '../../lib/utils/clipboard';
  import { formatLoginSource, isStatusAgnosticTool } from '../../lib/utils/login-source-labels';

  let categoryFilter = $state<string>('all');
  let modeFilter = $state<'all' | 'batch' | 'single'>('all');
  let accountQuery = $state('');

  let liveAccounts = $derived(appStore.accounts.filter(isAccountOperational));
  let selectedLiveIds = $derived(
    appStore.selectedAccountIds.filter((id) => liveAccounts.some((a) => a.account_id === id)),
  );
  let selectedAnyCount = $derived(appStore.selectedAccountIds.length);
  let batchCount = $derived(appStore.toolsCatalog.filter((t) => t.supports_batch).length);
  let singleCount = $derived(appStore.toolsCatalog.filter((t) => !t.supports_batch).length);
  let multiSelected = $derived(selectedLiveIds.length > 1);
  let multiAnySelected = $derived(selectedAnyCount > 1);

  let visibleTools = $derived.by(() => {
    return appStore.toolsCatalog.filter((t) => {
      if (categoryFilter !== 'all' && t.category !== categoryFilter) return false;
      if (modeFilter === 'batch' && !t.supports_batch) return false;
      if (modeFilter === 'single' && t.supports_batch) return false;
      return true;
    });
  });

  let pickerAccounts = $derived.by(() => {
    const q = accountQuery.trim().toLowerCase();
    if (!q) return appStore.accounts;
    return appStore.accounts.filter(
      (a) =>
        a.username.toLowerCase().includes(q) ||
        a.alias.toLowerCase().includes(q) ||
        a.display_group.toLowerCase().includes(q),
    );
  });

  function selectAllAccounts() {
    appStore.selectedAccountIds = pickerAccounts.map((a) => a.account_id);
  }

  function selectLiveOnly() {
    appStore.selectedAccountIds = liveAccounts.map((a) => a.account_id);
  }

  function clearSelection() {
    appStore.selectedAccountIds = [];
  }

  function launchTool(tool: ToolMetadata) {
    const allowAnyStatus = isStatusAgnosticTool(tool.id);
    if (allowAnyStatus) {
      if (appStore.accounts.length === 0) {
        appStore.pushToast('warn', 'No accounts in vault yet. Add accounts first.');
        return;
      }
      if (appStore.selectedAccountIds.length === 0) {
        appStore.selectedAccountIds = appStore.accounts.map((a) => a.account_id);
      }
      appStore.openToolModal(tool, false);
      return;
    }

    if (liveAccounts.length === 0) {
      appStore.pushToast(
        'error',
        'Tools are locked: no accounts are logged in with a valid cookie. Run Check Live or Open Browser first.',
      );
      return;
    }
    if (tool.id === 'open_multi_browser') {
      const ids = selectedLiveIds.length >= 2 ? selectedLiveIds : liveAccounts.map((a) => a.account_id);
      if (ids.length < 2) {
        appStore.pushToast(
          'warn',
          'Open Multi-Browser requires at least 2 live authenticated accounts. To open 1 account, use Open Browser on its card.',
        );
        return;
      }
      appStore.selectedAccountIds = ids;
      appStore.openToolModal(tool, false);
      return;
    }
    if (selectedLiveIds.length === 0) {
      appStore.selectedAccountIds = [liveAccounts[0].account_id];
    } else {
      appStore.selectedAccountIds = selectedLiveIds;
    }
    if (!tool.supports_batch && appStore.selectedAccountIds.length > 1) {
      appStore.pushToast(
        'warn',
        `${tool.name} is a Single-Account tool. Select exactly 1 account to run it safely.`,
      );
      return;
    }
    appStore.openToolModal(tool, false);
  }
</script>

<section class="view">
  <header class="head">
    <div>
      <h1>{EN.tools.title}</h1>
      <p>{EN.tools.subtitle}</p>
    </div>
    <button
      type="button"
      class="stop-btn"
      onclick={async () => {
        const res = await samApi.toolsCancelActiveBatch();
        appStore.pushToast('info', res.ok && res.data ? 'Cancelled active batch execution.' : 'No batch job is currently running.');
      }}
    >
      {EN.tools.cancelBatch}
    </button>
  </header>

  <section class="account-picker" aria-label="Target account selector">
    <div class="picker-top">
      <div class="picker-title">
        <strong>Target Accounts</strong>
        <span class="sel-pill">{selectedAnyCount} selected ({selectedLiveIds.length}/{liveAccounts.length} live)</span>
      </div>
      <div class="picker-actions">
        <input class="mini-search" type="search" bind:value={accountQuery} placeholder="Filter accounts…" />
        <button type="button" class="mini-btn" onclick={selectAllAccounts}>Select All</button>
        <button type="button" class="mini-btn" onclick={selectLiveOnly}>Live Only</button>
        <button type="button" class="mini-btn" onclick={clearSelection}>Clear</button>
      </div>
    </div>

    {#if appStore.accounts.length === 0}
      <p class="empty-picker">No accounts in vault yet. Go to <strong>Sign In &amp; Import</strong> to add accounts.</p>
    {:else}
      <div class="acc-chips">
        {#each pickerAccounts as acc (acc.account_id)}
          {@const ready = isAccountOperational(acc)}
          {@const checked = appStore.selectedAccountIds.includes(acc.account_id)}
          <button
            type="button"
            class="acc-chip"
            class:checked
            class:non-live-chip={!ready}
            onclick={() => appStore.toggleAccountSelection(acc.account_id)}
            title={ready ? accountDotTooltip(acc) : `${accountDotTooltip(acc)} (Eligible for Check Live & Get Cookies)`}
          >
            <span class="dot {accountDotClass(acc)}"></span>
            <span class="chip-name">@{acc.username || 'unnamed'}</span>
            <span class="chip-src">{ready ? formatLoginSource(acc.login_source) : acc.status}</span>
          </button>
        {/each}
      </div>
    {/if}
  </section>

  <div class="filters-row">
    <div class="filters">
      <button type="button" class:active={modeFilter === 'all'} onclick={() => (modeFilter = 'all')}>
        All Modes ({appStore.toolsCatalog.length})
      </button>
      <button type="button" class:active={modeFilter === 'batch'} onclick={() => (modeFilter = 'batch')}>
        Batch + Single ({batchCount})
      </button>
      <button type="button" class:active={modeFilter === 'single'} onclick={() => (modeFilter = 'single')}>
        Single Only ({singleCount})
      </button>
    </div>
    <div class="filters">
      <button type="button" class:active={categoryFilter === 'all'} onclick={() => (categoryFilter = 'all')}>
        All Categories
      </button>
      <button type="button" class:active={categoryFilter === 'inspection_and_export'} onclick={() => (categoryFilter = 'inspection_and_export')}>
        Inspection &amp; Export
      </button>
      <button type="button" class:active={categoryFilter === 'account_security'} onclick={() => (categoryFilter = 'account_security')}>
        Account Security
      </button>
      <button type="button" class:active={categoryFilter === 'social_and_avatar'} onclick={() => (categoryFilter = 'social_and_avatar')}>
        Social &amp; Avatar
      </button>
      <button type="button" class:active={categoryFilter === 'creator_and_economy'} onclick={() => (categoryFilter = 'creator_and_economy')}>
        Creator &amp; Economy
      </button>
    </div>
  </div>

  {#if liveAccounts.length === 0}
    <div class="mode-notice locked-notice">
      <strong>Live Roblox API tools are locked:</strong> No accounts currently hold a valid <code>.ROBLOSECURITY</code> cookie. <strong>Check Live</strong>, <strong>Open Browser</strong>, and local <strong>Copy</strong> tools remain available.
    </div>
  {:else if multiSelected}
    <div class="mode-notice">
      <strong>{selectedLiveIds.length} live accounts selected:</strong>
      Batch-capable tools run across all selected accounts; <strong>Single Only</strong> tools are dimmed to prevent accidental bulk changes.
    </div>
  {/if}

  <div class="tool-grid">
    {#each visibleTools as tool (tool.id)}
      {@const statusAgnostic = isStatusAgnosticTool(tool.id)}
      {@const noLive = statusAgnostic ? appStore.accounts.length === 0 : liveAccounts.length === 0}
      {@const activeSelCount = statusAgnostic ? selectedAnyCount : selectedLiveIds.length}
      {@const lockedForMulti = !tool.supports_batch && (statusAgnostic ? multiAnySelected : multiSelected)}
      {@const needsTwoLive = tool.id === 'open_multi_browser' && liveAccounts.length < 2}
      {@const cardDisabled = noLive || lockedForMulti || needsTwoLive}
      <article class="tool-card" class:dimmed={cardDisabled}>
        <div class="tool-top">
          <h3>{tool.name}</h3>
          <div class="badge-group">
            {#if tool.id === 'change_display_name' || tool.id === 'change_password'}
              <span class="req-badge tpl">Variables</span>
            {/if}
            <span class="req-badge" class:pw={tool.credential_requirement === 'requires_user_pass_password'}>
              {#if tool.credential_requirement === 'requires_user_pass_password'}
                {EN.tools.passwordOnlyBadge}
              {:else if tool.credential_requirement === 'requires_cookie'}
                {EN.tools.cookieBadge}
              {:else}
                {EN.tools.anyBadge}
              {/if}
            </span>
          </div>
        </div>
        <p>{tool.description}</p>
        <div class="tool-foot">
          <span class="cap-pill" class:cap-batch={tool.supports_batch} class:cap-single={!tool.supports_batch}>
            {tool.id === 'open_multi_browser' ? 'Min 2 Live' : tool.supports_batch ? 'Batch + Single' : 'Single Only'}
          </span>
          <button
            type="button"
            class="run-btn"
            disabled={cardDisabled}
            title={noLive
              ? 'Blocked: sign in with at least one valid account first'
              : needsTwoLive
                ? 'Requires at least 2 live authenticated accounts'
                : lockedForMulti
                  ? 'Select exactly 1 account to run this Single-Account tool'
                  : 'Open tool'}
            onclick={() => launchTool(tool)}
          >
            {#if noLive}
              Login Required
            {:else if needsTwoLive}
              Min 2 Live
            {:else if lockedForMulti}
              Select 1 Account
            {:else if tool.supports_batch && activeSelCount > 1}
              Run ({activeSelCount})
            {:else}
              {EN.tools.runSelected}
            {/if}
          </button>
        </div>
      </article>
    {/each}
  </div>
</section>

<style>
  .view { height: 100%; padding: 22px 26px; display: flex; flex-direction: column; gap: 14px; overflow-y: auto; }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 14px; }
  .head h1 { margin: 0 0 4px; font-size: 20px; }
  .head p { margin: 0; color: var(--sam-muted); font-size: 13px; }
  .stop-btn { height: 34px; padding: 0 14px; border-radius: var(--sam-radius-sm); border: 1px solid rgba(255, 69, 58, 0.45); background: rgba(255, 69, 58, 0.14); color: var(--sam-red); font-size: 12.5px; font-weight: 600; cursor: pointer; }

  .account-picker { background: var(--sam-surface); border: 1px solid var(--sam-border-strong); border-radius: var(--sam-radius-md); padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
  .picker-top { display: flex; flex-wrap: wrap; justify-content: space-between; align-items: center; gap: 10px; }
  .picker-title { display: flex; align-items: center; gap: 10px; font-size: 13.5px; }
  .sel-pill { font-size: 11.5px; padding: 2px 9px; border-radius: 999px; background: rgba(127, 178, 255, 0.15); color: var(--sam-blue); font-weight: 600; }
  .picker-actions { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; }
  .mini-search { height: 30px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--sam-border); background: var(--sam-bg); color: var(--sam-ink); font-size: 12px; flex: 1 1 160px; max-width: 240px; min-width: 120px; }
  .mini-btn { height: 30px; padding: 0 10px; border-radius: 8px; border: 1px solid var(--sam-border); background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); font-size: 11.5px; font-weight: 600; cursor: pointer; }
  .mini-btn:hover { background: var(--sam-surface-hover); }
  .empty-picker { margin: 0; font-size: 12.5px; color: var(--sam-muted); }
  .acc-chips { display: flex; flex-wrap: wrap; gap: 6px; max-height: 112px; overflow-y: auto; }
  .acc-chip { display: inline-flex; align-items: center; gap: 7px; height: 30px; padding: 0 10px; border-radius: 999px; border: 1px solid var(--sam-border); background: rgba(255, 255, 255, 0.03); color: var(--sam-muted); font-size: 12px; cursor: pointer; }
  .acc-chip.checked { background: rgba(127, 178, 255, 0.16); border-color: rgba(127, 178, 255, 0.5); color: var(--sam-ink); }
  .acc-chip.non-live-chip { border-style: dashed; border-color: rgba(255, 159, 10, 0.42); }
  .acc-chip.non-live-chip.checked { border-style: solid; border-color: var(--sam-amber); background: rgba(255, 159, 10, 0.14); color: var(--sam-ink); }
  .mode-notice.locked-notice { background: rgba(255, 69, 58, 0.1); border-color: rgba(255, 69, 58, 0.38); color: var(--sam-red); }
  .dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
  .dot.dot-green { background: var(--sam-green); }
  .dot.dot-amber { background: var(--sam-amber); }
  .dot.dot-red { background: var(--sam-red); }
  .chip-name { font-weight: 600; }
  .chip-src { font-size: 10.5px; opacity: 0.72; }

  .filters-row { display: flex; flex-direction: column; gap: 8px; }
  .filters { display: flex; flex-wrap: wrap; gap: 8px; }
  .filters button { height: 30px; padding: 0 12px; border-radius: var(--sam-radius-pill); border: 1px solid var(--sam-border); background: var(--sam-surface); color: var(--sam-muted); font-size: 12px; cursor: pointer; }
  .filters button.active { background: rgba(127, 178, 255, 0.16); border-color: rgba(127, 178, 255, 0.4); color: var(--sam-ink); }
  .mode-notice { padding: 9px 13px; border-radius: 10px; background: rgba(127, 178, 255, 0.08); border: 1px solid rgba(127, 178, 255, 0.28); font-size: 12px; color: var(--sam-muted); }

  .tool-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(100%, 270px), 1fr)); gap: 12px; }
  .tool-card { background: var(--sam-surface); border: 1px solid var(--sam-border); border-radius: var(--sam-radius-md); padding: 16px; display: flex; flex-direction: column; justify-content: space-between; gap: 10px; transition: opacity 0.15s ease, border-color 0.15s ease; }
  .tool-card.dimmed { opacity: 0.45; border-style: dashed; }
  .tool-top { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .tool-top h3 { margin: 0; font-size: 14px; }
  .badge-group { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; justify-content: flex-end; }
  .req-badge { font-size: 10.5px; padding: 2px 8px; border-radius: var(--sam-radius-pill); background: rgba(127, 178, 255, 0.12); color: var(--sam-blue); white-space: nowrap; }
  .req-badge.pw { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }
  .req-badge.tpl { background: rgba(199, 184, 255, 0.16); color: var(--sam-purple); }
  .tool-card p { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }
  .tool-foot { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .cap-pill { font-size: 11px; font-weight: 600; padding: 3px 9px; border-radius: 999px; border: 1px solid var(--sam-border); }
  .cap-pill.cap-batch { background: rgba(48, 209, 88, 0.12); border-color: rgba(48, 209, 88, 0.35); color: var(--sam-green); }
  .cap-pill.cap-single { background: rgba(255, 159, 10, 0.1); border-color: rgba(255, 159, 10, 0.3); color: var(--sam-amber); }
  .run-btn { height: 30px; padding: 0 12px; border-radius: 8px; border: none; background: rgba(255, 255, 255, 0.08); color: var(--sam-ink); font-size: 12px; font-weight: 600; cursor: pointer; }
  .run-btn:hover:not(:disabled) { background: var(--sam-blue); color: #050608; }
  .run-btn:disabled { cursor: not-allowed; opacity: 0.65; }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; gap: 12px; }
    .head { flex-direction: column; gap: 8px; }
    .mini-search { width: 100%; }
    .tool-grid { grid-template-columns: 1fr; }
    .acc-chips { max-height: none; }
  }
</style>
