<!--
  Strata Liquid Glass Accounts Deck with dynamic local-time + device-name greeting,
  real 150x150 cached Roblox avatars, optical Amber/Crimson directional luminous status rims,
  Slide-Over Account Inspector Drawer, 1-field VIP/Invite Link Quick Launch, and flex-centered Floating Dock.
  @version 1.0.16
  Changelog:
  - 1.0.16 (2026-12-16): Route multi-account launches through sequential BatchLaunchCoordinator IPC (`launcher_launch_batch`) with live Floating Dock progress pill and instant Cancel button (eliminating 0ms loop).
  - 1.0.15 (2026-12-16): Switch Desktop right-click menu to cascading DesktopAccountContextMenu (4 submenus, 26 tools, 4-way auto-flip) and keep Floating Dock cleanly single-row on Desktop >= 960px.
  - 1.0.14 (2026-12-16): Make Floating Dock input flexible (flex: 1 1 260px) with concise placeholder eliminating text cut-off across all desktop widths and clamp account grid min column width cleanly.
  - 1.0.13 (2026-12-15): Upgrade to Strata Liquid Glass with dynamic greeting, real cached avatars, optical Amber/Crimson rims, Card/Compact toggle, Slide-Over Inspector Drawer, 1-field VIP/Invite link resolution, and flex-centered Floating Dynamic Dock.
  - 1.0.12 (2026-12-15): Format all 6 Roblox login methods cleanly, separate HBA/Standard/Raw Cookie badges, rename unauthenticated browser button to Verify Account, add Open Multi-Browser (2+) toolbar action, and wire grouped right-click AccountContextMenu.
  - 1.0.11 (2026-12-15): Display HBA Bound vs Raw Cookie badges and add 1-click Re-bind HBA action button on account cards.
  - 1.0.0 (2026-12-13): Initial AccountsDeckView built fresh for Strata Account Manager (SAM).
