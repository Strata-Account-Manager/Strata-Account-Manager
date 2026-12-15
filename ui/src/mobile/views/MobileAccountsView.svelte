<!--
  Purpose-built Mobile Accounts Deck with adaptive 1/2-column grid, live-account lockout,
  inline metadata editor, and Android Multi-Instance Package / iOS deep-link launcher.
  @version 1.0.6
  Changelog:
  - 1.0.6 (2026-12-15): Format all 6 Roblox login methods cleanly, separate HBA/Standard/Raw Cookie badges, rename unauthenticated browser button to Verify Account, add 2FA & Saved Place ID parity, add Open Multi-Browser (2+) button, and wire mobile Bottom Action Sheet AccountContextMenu.
  - 1.0.5 (2026-12-15): Display HBA Bound vs Raw Cookie badges, add 1-tap Re-bind HBA button, and add Exclude from Auto Refresh toggle in mobile Edit Account drawer.
  - 1.0.4 (2026-12-15): Add optional Update Password and Update TOTP Secret inputs in the mobile Edit Account drawer.
  - 1.0.3 (2026-12-15): Unlock per-card Copy Pass & User:Pass on expired UserPass accounts, require confirmation before Delete Selected, and add content-visibility: auto on account cards for smooth mobile scrolling.
  - 1.0.2 (2026-12-14): Add unlocked Open Browser button (native iOS/Android WebView auto-capture + RAM cleanup), unlock multi-account Check Live across all account states, and add batch User:Pass / Full Credentials copy buttons.
  - 1.0.1 (2026-12-14): Use `cookie_aging_stage` from `AccountViewDto` for account status dot coloring.
  - 1.0.0 (2026-12-14): Initial MobileAccountsView optimized for iPhone, Android phones, and Tablets.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import AccountContextMenu from '../../lib/components/AccountContextMenu.svelte';
  import { samApi, type AccountViewDto, type AndroidPackageSlotDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { isAccountOperational } from '../../lib/utils/clipboard';
  import { formatLoginSource, sessionBindingBadge } from '../../lib/utils/login-source-labels';
  import { deviceProfile } from '../device-profile.svelte';

  let placeIdInput = $state('');
  let jobIdInput = $state('');
  let androidSlots = $state<AndroidPackageSlotDto[]>([]);
  let selectedPackage = $state('com.roblox.client');
  let editing = $state<AccountViewDto | null>(null);
  let editAlias = $state('');
  let editGroup = $state('');
  let editDesc = $state('');
  let editSavedPlace = $state('');
  let editNoRefresh = $state(false);
  let editPassword = $state('');
  let editTotpSecret = $state('');
  let sheetOpen = $state(false);
  let sheetAccount = $state<AccountViewDto | null>(null);

  const operationalSelectedIds = $derived(
    appStore.selectedAccountIds.filter((id) => {
      const a = appStore.accounts.find((x) => x.account_id === id);
      return a ? isAccountOperational(a) : false;
    }),
  );

  onMount(async () => {
    if (deviceProfile.osPlatform === 'android') {
      const res = await samApi.mobileListAndroidSlots();
      if (res.ok && res.data && res.data.length > 0) {
        androidSlots = res.data;
        selectedPackage = res.data[0].package_name;
      }
    }
  });

  function startEdit(acc: AccountViewDto) {
    editing = acc;
    editAlias = acc.alias;
    editGroup = acc.group;
    editDesc = acc.description;
    editSavedPlace = acc.saved_place_id ? String(acc.saved_place_id) : '';
    editNoRefresh = acc.no_cookie_refresh;
    editPassword = '';
    editTotpSecret = '';
  }

  async function saveEdit() {
    if (!editing) return;
    const res = await samApi.vaultUpdateAccountMeta({
      account_id: editing.account_id,
      alias: editAlias,
      group: editGroup,
      description: editDesc,
      saved_place_id: Number(editSavedPlace.trim()) || 0,
      no_cookie_refresh: editNoRefresh,
      password: editPassword ? editPassword : undefined,
      totp_secret: editTotpSecret.trim() ? editTotpSecret.trim() : undefined,
    });
    if (res.ok) {
      editing = null;
      editPassword = '';
      editTotpSecret = '';
      await appStore.refreshAccounts();
      appStore.pushToast('success', 'Account updated.');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed updating account.');
    }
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
      appStore.pushToast('info', `Deleted ${res.data ?? 0} account(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Delete failed.');
    }
  }

  async function deleteSelected() {
    await deleteAccountIds([...appStore.selectedAccountIds]);
  }

  function runTool(toolId: string) {
    if (toolId === 'check_live') {
      const targetIds =
        appStore.selectedAccountIds.length > 0
          ? [...appStore.selectedAccountIds]
          : appStore.filteredAccounts.map((a) => a.account_id);
      if (targetIds.length === 0) {
        appStore.pushToast('warn', 'No accounts available to check.');
        return;
      }
      appStore.selectedAccountIds = targetIds;
      const tool = appStore.toolsCatalog.find((t) => t.id === toolId);
      if (tool) appStore.openToolModal(tool, true);
      return;
    }
    if (operationalSelectedIds.length === 0) {
      appStore.pushToast('warn', 'Select at least one live authenticated account first.');
      return;
    }
    const tool = appStore.toolsCatalog.find((t) => t.id === toolId);
    if (tool) appStore.openToolModal(tool, true);
  }

  async function launchMobileGame() {
    if (operationalSelectedIds.length === 0) {
      appStore.pushToast('warn', 'Select a live authenticated account before launching.');
      return;
    }
    const pid = Number(placeIdInput.trim());
    if (!Number.isFinite(pid) || pid <= 0) {
      appStore.pushToast('warn', 'Enter a valid numeric Place ID.');
      return;
    }
    const pkg = deviceProfile.osPlatform === 'android' ? selectedPackage : undefined;
    const res = await samApi.mobileBuildLaunchUri(pid, jobIdInput.trim() || undefined, pkg);
    if (res.ok && res.data) {
      window.location.href = res.data;
      appStore.pushToast('info', pkg ? `Launching via ${pkg}…` : 'Opening Roblox deep-link…');
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed building mobile launch URI.');
    }
  }

  function dotColor(acc: AccountViewDto): 'dot-green' | 'dot-amber' | 'dot-red' {
    if (!isAccountOperational(acc)) return 'dot-red';
    const stage = typeof acc.cookie_aging_stage === 'string'
      ? acc.cookie_aging_stage
      : JSON.stringify(acc.cookie_aging_stage);
    return stage.toLowerCase().includes('warn') || stage.toLowerCase().includes('aging')
      ? 'dot-amber'
      : 'dot-green';
  }
</script>

<section class="mob-accounts" class:two-col={deviceProfile.cardColumns === 2}>
  <div class="search-wrap">
    <input
      class="search"
      type="search"
      bind:value={appStore.searchQuery}
      placeholder="Search username, alias, or note…"
    />
  </div>

  <div class="group-strip">
    <button
      type="button"
      class="chip"
      class:active={appStore.selectedGroup === '__ALL__'}
      onclick={() => (appStore.selectedGroup = '__ALL__')}
    >
      All ({appStore.accounts.length})
    </button>
    {#each appStore.groupList as grp}
      <button
        type="button"
        class="chip"
        class:active={appStore.selectedGroup === grp.raw}
        onclick={() => (appStore.selectedGroup = grp.raw)}
      >
        {grp.display} ({grp.count})
      </button>
    {/each}
  </div>

  <div class="action-grid">
    <button type="button" class="act primary" onclick={() => (appStore.activeTab = 'signin')}>+ Sign In</button>
    <button type="button" class="act" onclick={() => appStore.selectAllFiltered()}>
      {appStore.selectedAccountIds.length === appStore.filteredAccounts.length && appStore.filteredAccounts.length > 0
        ? 'Clear'
        : 'Select All'}
    </button>
    <button type="button" class="act" disabled={appStore.filteredAccounts.length === 0} onclick={() => runTool('check_live')}>
      Check Live ({appStore.selectedAccountIds.length || appStore.filteredAccounts.length})
    </button>
    <button type="button" class="act" disabled={operationalSelectedIds.length === 0} onclick={() => runTool('check_robux')}>
      Check R$
    </button>
    {#if appStore.selectedAccountIds.length > 0}
      {#if operationalSelectedIds.length >= 2}
        <button type="button" class="act span-2" onclick={() => void appStore.openMultiBrowser(operationalSelectedIds)}>
          Open Multi-Browser ({operationalSelectedIds.length})
        </button>
      {/if}
      <button type="button" class="act" onclick={() => appStore.copyBatchWithGuard('copy_credentials', appStore.selectedAccountIds)}>
        Copy User:Pass ({appStore.selectedAccountIds.length})
      </button>
      <button type="button" class="act" onclick={() => appStore.copyBatchWithGuard('copy_full_credentials', appStore.selectedAccountIds)}>
        Copy Full ({appStore.selectedAccountIds.length})
      </button>
      <button type="button" class="act danger span-2" onclick={deleteSelected}>
        Delete Selected ({appStore.selectedAccountIds.length})
      </button>
    {/if}
  </div>

  {#if editing}
    <div class="edit-card">
      <div class="edit-head">
        <strong>Edit @{editing.username}</strong>
        <button type="button" class="mini" onclick={() => (editing = null)}>Close</button>
      </div>
      <input class="field-in" type="text" bind:value={editAlias} placeholder="Alias (optional)" />
      <input class="field-in" type="text" bind:value={editGroup} placeholder="Group" />
      <input class="field-in" type="text" inputmode="numeric" bind:value={editSavedPlace} placeholder="Saved Place ID (optional)" />
      <input class="field-in" type="text" bind:value={editDesc} placeholder="Note" />
      <input
        class="field-in"
        type="password"
        bind:value={editPassword}
        data-no-persist="true"
        placeholder="Update Password (optional — blank keeps current)"
      />
      <input
        class="field-in"
        type="password"
        bind:value={editTotpSecret}
        data-no-persist="true"
        placeholder="Update 2FA TOTP Secret (optional — blank keeps current)"
      />
      <label class="no-ref-row">
        <input type="checkbox" bind:checked={editNoRefresh} />
        <span>Exclude from &gt;20d Auto Cookie Refresh</span>
      </label>
      <button type="button" class="act primary" onclick={saveEdit}>Save Changes</button>
    </div>
  {/if}

  {#if appStore.filteredAccounts.length === 0}
    <div class="empty">
      <h3>No Accounts Yet</h3>
      <p>Tap <strong>Sign In</strong> to log in or pair with your PC via <strong>Sync</strong>.</p>
      <div class="empty-btns">
        <button type="button" class="act primary" onclick={() => (appStore.activeTab = 'signin')}>Sign In</button>
        <button type="button" class="act" onclick={() => (appStore.activeTab = 'remote')}>Sync From PC</button>
      </div>
    </div>
  {:else}
    <div class="cards">
      {#each appStore.filteredAccounts as acc (acc.account_id)}
        {@const live = isAccountOperational(acc)}
        {@const secBadge = live ? sessionBindingBadge(acc) : null}
        <article
          class="acc-card"
          class:selected={appStore.selectedAccountIds.includes(acc.account_id)}
          class:locked={!live}
        >
          <div class="acc-top">
            <label class="acc-pick">
              <input
                type="checkbox"
                checked={appStore.selectedAccountIds.includes(acc.account_id)}
                onchange={() => appStore.toggleAccountSelection(acc.account_id)}
              />
              <span class="dot {dotColor(acc)}"></span>
              <span class="uname">@{acc.username}</span>
            </label>
            <span class="st" class:ok={live}>{acc.status}</span>
          </div>

          <div class="tags">
            <span>{acc.display_group}</span>
            <span>{formatLoginSource(acc.login_source)}</span>
            <span>R$ {acc.robux_balance ?? '—'}</span>
            {#if acc.has_totp}<span class="totp-tag">2FA</span>{/if}
            {#if secBadge}
              <span class:hba-tag={secBadge.tone === 'ok'} class:raw-tag={secBadge.tone === 'warn'}>
                {secBadge.label}{secBadge.tone === 'warn' && acc.session_ip_country ? ` · ${acc.session_ip_country}` : ''}
              </span>
            {/if}
            {#if acc.saved_place_id}<span>Place {acc.saved_place_id}</span>{/if}
            {#if !live}
              <span class="lock-tag">Needs Verification</span>
            {/if}
          </div>

          {#if acc.description}
            <p class="note">{acc.description}</p>
          {/if}

          <div class="card-btns">
            <button
              type="button"
              class="mini"
              class:browser-rescue={!live}
              onclick={() => appStore.openAccountBrowser(acc.account_id, acc.username || acc.account_id.slice(0, 8))}
            >
              {live ? 'Open Browser' : 'Verify Account'}
            </button>
            {#if live && !acc.has_hba_key}
              <button
                type="button"
                class="mini hba-rebind"
                onclick={() => appStore.openAccountBrowser(acc.account_id, acc.username || acc.account_id.slice(0, 8), undefined, undefined, undefined, true)}
              >
                Re-bind HBA
              </button>
            {/if}
            <button type="button" class="mini" onclick={() => appStore.copyPasswordWithGuard(acc.account_id)}>
              Copy Pass
            </button>
            <button type="button" class="mini" onclick={() => appStore.copyCredentialsWithGuard(acc.account_id)}>
              User:Pass
            </button>
            <button type="button" class="mini" onclick={() => startEdit(acc)}>Edit</button>
            <button
              type="button"
              class="mini"
              aria-label={`More actions for ${acc.username}`}
              onclick={() => {
                sheetAccount = acc;
                sheetOpen = true;
              }}
            >
              ⋯
            </button>
          </div>
        </article>
      {/each}
    </div>
  {/if}

  <div class="launch-card">
    <div class="launch-head">
      <strong>Mobile Quick Join</strong>
      <span class="hint">
        {deviceProfile.osPlatform === 'android' ? 'Android Multi-Package Intent' : 'iOS Deep-Link'}
      </span>
    </div>
    <input class="field-in" type="text" inputmode="numeric" bind:value={placeIdInput} placeholder="Place ID (e.g. 2753915549)" />
    <input class="field-in" type="text" bind:value={jobIdInput} placeholder="Optional Job ID" />
    {#if deviceProfile.osPlatform === 'android' && androidSlots.length > 0}
      <select class="field-in" bind:value={selectedPackage} aria-label="Android Roblox package slot">
        {#each androidSlots as slot (slot.slot_id)}
          <option value={slot.package_name}>{slot.label} ({slot.package_name})</option>
        {/each}
      </select>
    {/if}
    <button
      type="button"
      class="act primary full"
      disabled={operationalSelectedIds.length === 0}
      onclick={launchMobileGame}
    >
      Launch Roblox
    </button>
  </div>
</section>

<AccountContextMenu
  open={sheetOpen}
  x={0}
  y={0}
  isMobileSheet={true}
  targetAccount={sheetAccount}
  selectedIds={appStore.selectedAccountIds}
  onClose={() => (sheetOpen = false)}
  onEdit={(acc) => startEdit(acc)}
  onDelete={(ids) => void deleteAccountIds(ids)}
/>

<style>
  .mob-accounts {
    padding: 12px 12px 24px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .search {
    width: 100%;
    height: 42px;
    padding: 0 14px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-surface);
    color: var(--sam-ink);
    outline: none;
  }

  .group-strip {
    display: flex;
    gap: 6px;
    overflow-x: auto;
    -webkit-overflow-scrolling: touch;
    scrollbar-width: none;
    padding-bottom: 2px;
  }
  .group-strip::-webkit-scrollbar { display: none; }

  .chip {
    height: 32px;
    padding: 0 12px;
    border-radius: 999px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.04);
    color: var(--sam-muted);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
  }
  .chip.active { background: rgba(127, 178, 255, 0.18); border-color: rgba(127, 178, 255, 0.45); color: var(--sam-ink); }

  .action-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .span-2 { grid-column: 1 / -1; }

  .act {
    height: 40px;
    padding: 0 12px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.05);
    color: var(--sam-ink);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .act.primary { background: var(--sam-blue); color: #050608; border: none; }
  .act.danger { background: rgba(255, 69, 58, 0.16); border-color: rgba(255, 69, 58, 0.42); color: var(--sam-red); }
  .act.full { width: 100%; height: 44px; }
  .act:disabled { opacity: 0.42; }

  .cards {
    display: grid;
    grid-template-columns: 1fr;
    gap: 10px;
  }
  .mob-accounts.two-col .cards {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .acc-card, .edit-card, .launch-card, .empty {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border);
    border-radius: 16px;
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .acc-card.selected { border-color: var(--sam-blue); background: rgba(127, 178, 255, 0.07); }
  .acc-card.locked { border-color: rgba(255, 69, 58, 0.35); }

  .acc-top, .edit-head, .launch-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .acc-pick { display: flex; align-items: center; gap: 8px; min-width: 0; font-weight: 600; font-size: 14px; }
  .uname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .dot { width: 8px; height: 8px; border-radius: 50%; flex-shrink: 0; }
  .dot-green { background: var(--sam-green); }
  .dot-amber { background: var(--sam-amber); }
  .dot-red { background: var(--sam-red); }

  .st { font-size: 11px; padding: 2px 8px; border-radius: 999px; background: rgba(255, 69, 58, 0.16); color: var(--sam-red); flex-shrink: 0; }
  .st.ok { background: rgba(48, 209, 88, 0.16); color: var(--sam-green); }

  .tags { display: flex; flex-wrap: wrap; gap: 6px; }
  .tags span { font-size: 11px; padding: 3px 8px; border-radius: 7px; background: rgba(255, 255, 255, 0.05); color: var(--sam-muted); }
  .tags .hba-tag { background: rgba(48, 209, 88, 0.16); color: var(--sam-green); font-weight: 600; }
  .tags .raw-tag { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); font-weight: 600; }
  .tags .totp-tag { background: rgba(199, 184, 255, 0.16); color: var(--sam-purple); font-weight: 600; }
  .tags .lock-tag { background: rgba(255, 69, 58, 0.15); color: var(--sam-red); font-weight: 600; }
  .no-ref-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--sam-muted); padding: 2px 0; }

  .note { margin: 0; font-size: 12px; color: var(--sam-dim); word-break: break-word; }
  .card-btns { display: flex; flex-wrap: wrap; gap: 6px; }
  .mini {
    height: 34px;
    padding: 0 12px;
    border-radius: 9px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.05);
    color: var(--sam-ink);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .mini:disabled { opacity: 0.4; }
  .mini.browser-rescue { border-color: rgba(127, 178, 255, 0.55); background: rgba(127, 178, 255, 0.16); color: var(--sam-blue); }
  .mini.hba-rebind { border-color: rgba(255, 159, 10, 0.5); background: rgba(255, 159, 10, 0.14); color: var(--sam-amber); }

  .field-in {
    width: 100%;
    height: 42px;
    padding: 0 12px;
    border-radius: 11px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
  }

  .hint { font-size: 11px; color: var(--sam-blue); font-weight: 600; }
  .empty { text-align: center; align-items: center; padding: 26px 16px; }
  .empty h3 { margin: 0; font-size: 16px; }
  .empty p { margin: 0; font-size: 13px; color: var(--sam-muted); }
  .empty-btns { display: flex; gap: 8px; width: 100%; }
  .empty-btns .act { flex: 1; }
</style>
