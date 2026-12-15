<!--
  Modern Dark Minimalist Accounts Deck with inline metadata editing, Quick Actions, and Quick Launch Dock.
  Onboarding & Migration live in the dedicated Sign In & Import workspace tab.
  @version 1.0.12
  Changelog:
  - 1.0.12 (2026-12-15): Format all 6 Roblox login methods cleanly, separate HBA/Standard/Raw Cookie badges, rename unauthenticated browser button to Verify Account, add Open Multi-Browser (2+) toolbar action, and wire grouped right-click AccountContextMenu.
  - 1.0.11 (2026-12-15): Display HBA Bound vs Raw Cookie badges and add 1-click Re-bind HBA action button on account cards.
  - 1.0.10 (2026-12-15): Add optional Update Password and Update TOTP Secret fields to the inline Account Editor drawer.
  - 1.0.9 (2026-12-15): Surface launcher and delete error toasts cleanly and replace hardcoded dark launch-dock background with theme-aware surface variable.
  - 1.0.8 (2026-12-15): Require native confirmation modal before Delete Selected and optimize large account lists with content-visibility: auto.
  - 1.0.7 (2026-12-14): Unlock per-card Copy Password and Copy User:Pass buttons for expired UserPass accounts (cookie-only accounts still trigger strict English WARN + Popup).
  - 1.0.6 (2026-12-14): Unlock Open Browser for all account states (CAPTCHA/expired recovery), unlock Check Live across all selected/filtered accounts, and add multi-account batch copy actions (User:Pass, Full Credentials, Password) 1-per-line.
  - 1.0.5 (2026-12-14): Add full mobile responsive layout below 820px (single-column account grid, wrapped Quick Launch Dock, touch-friendly spacing, zero horizontal overflow).
  - 1.0.4 (2026-12-14): Strictly lock Open Browser, Copy Password, Copy User:Pass, Check Live, Check Robux, and Join Game for accounts that are not authenticated with a valid cookie.
  - 1.0.3 (2026-12-14): Auto-detect pasted Roblox VIP/Private Server share URLs in Quick Launch Dock and launch directly in private_server mode.
  - 1.0.2 (2026-12-14): Enforce strict RED status dots for unverified/no-cookie/failed accounts, open ToolExecutionModal on Check Live/Robux, and show feedback on Tile Windows.
  - 1.0.1 (2026-12-13): Move Sign In/Import to dedicated SignInHubView tab and add inline account Alias/Group/Note/SavedPlace editor.
  - 1.0.0 (2026-12-13): Initial AccountsDeckView built fresh for Strata Account Manager (SAM).