-->
<script lang="ts">
  import AccountAvatar from '../../lib/components/AccountAvatar.svelte';
  import DesktopAccountContextMenu from '../../lib/components/DesktopAccountContextMenu.svelte';
  import AccountInspectorDrawer from '../../lib/components/AccountInspectorDrawer.svelte';
  import { EN } from '../../lib/i18n/en';
  import { samApi, type AccountViewDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { isAccountOperational } from '../../lib/utils/clipboard';
  import { formatLoginSource, sessionBindingBadge } from '../../lib/utils/login-source-labels';
  import { formatLocalTimeGreeting } from '../../lib/utils/greeting';
  import { computeAccountStatusRim } from '../../lib/utils/account-status-rim';

  let viewMode = $state<'grid' | 'compact'>('grid');
  let inspectedAccountId = $state<string | null>(null);
  let dockTargetInput = $state('');
  let dockJobInput = $state('');
  let launching = $state(false);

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

  const greetingText = $derived(formatLocalTimeGreeting(appStore.deviceName));
  const inspectedAccount = $derived(
    inspectedAccountId ? (appStore.accounts.find((a) => a.account_id === inspectedAccountId) ?? null) : null,
  );

  const selectedOperationalIds = $derived.by(() =>
    appStore.selectedAccountIds.filter((id) => {
      const acc = appStore.accounts.find((a) => a.account_id === id);
      return Boolean(acc && isAccountOperational(acc));
    }),
  );

  const vaultStats = $derived.by(() => {
    let live = 0;
    let warn = 0;
    let crit = 0;
    for (const acc of appStore.accounts) {
      const rim = computeAccountStatusRim(acc);
      if (rim === 'crimson') crit += 1;
      else if (rim === 'amber') warn += 1;
      else if (isAccountOperational(acc)) live += 1;
    }
    return { live, warn, crit, total: appStore.accounts.length };
  });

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
      if (inspectedAccountId && ids.includes(inspectedAccountId)) inspectedAccountId = null;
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

  async function buildTargetFromDockInput(fallbackPlaceId?: number | null): Promise<Record<string, unknown> | null> {
    const primary = dockTargetInput.trim();
    const extra = dockJobInput.trim();
    const rawUrl = /^https?:\/\//i.test(primary) ? primary : /^https?:\/\//i.test(extra) ? extra : '';
    if (rawUrl) {
      const res = await samApi.serversResolveJoinLink(rawUrl, selectedOperationalIds[0]);
      if (!res.ok || !res.data) {
        appStore.pushToast('error', res.error?.message ?? 'Could not resolve VIP or Invite link.');
        return null;
      }
      const d = res.data;
      if (d.kind === 'experience_invite' && d.place_id && d.instance_id) {
        return { mode: 'job', place_id: d.place_id, job_id: d.instance_id, is_teleport: false };
      }
      if (d.place_id && (d.private_server_link_code || d.access_code)) {
        return {
          mode: 'private_server',
          place_id: d.place_id,
          access_code: d.access_code,
          link_code: d.private_server_link_code,
        };
      }
      if (d.share_code) {
        return {
          mode: 'share_link_fallback',
          share_code: d.share_code,
          share_type: d.share_type ?? 'Server',
        };
      }
      if (d.place_id) {
        return { mode: 'place', place_id: d.place_id, is_teleport: false };
      }
      return null;
    }

    const numericPlace = Number(primary) || fallbackPlaceId || 0;
    if (!numericPlace) return null;
    if (extra) {
      return { mode: 'job', place_id: numericPlace, job_id: extra, is_teleport: false };
    }
    return { mode: 'place', place_id: numericPlace, is_teleport: false };
  }

  async function launchSelected() {
    const ids = selectedOperationalIds;
    if (appStore.selectedAccountIds.length === 0) {
      appStore.pushToast('warn', 'Select at least one authenticated account to launch.');
      return;
    }
    if (ids.length === 0) {
      appStore.pushToast('error', 'Join Game requires at least one live authenticated account.');
      return;
    }
    launching = true;
    try {
      const hasSharedInput = Boolean(dockTargetInput.trim() || dockJobInput.trim());
      const sharedTarget = hasSharedInput ? await buildTargetFromDockInput(null) : null;
      if (hasSharedInput && !sharedTarget) {
        return;
      }

      const items: Array<{ account_id: string; target: Record<string, unknown> }> = [];
      for (const id of ids) {
        if (sharedTarget) {
          items.push({ account_id: id, target: sharedTarget });
        } else {
          const acc = appStore.accounts.find((a) => a.account_id === id);
          if (acc?.saved_place_id) {
            const target = acc.saved_job_id
              ? { mode: 'job', place_id: acc.saved_place_id, job_id: acc.saved_job_id, is_teleport: false }
              : { mode: 'place', place_id: acc.saved_place_id, is_teleport: false };
            items.push({ account_id: id, target });
          }
        }
      }

      if (items.length === 0) {
        appStore.pushToast('warn', 'Paste a VIP / Invite link, enter a Place ID, or set a Saved Place ID.');
        return;
      }

      await appStore.launchAccountsBatch(items);
    } finally {
      launching = false;
    }
  }

  async function launchSavedPlace(acc: AccountViewDto) {
    if (!acc.saved_place_id) return;
    const target = acc.saved_job_id
      ? { mode: 'job', place_id: acc.saved_place_id, job_id: acc.saved_job_id, is_teleport: false }
      : { mode: 'place', place_id: acc.saved_place_id, is_teleport: false };
    await appStore.launchGameUniversal(target, acc.account_id);
  }

  function runQuickBatch(kind: 'live' | 'robux', explicitIds?: string[]) {
    const toolId = kind === 'live' ? 'check_live' : 'check_robux';
    const meta = appStore.toolsCatalog.find((t) => t.id === toolId);
    if (!meta) return;
    if (kind === 'live') {
      const targetIds =
        explicitIds ??
        (appStore.selectedAccountIds.length > 0
          ? [...appStore.selectedAccountIds]
          : appStore.filteredAccounts.map((a) => a.account_id));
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

<div class="vault-layout">
  <div class="deck">
    <header class="hero-row">
      <div class="hero-copy">
        <h1 class="greeting">{greetingText}</h1>
        <div class="stats-row">
          <span class="stat-pill live"><strong>{vaultStats.live}</strong> Live</span>
          {#if vaultStats.warn > 0}
            <span class="stat-pill amber"><strong>{vaultStats.warn}</strong> Attention</span>
          {/if}
          {#if vaultStats.crit > 0}
            <span class="stat-pill crimson"><strong>{vaultStats.crit}</strong> Critical</span>
          {/if}
          <span class="stat-pill muted">{vaultStats.total} Total</span>
        </div>
      </div>

      <div class="hero-actions">
        <div class="view-seg" role="group" aria-label="Account Layout">
          <button type="button" class:active={viewMode === 'grid'} onclick={() => (viewMode = 'grid')}>Grid</button>
          <button type="button" class:active={viewMode === 'compact'} onclick={() => (viewMode = 'compact')}>Compact</button>
        </div>
        <button type="button" class="btn-cta" onclick={() => (appStore.activeTab = 'signin')}>
          + {EN.accounts.addOrImport}
        </button>
      </div>
    </header>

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
        {#each appStore.groupList as grp (grp.raw)}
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
          placeholder="Search username, alias, group, or note…"
        />
        <button type="button" class="btn-glass" onclick={() => appStore.selectAllFiltered()}>
          {appStore.selectedAccountIds.length === appStore.filteredAccounts.length && appStore.filteredAccounts.length > 0
            ? 'Clear Selection'
            : 'Select All'}
        </button>
        {#if selectedOperationalIds.length >= 2}
          <button
            type="button"
            class="btn-glass accent"
            onclick={() => void appStore.openMultiBrowser(selectedOperationalIds)}
          >
            Multi-Browser ({selectedOperationalIds.length})
          </button>
        {/if}
        <button type="button" class="btn-glass" onclick={() => runQuickBatch('live')}>
          {EN.accounts.checkLive}
        </button>
        <button type="button" class="btn-glass" onclick={() => runQuickBatch('robux')}>
          {EN.accounts.checkRobux}
        </button>
      </div>
    </div>

    {#if editingAccount}
      <div class="editor-bar glass-surface">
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
          <label class="no-ref"><input type="checkbox" bind:checked={editNoRefresh} /> Skip 20d refresh</label>
          <button type="button" class="btn-cta" onclick={saveEditor}>Save</button>
        </div>
      </div>
    {/if}

    <div class="cards-area">
      {#if appStore.filteredAccounts.length === 0}
        <div class="empty-state glass-surface">
          <h2>{EN.accounts.emptyTitle}</h2>
          <p>{EN.accounts.emptyBody}</p>
          <button type="button" class="btn-cta" onclick={() => (appStore.activeTab = 'signin')}>
            Open Sign In &amp; Import
          </button>
        </div>
      {:else}
        <div class="account-grid" class:compact-list={viewMode === 'compact'}>
          {#each appStore.filteredAccounts as acc (acc.account_id)}
            {@const selected = appStore.selectedAccountIds.includes(acc.account_id)}
            {@const ready = isAccountOperational(acc)}
            {@const rim = computeAccountStatusRim(acc)}
            {@const secBadge = ready ? sessionBindingBadge(acc) : null}
            {@const avatarUri = acc.user_id ? appStore.accountAvatars[String(acc.user_id)] ?? null : null}
            <article
              class="acc-card glass-card"
              class:rim-amber={rim === 'amber'}
              class:rim-crimson={rim === 'crimson'}
              class:is-selected={selected}
              class:is-inspected={inspectedAccountId === acc.account_id}
              oncontextmenu={(e) => openContextMenu(e, acc)}
            >
              <div class="acc-head">
                <div class="head-left">
                  <input
                    class="pick-box"
                    type="checkbox"
                    checked={selected}
                    aria-label="Select @{acc.username}"
                    onchange={() => appStore.toggleAccountSelection(acc.account_id)}
                  />
                  <button
                    type="button"
                    class="identity-btn"
                    onclick={() =>
                      (inspectedAccountId = inspectedAccountId === acc.account_id ? null : acc.account_id)}
                  >
                    <AccountAvatar
                      username={acc.username}
                      displayName={acc.display_name}
                      {avatarUri}
                      {rim}
                      isLive={ready}
                      size={viewMode === 'compact' ? 34 : 42}
                    />
                    <span class="name-col">
                      <strong class="uname">@{acc.username || 'unnamed'}</strong>
                      {#if acc.alias}
                        <small class="alias-sub">{acc.alias}</small>
                      {/if}
                    </span>
                  </button>
                </div>
                <span class="status-pill {rim}" class:valid={ready && rim === 'neutral'}>
                  {acc.status.replaceAll('_', ' ')}
                </span>
              </div>

              <div class="acc-meta">
                <span class="meta-tag">{acc.display_group || 'Default'}</span>
                <span class="meta-tag">{formatLoginSource(acc.login_source)}</span>
                <span class="meta-tag">R$ {acc.robux_balance !== null ? acc.robux_balance.toLocaleString() : '—'}</span>
                {#if acc.has_totp}<span class="meta-tag accent">2FA</span>{/if}
                {#if secBadge}
                  <span
                    class="meta-tag"
                    class:hba-bound={secBadge.tone === 'ok'}
                    class:raw-cookie={secBadge.tone === 'warn'}
                  >
                    {secBadge.label}{secBadge.tone === 'warn' && acc.session_ip_country ? ` · ${acc.session_ip_country}` : ''}
                  </span>
                {/if}
                {#if acc.saved_place_id}<span class="meta-tag">Place {acc.saved_place_id}</span>{/if}
              </div>

              {#if acc.description && viewMode === 'grid'}
                <p class="acc-note">{acc.description}</p>
              {/if}

              <div class="acc-actions">
                <button
                  type="button"
                  class="mini-btn"
                  class:browser-rescue={!ready}
                  onclick={() => openIsolatedBrowser(acc, false)}
                >
                  {ready ? EN.accounts.openBrowser : EN.accounts.verifyAccount}
                </button>
                {#if ready && !acc.has_hba_key}
                  <button
                    type="button"
                    class="mini-btn hba-rebind"
                    onclick={() => openIsolatedBrowser(acc, true)}
                  >
                    Re-bind HBA
                  </button>
                {/if}
                <button
                  type="button"
                  class="mini-btn"
                  onclick={() => appStore.copyPasswordWithGuard(acc.account_id)}
                >
                  {EN.accounts.copyPassword}
                </button>
                <button
                  type="button"
                  class="mini-btn"
                  onclick={() => appStore.copyCredentialsWithGuard(acc.account_id)}
                >
                  {EN.accounts.copyCredentials}
                </button>
                <button type="button" class="mini-btn" onclick={() => openEditor(acc)}>Edit</button>
                <button
                  type="button"
                  class="mini-btn"
                  title="More tools & actions (or right-click)"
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

    <!-- Flex-Centered Floating Dynamic Dock (Zero translateX(-50%) drift!) -->
    <div class="dock-anchor">
      <div class="floating-dock glass-dock">
        {#if appStore.batchLaunching}
          {@const prog = appStore.batchLaunchProgress}
          <span class="sel-pill">
            {prog ? `${prog.index}/${prog.total}` : 'Batch'}
          </span>
          <span class="dock-progress-text">
            {#if prog?.stage === 'waiting'}
              Launched @{prog.username} · next in {Math.round(prog.delay_ms / 1000)}s…
            {:else if prog}
              Launching @{prog.username}…
            {:else}
              Preparing sequential launch queue…
            {/if}
          </span>
          <button
            type="button"
            class="dock-danger"
            onclick={() => void appStore.cancelActiveBatchLaunch()}
          >
            Cancel
          </button>
        {:else if appStore.selectedAccountIds.length > 0}
          <span class="sel-pill">{appStore.selectedAccountIds.length} Selected</span>
          <input
            class="dock-in wide"
            type="text"
            bind:value={dockTargetInput}
            placeholder="Paste VIP / Invite Link or Place ID…"
          />
          {#if !/^https?:\/\//i.test(dockTargetInput.trim())}
            <input
              class="dock-in job"
              type="text"
              bind:value={dockJobInput}
              placeholder="Job ID (opt)"
            />
          {/if}
          <button
            type="button"
            class="btn-cta"
            disabled={launching || selectedOperationalIds.length === 0}
            onclick={launchSelected}
          >
            {launching ? 'Joining…' : EN.accounts.joinGame}
          </button>
          <button
            type="button"
            class="dock-ghost"
            onclick={() => appStore.copyBatchWithGuard('copy_credentials', appStore.selectedAccountIds)}
          >
            User:Pass
          </button>
          <button
            type="button"
            class="dock-ghost"
            onclick={() => appStore.copyBatchWithGuard('copy_full_credentials', appStore.selectedAccountIds)}
          >
            Full
          </button>
          <button
            type="button"
            class="dock-danger"
            onclick={() => deleteAccountIds([...appStore.selectedAccountIds])}
          >
            Delete
          </button>
          <button type="button" class="dock-ghost" onclick={() => (appStore.selectedAccountIds = [])}>✕</button>
        {:else}
          <span class="dock-tag">Quick Launch</span>
          <input
            class="dock-in wide"
            type="text"
            bind:value={dockTargetInput}
            placeholder="Paste VIP / Invite Link or Place ID…"
          />
          <button type="button" class="dock-ghost" onclick={() => (appStore.activeTab = 'servers')}>
            Top 20 Playing
          </button>
          <button type="button" class="dock-ghost" onclick={tileRunningWindows}>
            {EN.accounts.tileWindows}
          </button>
        {/if}
      </div>
    </div>
  </div>

  <AccountInspectorDrawer
    account={inspectedAccount}
    onClose={() => (inspectedAccountId = null)}
    onEdit={(acc) => openEditor(acc)}
    onLaunchSaved={(acc) => void launchSavedPlace(acc)}
    onCheckLive={(acc) => runQuickBatch('live', [acc.account_id])}
    onDelete={(acc) => void deleteAccountIds([acc.account_id])}
  />
</div>

<DesktopAccountContextMenu
  open={ctxOpen}
  x={ctxX}
  y={ctxY}
  targetAccount={ctxAccount}
  selectedIds={appStore.selectedAccountIds}
  onClose={() => (ctxOpen = false)}
  onInspect={(acc) => (inspectedAccountId = acc.account_id)}
  onEdit={(acc) => openEditor(acc)}
  onQuickJoin={() => (appStore.activeTab = 'servers')}
  onAssignProxy={() => (appStore.activeTab = 'proxies')}
  onDelete={(ids) => void deleteAccountIds(ids)}
/>

<style>
  .vault-layout {
    height: 100%;
    width: 100%;
    display: flex;
    overflow: hidden;
    position: relative;
  }

  .deck {
    flex: 1 1 0;
    min-width: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 20px 24px 0;
    position: relative;
    overflow: hidden;
  }

  .hero-row {
    display: flex;
    align-items: flex-end;
    justify-content: space-between;
    gap: 14px;
    flex-wrap: wrap;
    flex-shrink: 0;
  }

  .hero-copy {
    display: flex;
    flex-direction: column;
    gap: 7px;
  }

  .greeting {
    margin: 0;
    font-family: var(--font-display);
    font-size: 25px;
    font-weight: 700;
    letter-spacing: -0.03em;
    color: var(--ink-1);
    line-height: 1.15;
  }

  .stats-row {
    display: flex;
    align-items: center;
    gap: 7px;
    flex-wrap: wrap;
  }

  .stat-pill {
    font-size: 11.5px;
    padding: 3px 10px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-2);
  }
  .stat-pill.live { border-color: var(--live-rim); background: var(--live-soft); color: var(--live); }
  .stat-pill.amber { border-color: var(--amber-rim-mid); background: var(--amber-soft); color: var(--amber); }
  .stat-pill.crimson { border-color: var(--crimson-rim-mid); background: var(--crimson-soft); color: var(--crimson); }

  .hero-actions {
    display: flex;
    align-items: center;
    gap: 10px;
  }

  .view-seg {
    display: inline-flex;
    padding: 3px;
    border-radius: 11px;
    background: var(--well);
    border: 1px solid var(--rim);
  }
  .view-seg button {
    height: 30px;
    padding: 0 12px;
    border-radius: 8px;
    border: none;
    background: transparent;
    color: var(--ink-2);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .view-seg button.active {
    background: var(--surface-hover);
    color: var(--ink-1);
    box-shadow: var(--spec);
  }

  .toolbar { display: flex; flex-direction: column; gap: 9px; flex-shrink: 0; }
  .group-chips, .action-bar { display: flex; flex-wrap: wrap; align-items: center; gap: 7px; }

  .chip-btn {
    height: 30px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-2);
    font-size: 12px;
    font-weight: 560;
    cursor: pointer;
    transition: all 140ms ease;
  }
  .chip-btn.active {
    background: var(--accent-soft);
    border-color: var(--accent-rim);
    color: var(--ink-1);
  }

  .filter-input, .dock-input {
    height: 36px;
    background: var(--well);
    border: 1px solid var(--rim);
    border-radius: 11px;
    color: var(--ink-1);
    padding: 0 13px;
    font-size: 13px;
    outline: none;
  }
  .filter-input:focus, .dock-input:focus { border-color: var(--accent-rim); }
  .filter-input { flex: 1; min-width: 220px; }

  .btn-glass {
    height: 36px;
    padding: 0 13px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 560;
    cursor: pointer;
    white-space: nowrap;
  }
  .btn-glass:hover { background: var(--surface-hover); border-color: var(--rim-hover); }
  .btn-glass.accent { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--accent); }

  .editor-bar {
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    flex-shrink: 0;
  }
  .editor-head { display: flex; justify-content: space-between; align-items: center; font-size: 13px; }
  .editor-fields { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .dock-input.wide { flex: 1; min-width: 180px; }
  .no-ref { display: flex; align-items: center; gap: 6px; font-size: 12px; color: var(--ink-2); }

  .cards-area {
    flex: 1 1 0;
    min-height: 0;
    overflow-y: auto;
    padding-bottom: 96px;
    padding-right: 4px;
  }

  .empty-state {
    max-width: 460px;
    margin: 48px auto;
    padding: 32px 26px;
    text-align: center;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
  }
  .empty-state h2 { margin: 0; font-size: 18px; }
  .empty-state p { margin: 0 0 6px; font-size: 13px; color: var(--ink-2); line-height: 1.5; }

  .account-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(min(100%, 290px), 1fr));
    gap: 13px;
  }
  .account-grid.compact-list {
    grid-template-columns: 1fr;
    gap: 8px;
  }

  .acc-card {
    padding: 14px 15px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    content-visibility: auto;
    contain-intrinsic-size: auto 168px;
  }
  .acc-card.is-inspected {
    border-color: var(--accent-rim);
  }

  .acc-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .head-left {
    display: flex;
    align-items: center;
    gap: 9px;
    min-width: 0;
    flex: 1;
  }

  .pick-box {
    width: 16px;
    height: 16px;
    accent-color: var(--accent);
    cursor: pointer;
    flex-shrink: 0;
  }

  .identity-btn {
    border: none;
    background: transparent;
    padding: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
    flex: 1;
    text-align: left;
    cursor: pointer;
    color: inherit;
  }

  .name-col {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .uname {
    font-size: 14px;
    font-weight: 650;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .alias-sub {
    font-size: 11.5px;
    color: var(--ink-3);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .status-pill {
    font-size: 10.5px;
    font-weight: 650;
    text-transform: capitalize;
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--well);
    color: var(--ink-2);
    white-space: nowrap;
    flex-shrink: 0;
  }
  .status-pill.valid { background: var(--live-soft); color: var(--live); border: 1px solid var(--live-rim); }
  .status-pill.amber { background: var(--amber-soft); color: var(--amber); border: 1px solid var(--amber-rim-mid); }
  .status-pill.crimson { background: var(--crimson-soft); color: var(--crimson); border: 1px solid var(--crimson-rim-mid); }

  .acc-meta { display: flex; flex-wrap: wrap; gap: 6px; }
  .meta-tag {
    font-size: 11px;
    padding: 2px 8px;
    border-radius: 7px;
    background: var(--well);
    border: 1px solid var(--rim);
    color: var(--ink-2);
  }
  .meta-tag.accent { color: var(--purple); background: var(--purple-soft); border-color: transparent; }
  .meta-tag.hba-bound { color: var(--live); background: var(--live-soft); border-color: var(--live-rim); font-weight: 600; }
  .meta-tag.raw-cookie { color: var(--amber); background: var(--amber-soft); border-color: var(--amber-rim-mid); font-weight: 600; }

  .acc-note { margin: 0; font-size: 12px; color: var(--ink-3); line-height: 1.4; }
  .acc-actions { display: flex; flex-wrap: wrap; gap: 6px; }

  .mini-btn {
    height: 29px;
    padding: 0 10px;
    border-radius: 9px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 11.5px;
    font-weight: 560;
    cursor: pointer;
    transition: background 130ms ease, border-color 130ms ease;
  }
  .mini-btn:hover { background: var(--surface-hover); border-color: var(--rim-hover); }
  .mini-btn.browser-rescue { border-color: var(--amber-rim-mid); background: var(--amber-soft); color: var(--amber); font-weight: 650; }
  .mini-btn.hba-rebind { border-color: var(--accent-rim); background: var(--accent-soft); color: var(--accent); font-weight: 600; }

  /* Floating Dynamic Dock inside flex .dock-anchor — single sleek row on Desktop >= 960px */
  .floating-dock {
    width: max-content;
    max-width: min(920px, calc(100vw - 32px));
    padding: 8px 10px;
    border-radius: 18px;
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: nowrap;
  }

  @media (max-width: 959px) {
    .floating-dock {
      width: auto;
      flex-wrap: wrap;
      justify-content: center;
    }
  }

  .dock-tag,
  .sel-pill {
    font-size: 11.5px;
    font-weight: 700;
    padding: 4px 10px;
    border-radius: 999px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-rim);
    color: var(--accent);
    white-space: nowrap;
  }

  .dock-progress-text {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 360px;
  }

  .dock-in {
    height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 12.5px;
    outline: none;
  }
  .dock-in.wide { flex: 1 1 260px; min-width: 200px; max-width: 420px; }
  .dock-in.job { width: 118px; flex-shrink: 0; }

  .dock-ghost,
  .dock-danger {
    height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
    white-space: nowrap;
  }
  .dock-ghost:hover { background: var(--surface-hover); border-color: var(--rim-hover); }
  .dock-danger { border-color: var(--crimson-rim-mid); background: var(--crimson-soft); color: var(--crimson); }
</style>