-->
<script lang="ts">
  import AccountContextMenu from '../../lib/components/AccountContextMenu.svelte';
  import { EN } from '../../lib/i18n/en';
  import { samApi, type AccountViewDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { accountDotClass, accountDotTooltip, isAccountOperational } from '../../lib/utils/clipboard';
  import { formatLoginSource, sessionBindingBadge } from '../../lib/utils/login-source-labels';

  let selectedOperationalIds = $derived.by(() =>
    appStore.selectedAccountIds.filter((id) => {
      const acc = appStore.accounts.find((a) => a.account_id === id);
      return Boolean(acc && isAccountOperational(acc));
    }),
  );

  let placeIdInput = $state('');
  let jobOrVipInput = $state('');
  let editingAccount = $state<AccountViewDto | null>(null);
  let editAlias = $state('');
  let editGroup = $state('');
  let editDesc = $state('');
  let editSavedPlace = $state('');
  let editNoRefresh = $state(false);
  let editPassword = $state('');
  let editTotpSecret = $state('');
  let ctxOpen = $state(false);
  let ctxX = $state(0);
  let ctxY = $state(0);
  let ctxAccount = $state<AccountViewDto | null>(null);

  function openContextMenu(e: MouseEvent, acc: AccountViewDto) {
    e.preventDefault();
    ctxAccount = acc;
    ctxX = e.clientX;
    ctxY = e.clientY;
    ctxOpen = true;
  }

  async function deleteAccountIds(ids: string[]) {
    if (ids.length === 0) return;
    const ok = await appStore.requestConfirm({
      title: `Delete ${ids.length} Selected Account(s)?`,
      message: 'Selected accounts will be permanently removed from your encrypted vault.',
      confirmLabel: 'Delete Accounts',
      tone: 'danger',
    });
    if (!ok) return;
    const res = await samApi.vaultDeleteAccounts(ids);
    if (res.ok) {
      appStore.selectedAccountIds = appStore.selectedAccountIds.filter((id) => !ids.includes(id));
      await appStore.refreshAccounts();
      appStore.pushToast('info', `Removed ${res.data ?? 0} account(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed deleting selected accounts.');
    }
  }

  function openEditor(acc: AccountViewDto) {
    editingAccount = acc;
    editAlias = acc.alias;
    editGroup = acc.group;
    editDesc = acc.description;
    editSavedPlace = acc.saved_place_id ? String(acc.saved_place_id) : '';
    editNoRefresh = acc.no_cookie_refresh;
    editPassword = '';
    editTotpSecret = '';
  }

  async function saveEditor() {
    if (!editingAccount) return;
    const res = await samApi.vaultUpdateAccountMeta({
      account_id: editingAccount.account_id,
      alias: editAlias,
      group: editGroup,
      description: editDesc,
      saved_place_id: Number(editSavedPlace.trim()) || 0,
      no_cookie_refresh: editNoRefresh,
      password: editPassword ? editPassword : undefined,
      totp_secret: editTotpSecret.trim() ? editTotpSecret.trim() : undefined,
    });
    if (res.ok) {
      editingAccount = null;
      editPassword = '';
      editTotpSecret = '';
      await appStore.refreshAccounts();
      appStore.pushToast('success', 'Account details saved to encrypted vault.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed saving account metadata.');
    }
  }

  async function openIsolatedBrowser(acc: AccountViewDto, rebindHba = false) {
    await appStore.openAccountBrowser(
      acc.account_id,
      acc.username || acc.account_id.slice(0, 8),
      undefined,
      undefined,
      undefined,
      rebindHba,
    );
  }

  async function launchSelected() {
    const ids = selectedOperationalIds;
    if (appStore.selectedAccountIds.length === 0) {
      appStore.pushToast('warn', 'Select at least one authenticated account to launch.');
      return;
    }
    if (ids.length === 0) {
      appStore.pushToast(
        'error',
        'Join Game is blocked: none of the selected accounts are logged in with a valid cookie.',
      );
      return;
    }
    if (ids.length < appStore.selectedAccountIds.length) {
      appStore.pushToast(
        'warn',
        `Skipped ${appStore.selectedAccountIds.length - ids.length} unauthenticated account(s).`,
      );
    }
    const placeId = Number(placeIdInput.trim());
    const job = jobOrVipInput.trim();
    let vipResolved: { place_id: number | null; private_server_link_code: string | null; access_code: string | null } | null = null;
    if (/^https?:\/\//i.test(job)) {
      const r = await samApi.serversResolveVipLink(job);
      if (!r.ok || !r.data) {
        appStore.pushToast('error', r.error?.message ?? 'Invalid VIP / Private Server URL.');
        return;
      }
      vipResolved = r.data;
    }
    let okCount = 0;
    let lastErr = '';
    for (const id of ids) {
      const acc = appStore.accounts.find((a) => a.account_id === id);
      const effectivePlace = placeId || vipResolved?.place_id || acc?.saved_place_id || 0;
      if (!effectivePlace) continue;
      const target = vipResolved
        ? {
            mode: 'private_server',
            place_id: effectivePlace,
            access_code: vipResolved.access_code,
            link_code: vipResolved.private_server_link_code,
          }
        : job
          ? { mode: 'job', place_id: effectivePlace, job_id: job, is_teleport: false }
          : { mode: 'place', place_id: effectivePlace, is_teleport: false };
      const res = await samApi.launcherLaunchAccount(id, target);
      if (res.ok) okCount += 1;
      else if (res.error?.message) lastErr = res.error.message;
    }
    if (okCount === 0 && !placeId && !vipResolved?.place_id) {
      appStore.pushToast('warn', 'Enter a Place ID, VIP link, or set a per-account Saved Place ID first.');
      return;
    }
    if (okCount === 0 && lastErr) {
      appStore.pushToast('error', lastErr);
      return;
    }
    appStore.pushToast('info', `Dispatched ${okCount}/${ids.length} client launch(es).`);
  }

  async function deleteSelected() {
    await deleteAccountIds([...appStore.selectedAccountIds]);
  }

  async function runQuickBatch(kind: 'live' | 'robux') {
    const toolId = kind === 'live' ? 'check_live' : 'check_robux';
    const meta = appStore.toolsCatalog.find((t) => t.id === toolId);
    if (!meta) return;
    if (kind === 'live') {
      const targetIds =
        appStore.selectedAccountIds.length > 0
          ? [...appStore.selectedAccountIds]
          : appStore.filteredAccounts.map((a) => a.account_id);
      if (targetIds.length === 0) {
        appStore.pushToast('warn', 'No accounts available to check.');
        return;
      }
      appStore.selectedAccountIds = targetIds;
      appStore.openToolModal(meta, true);
      return;
    }
    const liveIds =
      selectedOperationalIds.length > 0
        ? selectedOperationalIds
        : appStore.filteredAccounts.filter(isAccountOperational).map((a) => a.account_id);
    if (liveIds.length === 0) {
      appStore.pushToast('error', 'No logged-in accounts with valid cookies are available for Check Robux.');
      return;
    }
    appStore.selectedAccountIds = liveIds;
    appStore.openToolModal(meta, true);
  }

  async function tileRunningWindows() {
    const res = await samApi.launcherArrangeWindows([{ x: 0, y: 0, width: 1920, height: 1040 }]);
    if (res.ok) {
      appStore.pushToast('info', `Arranged ${res.data ?? 0} running Roblox client window(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed arranging windows.');
    }
  }
</script>

<div class="deck">
  <div class="toolbar">
    <div class="group-chips">
      <button
        type="button"
        class="chip-btn"
        class:active={appStore.selectedGroup === '__ALL__'}
        onclick={() => (appStore.selectedGroup = '__ALL__')}
      >
        {EN.accounts.allGroups} ({appStore.accounts.length})
      </button>
      {#each appStore.groupList as grp}
        <button
          type="button"
          class="chip-btn"
          class:active={appStore.selectedGroup === grp.raw}
          onclick={() => (appStore.selectedGroup = grp.raw)}
        >
          {grp.display} ({grp.count})
        </button>
      {/each}
    </div>

    <div class="action-bar">
      <input
        class="filter-input"
        type="search"
        bind:value={appStore.searchQuery}
        placeholder="Filter username, alias, or note…"
      />
      <button type="button" class="btn primary" onclick={() => (appStore.activeTab = 'signin')}>
        + {EN.accounts.addOrImport}
      </button>
      <button type="button" class="btn ghost" onclick={() => appStore.selectAllFiltered()}>
        {appStore.selectedAccountIds.length === appStore.filteredAccounts.length && appStore.filteredAccounts.length > 0
          ? 'Clear Selection'
          : 'Select All'}
      </button>
      {#if selectedOperationalIds.length >= 2}
        <button
          type="button"
          class="btn ghost"
          onclick={() => void appStore.openMultiBrowser(selectedOperationalIds)}
          title="Open isolated pre-authenticated browser windows for all selected live accounts"
        >
          Multi-Browser ({selectedOperationalIds.length})
        </button>
      {/if}
      <button type="button" class="btn ghost" onclick={() => runQuickBatch('live')}>
        {EN.accounts.checkLive}
      </button>
      <button type="button" class="btn ghost" onclick={() => runQuickBatch('robux')}>
        {EN.accounts.checkRobux}
      </button>
      {#if appStore.selectedAccountIds.length > 0}
        <button
          type="button"
          class="btn ghost"
          onclick={() => appStore.copyBatchWithGuard('copy_credentials', appStore.selectedAccountIds)}
          title="Copy selected UserPass accounts as user:pass[:totp] (1 per line)"
        >
          Copy User:Pass ({appStore.selectedAccountIds.length})
        </button>
        <button
          type="button"
          class="btn ghost"
          onclick={() => appStore.copyBatchWithGuard('copy_full_credentials', appStore.selectedAccountIds)}
          title="Copy selected UserPass accounts as user:pass:totp:cookie (1 per line)"
        >
          Copy Full ({appStore.selectedAccountIds.length})
        </button>
        <button type="button" class="btn danger" onclick={deleteSelected}>
          {EN.accounts.deleteSelected} ({appStore.selectedAccountIds.length})
        </button>
      {/if}
    </div>
  </div>

  {#if editingAccount}
    <div class="editor-bar">
      <div class="editor-head">
        <strong>Editing @{editingAccount.username}</strong>
        <button type="button" class="mini-btn" onclick={() => (editingAccount = null)}>Close</button>
      </div>
      <div class="editor-fields">
        <input class="dock-input" bind:value={editAlias} placeholder="Alias (max 50)" />
        <input class="dock-input" bind:value={editGroup} placeholder="Group (e.g. 001 Main)" />
        <input class="dock-input" bind:value={editSavedPlace} placeholder="Saved Place ID" />
        <input class="dock-input wide" bind:value={editDesc} placeholder="Note / Description" />
        <input
          class="dock-input"
          type="password"
          bind:value={editPassword}
          data-no-persist="true"
          placeholder="Update Password (blank = keep)"
        />
        <input
          class="dock-input"
          type="password"
          bind:value={editTotpSecret}
          data-no-persist="true"
          placeholder="Update 2FA TOTP Secret (blank = keep)"
        />
        <label class="no-ref"><input type="checkbox" bind:checked={editNoRefresh} /> Skip 20-day refresh</label>
        <button type="button" class="btn primary" onclick={saveEditor}>Save</button>
      </div>
    </div>
  {/if}

  <div class="cards-area">
    {#if appStore.filteredAccounts.length === 0}
      <div class="empty-state">
        <h2>{EN.accounts.emptyTitle}</h2>
        <p>{EN.accounts.emptyBody}</p>
        <button type="button" class="btn primary" onclick={() => (appStore.activeTab = 'signin')}>
          Open Sign In &amp; Import Tab
        </button>
      </div>
    {:else}
      <div class="account-grid">
        {#each appStore.filteredAccounts as acc (acc.account_id)}
          {@const selected = appStore.selectedAccountIds.includes(acc.account_id)}
          {@const ready = isAccountOperational(acc)}
          {@const secBadge = ready ? sessionBindingBadge(acc) : null}
          <article
            class="acc-card"
            class:selected
            class:locked-card={!ready}
            oncontextmenu={(e) => openContextMenu(e, acc)}
          >
            <div class="acc-head">
              <label class="acc-select">
                <input
                  type="checkbox"
                  checked={selected}
                  onchange={() => appStore.toggleAccountSelection(acc.account_id)}
                />
                <span class="aging-dot {accountDotClass(acc)}" title={accountDotTooltip(acc)}></span>
                <span class="uname">@{acc.username || 'unnamed'}</span>
              </label>
              <span class="status-pill {acc.status}">{acc.status}</span>
            </div>

            <div class="acc-meta">
              <span class="meta-tag">{acc.display_group || 'Default'}</span>
              <span class="meta-tag">{formatLoginSource(acc.login_source)}</span>
              <span class="meta-tag">R$ {acc.robux_balance ?? '—'}</span>
              {#if acc.has_totp}<span class="meta-tag accent">2FA</span>{/if}
              {#if secBadge}
                <span
                  class="meta-tag"
                  class:hba-bound={secBadge.tone === 'ok'}
                  class:raw-cookie={secBadge.tone === 'warn'}
                  title={secBadge.tone === 'ok'
                    ? 'ECDSA P-256 Hardware-Backed session — survives VPN switches and PC/Mobile 4G sync'
                    : secBadge.tone === 'warn'
                      ? `Imported raw cookie (origin: ${acc.session_ip_country ?? 'unknown'}). Click Re-bind HBA for full VPN immunity`
                      : 'Authenticated Roblox session without local HBA keypair. Click Re-bind HBA to bind a P-256 key'}
                >
                  {secBadge.label}{secBadge.tone === 'warn' && acc.session_ip_country ? ` · ${acc.session_ip_country}` : ''}
                </span>
              {/if}
              {#if acc.saved_place_id}<span class="meta-tag">Place {acc.saved_place_id}</span>{/if}
              {#if !ready}<span class="meta-tag locked-tag">Locked (Needs Verification)</span>{/if}
            </div>

            {#if acc.alias || acc.description}
              <p class="acc-note">{acc.alias ? `${acc.alias} — ` : ''}{acc.description}</p>
            {/if}

            <div class="acc-actions">
              <button
                type="button"
                class="mini-btn"
                class:browser-rescue={!ready}
                title={ready ? 'Open isolated browser already signed into this account' : 'Open sign-in browser to verify account and capture fresh session'}
                onclick={() => openIsolatedBrowser(acc, false)}
              >
                {ready ? EN.accounts.openBrowser : EN.accounts.verifyAccount}
              </button>
              {#if ready && !acc.has_hba_key}
                <button
                  type="button"
                  class="mini-btn hba-rebind"
                  title="Sign in once via isolated browser to bind an ECDSA P-256 HBA keypair so this session survives VPN & 4G IP changes"
                  onclick={() => openIsolatedBrowser(acc, true)}
                >
                  Re-bind HBA
                </button>
              {/if}
              <button
                type="button"
                class="mini-btn"
                title="Copy saved password (UserPass accounts only)"
                onclick={() => appStore.copyPasswordWithGuard(acc.account_id)}
              >
                {EN.accounts.copyPassword}
              </button>
              <button
                type="button"
                class="mini-btn"
                title="Copy user:pass[:totp] (UserPass accounts only)"
                onclick={() => appStore.copyCredentialsWithGuard(acc.account_id)}
              >
                {EN.accounts.copyCredentials}
              </button>
              <button type="button" class="mini-btn" onclick={() => openEditor(acc)}>
                Edit
              </button>
              <button
                type="button"
                class="mini-btn"
                title="More tools & actions (or right-click card)"
                onclick={(e) => openContextMenu(e, acc)}
              >
                ⋯
              </button>
            </div>
          </article>
        {/each}
      </div>
    {/if}
  </div>

  <footer class="launch-dock">
    <span class="dock-label">{EN.accounts.quickLaunchTitle}</span>
    <input class="dock-input" type="text" bind:value={placeIdInput} placeholder={EN.accounts.placeIdPlaceholder} />
    <input class="dock-input wide" type="text" bind:value={jobOrVipInput} placeholder={EN.accounts.jobIdPlaceholder} />
    <button
      type="button"
      class="btn primary"
      disabled={selectedOperationalIds.length === 0}
      title={selectedOperationalIds.length === 0 ? 'Select at least one logged-in account with a valid cookie' : 'Launch selected authenticated account(s)'}
      onclick={launchSelected}
    >
      {EN.accounts.joinGame}
    </button>
    <button type="button" class="btn ghost" onclick={tileRunningWindows}>
      {EN.accounts.tileWindows}
    </button>
  </footer>
</div>

<AccountContextMenu
  open={ctxOpen}
  x={ctxX}
  y={ctxY}
  targetAccount={ctxAccount}
  selectedIds={appStore.selectedAccountIds}
  onClose={() => (ctxOpen = false)}
  onEdit={(acc) => openEditor(acc)}
  onDelete={(ids) => void deleteAccountIds(ids)}
/>

<style>
  .deck {
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 18px 22px;
    overflow: hidden;
  }

  .toolbar { display: flex; flex-direction: column; gap: 10px; }
  .group-chips, .action-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; }

  .chip-btn {
    height: 28px;
    padding: 0 12px;
    border-radius: var(--sam-radius-pill);
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.03);
    color: var(--sam-muted);
    font-size: 12px;
    cursor: pointer;
  }
  .chip-btn.active { background: rgba(127, 178, 255, 0.16); border-color: rgba(127, 178, 255, 0.4); color: var(--sam-ink); }

  .filter-input, .dock-input {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-sm);
    color: var(--sam-ink);
    padding: 8px 12px;
    font-size: 13px;
    outline: none;
  }
  .filter-input { flex: 1; min-width: 200px; }

  .editor-bar {
    padding: 14px 16px;
    border-radius: var(--sam-radius-md);
    background: var(--sam-surface-elevated);
    border: 1px solid rgba(127, 178, 255, 0.35);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .editor-head { display: flex; justify-content: space-between; align-items: center; font-size: 13px; }
  .editor-fields { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .no-ref { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--sam-muted); }

  .cards-area { flex: 1; overflow-y: auto; padding-right: 4px; }
  .empty-state {
    height: 100%;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 10px;
    text-align: center;
    color: var(--sam-muted);
    max-width: 460px;
    margin: 0 auto;
  }

  .account-grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(290px, 1fr)); gap: 12px; }
  .acc-card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: var(--sam-radius-md);
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .acc-card:hover { border-color: var(--sam-border-strong); }
  .acc-card.selected { border-color: var(--sam-blue); background: rgba(127, 178, 255, 0.06); }
  .acc-card.locked-card { border-color: rgba(255, 69, 58, 0.32); }
  .meta-tag.locked-tag { background: rgba(255, 69, 58, 0.14); color: var(--sam-red); font-weight: 600; }
  .mini-btn:disabled, .btn:disabled { opacity: 0.42; cursor: not-allowed; }

  .acc-head { display: flex; align-items: center; justify-content: space-between; gap: 8px; }
  .acc-select { display: flex; align-items: center; gap: 8px; font-weight: 600; font-size: 14px; cursor: pointer; }

  .aging-dot { width: 8px; height: 8px; border-radius: 50%; background: var(--sam-red); flex-shrink: 0; }
  .aging-dot.dot-green { background: var(--sam-green); }
  .aging-dot.dot-amber { background: var(--sam-amber); }
  .aging-dot.dot-red { background: var(--sam-red); }

  .status-pill { font-size: 11px; padding: 2px 8px; border-radius: var(--sam-radius-pill); background: rgba(255, 69, 58, 0.14); color: var(--sam-red); }
  .status-pill.valid { background: rgba(48, 209, 88, 0.16); color: var(--sam-green); }
  .status-pill.pending, .status-pill.checking, .status-pill.rate_limited { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }
  .status-pill.banned_permanent, .status-pill.banned_temporary, .status-pill.invalid_credentials, .status-pill.error, .status-pill.captcha_required, .status-pill.security_check { background: rgba(255, 69, 58, 0.16); color: var(--sam-red); }

  .acc-meta { display: flex; flex-wrap: wrap; gap: 6px; }
  .meta-tag { font-size: 11px; padding: 2px 8px; border-radius: 6px; background: rgba(255, 255, 255, 0.04); color: var(--sam-muted); }
  .meta-tag.accent { color: var(--sam-purple); background: rgba(199, 184, 255, 0.12); }
  .meta-tag.hba-bound { color: var(--sam-green); background: rgba(48, 209, 88, 0.14); font-weight: 600; }
  .meta-tag.raw-cookie { color: var(--sam-amber); background: rgba(255, 159, 10, 0.14); font-weight: 600; }
  .acc-note { margin: 0; font-size: 12px; color: var(--sam-dim); }
  .acc-actions { display: flex; flex-wrap: wrap; gap: 6px; }

  .mini-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.04);
    color: var(--sam-ink);
    font-size: 11.5px;
    cursor: pointer;
  }
  .mini-btn:hover { background: var(--sam-surface-hover); }
  .mini-btn.browser-rescue { border-color: rgba(127, 178, 255, 0.55); background: rgba(127, 178, 255, 0.14); color: var(--sam-blue); font-weight: 600; }
  .mini-btn.hba-rebind { border-color: rgba(255, 159, 10, 0.45); background: rgba(255, 159, 10, 0.12); color: var(--sam-amber); font-weight: 600; }

  .launch-dock {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
    border-radius: var(--sam-radius-md);
    background: var(--sam-surface-elevated, var(--sam-surface));
    border: 1px solid var(--sam-border-strong);
  }
  .dock-label { font-size: 12px; font-weight: 600; color: var(--sam-blue); white-space: nowrap; }
  .dock-input.wide { flex: 1; }

  .btn {
    height: 34px;
    padding: 0 14px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); }
  .btn.danger { background: rgba(255, 69, 58, 0.16); color: var(--sam-red); border-color: rgba(255, 69, 58, 0.4); }

  @media (max-width: 820px) {
    .deck { padding: 14px 12px 24px; height: auto; overflow: visible; }
    .filter-input { min-width: 0; width: 100%; }
    .cards-area { overflow: visible; padding-right: 0; }
    .account-grid { grid-template-columns: 1fr; }
    .launch-dock { flex-wrap: wrap; padding: 12px; gap: 8px; }
    .dock-input, .dock-input.wide { width: 100%; flex: 1 1 100%; }
  }
</style>
