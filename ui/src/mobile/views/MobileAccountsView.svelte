<!--
  Strata Liquid Glass Mobile Accounts View (iOS & Android) with dynamic local-time + device-name
  greeting, real cached 150x150 Roblox avatars, optical Amber/Crimson directional luminous rims,
  1-field VIP/Invite Link & Place ID Quick Join, Android Multi-Package selector, and Bottom Action Sheet.
  @version 1.0.9
  Changelog:
  - 1.0.9 (2026-12-16): Support per-account `preferred_android_package` (including System Chooser for Work/Dual Profiles) in Edit Account and Quick Join dropdown on Android.
  - 1.0.8 (2026-12-16): Switch Mobile account sheet to dedicated MobileAccountActionSheet (zero desktop context menu or external Chromium code on Mobile).
  - 1.0.7 (2026-12-15): Upgrade to Strata Liquid Glass with dynamic greeting, real avatars + optical Amber/Crimson rims, and 1-field VIP/Invite link resolution wired to 5-OS universal deep-link launcher.
  - 1.0.6 (2026-12-15): Format all 6 Roblox login methods cleanly, separate HBA/Standard/Raw Cookie badges, rename unauthenticated browser button to Verify Account, add Open Multi-Browser (2+), and wire mobile Bottom Action Sheet.
  - 1.0.0 (2026-12-14): Initial MobileAccountsView.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import AccountAvatar from '../../lib/components/AccountAvatar.svelte';
  import MobileAccountActionSheet from '../components/MobileAccountActionSheet.svelte';
  import { samApi, type AccountViewDto, type AndroidPackageSlotDto } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { isAccountOperational } from '../../lib/utils/clipboard';
  import { formatLoginSource, sessionBindingBadge } from '../../lib/utils/login-source-labels';
  import { formatLocalTimeGreeting } from '../../lib/utils/greeting';
  import { computeAccountStatusRim } from '../../lib/utils/account-status-rim';
  import { deviceProfile } from '../device-profile.svelte';

  let quickTargetInput = $state('');
  let androidSlots = $state<AndroidPackageSlotDto[]>([]);
  let launching = $state(false);

  let editing = $state<AccountViewDto | null>(null);
  let editAlias = $state('');
  let editGroup = $state('');
  let editDesc = $state('');
  let editSavedPlace = $state('');
  let editNoRefresh = $state(false);
  let editAndroidPkg = $state('');
  let editPassword = $state('');
  let editTotpSecret = $state('');
  let sheetOpen = $state(false);
  let sheetAccount = $state<AccountViewDto | null>(null);

  const greetingText = $derived(formatLocalTimeGreeting(appStore.deviceName));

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
        if (!res.data.some((s) => s.package_name === appStore.androidSelectedPackage)) {
          appStore.setAndroidSelectedPackage(res.data[0].package_name);
        }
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
    editAndroidPkg = acc.preferred_android_package ?? '';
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
      preferred_android_package: deviceProfile.osPlatform === 'android' ? editAndroidPkg : undefined,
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
    const raw = quickTargetInput.trim();
    if (!raw) {
      appStore.pushToast('warn', 'Paste a VIP / Invite link or enter a numeric Place ID.');
      return;
    }
    launching = true;
    try {
      const accountId = operationalSelectedIds[0] ?? null;
      let target: Record<string, unknown> | null = null;
      if (/^https?:\/\//i.test(raw)) {
        const res = await samApi.serversResolveJoinLink(raw, accountId ?? undefined);
        if (!res.ok || !res.data) {
          appStore.pushToast('error', res.error?.message ?? 'Could not resolve VIP or Invite link.');
          return;
        }
        const d = res.data;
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
          target = { mode: 'share_link_fallback', share_code: d.share_code, share_type: d.share_type ?? 'Server' };
        } else if (d.place_id) {
          target = { mode: 'place', place_id: d.place_id, is_teleport: false };
        }
      } else {
        const pid = Number(raw);
        if (!Number.isFinite(pid) || pid <= 0) {
          appStore.pushToast('warn', 'Enter a valid numeric Place ID or paste a full Roblox share URL.');
          return;
        }
        target = { mode: 'place', place_id: pid, is_teleport: false };
      }
      if (!target) {
        appStore.pushToast('error', 'Could not extract a launch destination from that link.');
        return;
      }
      await appStore.launchGameUniversal(target, accountId);
    } finally {
      launching = false;
    }
  }
</script>

<section class="mob-accounts" class:two-col={deviceProfile.cardColumns === 2}>
  <header class="mob-hero">
    <h2 class="mob-greeting">{greetingText}</h2>
    <span class="mob-count">{appStore.accounts.length} account(s)</span>
  </header>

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
    {#each appStore.groupList as grp (grp.raw)}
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
    <button type="button" class="btn-cta" onclick={() => (appStore.activeTab = 'signin')}>+ Sign In</button>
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
      <button type="button" class="act danger span-2" onclick={() => deleteAccountIds([...appStore.selectedAccountIds])}>
        Delete Selected ({appStore.selectedAccountIds.length})
      </button>
    {/if}
  </div>

  {#if editing}
    <div class="edit-card glass-surface">
      <div class="edit-head">
        <strong>Edit @{editing.username}</strong>
        <button type="button" class="mini" onclick={() => (editing = null)}>Close</button>
      </div>
      <input class="field-in" type="text" bind:value={editAlias} placeholder="Alias (optional)" />
      <input class="field-in" type="text" bind:value={editGroup} placeholder="Group" />
      <input class="field-in" type="text" inputmode="numeric" bind:value={editSavedPlace} placeholder="Saved Place ID (optional)" />
      {#if deviceProfile.osPlatform === 'android'}
        <select class="field-in" bind:value={editAndroidPkg} aria-label="Per-account Android Roblox slot">
          <option value="">Android Slot: Use Global Default</option>
          <option value="__CHOOSER__">Ask Every Time (System Chooser — Work / Dual Profile)</option>
          {#each androidSlots as slot (slot.slot_id)}
            <option value={slot.package_name}>{slot.label} ({slot.package_name})</option>
          {/each}
        </select>
      {/if}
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
      <button type="button" class="btn-cta full" onclick={saveEdit}>Save Changes</button>
    </div>
  {/if}

  {#if appStore.filteredAccounts.length === 0}
    <div class="empty glass-surface">
      <h3>No Accounts Yet</h3>
      <p>Tap <strong>+ Sign In</strong> to add an account or pair with your PC via <strong>Sync</strong>.</p>
      <div class="empty-btns">
        <button type="button" class="btn-cta" onclick={() => (appStore.activeTab = 'signin')}>Sign In</button>
        <button type="button" class="act" onclick={() => (appStore.activeTab = 'remote')}>Sync From PC</button>
      </div>
    </div>
  {:else}
    <div class="cards">
      {#each appStore.filteredAccounts as acc (acc.account_id)}
        {@const live = isAccountOperational(acc)}
        {@const rim = computeAccountStatusRim(acc)}
        {@const secBadge = live ? sessionBindingBadge(acc) : null}
        {@const avatarUri = acc.user_id ? appStore.accountAvatars[String(acc.user_id)] ?? null : null}
        <article
          class="acc-card glass-card"
          class:rim-amber={rim === 'amber'}
          class:rim-crimson={rim === 'crimson'}
          class:is-selected={appStore.selectedAccountIds.includes(acc.account_id)}
        >
          <div class="acc-top">
            <label class="acc-pick">
              <input
                type="checkbox"
                checked={appStore.selectedAccountIds.includes(acc.account_id)}
                onchange={() => appStore.toggleAccountSelection(acc.account_id)}
              />
              <AccountAvatar
                username={acc.username}
                displayName={acc.display_name}
                {avatarUri}
                {rim}
                isLive={live}
                size={40}
              />
              <span class="uname">@{acc.username}</span>
            </label>
            <span class="st {rim}" class:ok={live && rim === 'neutral'}>{acc.status.replaceAll('_', ' ')}</span>
          </div>

          <div class="tags">
            <span>{acc.display_group}</span>
            <span>{formatLoginSource(acc.login_source)}</span>
            <span>R$ {acc.robux_balance !== null ? acc.robux_balance.toLocaleString() : '—'}</span>
            {#if acc.has_totp}<span class="totp-tag">2FA</span>{/if}
            {#if secBadge}
              <span class:hba-tag={secBadge.tone === 'ok'} class:raw-tag={secBadge.tone === 'warn'}>
                {secBadge.label}{secBadge.tone === 'warn' && acc.session_ip_country ? ` · ${acc.session_ip_country}` : ''}
              </span>
            {/if}
            {#if acc.saved_place_id}<span>Place {acc.saved_place_id}</span>{/if}
            {#if deviceProfile.osPlatform === 'android' && acc.preferred_android_package}
              <span>
                {acc.preferred_android_package === '__CHOOSER__'
                  ? 'Profile Chooser'
                  : acc.preferred_android_package}
              </span>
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

  <div class="launch-card glass-surface">
    <div class="launch-head">
      <strong>Quick Join (1-Field Link or Place ID)</strong>
      <span class="hint">
        {deviceProfile.osPlatform === 'android' ? 'Android Intent' : 'iOS Deep Link'}
      </span>
    </div>
    <input
      class="field-in"
      type="text"
      bind:value={quickTargetInput}
      placeholder="Paste VIP / Invite link or Place ID…"
    />
    {#if deviceProfile.osPlatform === 'android' && androidSlots.length > 0}
      <select
        class="field-in"
        value={appStore.androidSelectedPackage}
        onchange={(e) => appStore.setAndroidSelectedPackage(e.currentTarget.value)}
        aria-label="Android Roblox package slot"
      >
        <option value="__CHOOSER__">Ask Every Time (System Chooser — Personal / Work / Dual App)</option>
        {#each androidSlots as slot (slot.slot_id)}
          <option value={slot.package_name}>{slot.label} ({slot.package_name})</option>
        {/each}
      </select>
    {/if}
    <button
      type="button"
      class="btn-cta full"
      disabled={launching || !quickTargetInput.trim()}
      onclick={launchMobileGame}
    >
      {launching ? 'Resolving & Opening…' : 'Launch Roblox'}
    </button>
  </div>
</section>

<MobileAccountActionSheet
  open={sheetOpen}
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

  .mob-hero {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    padding: 2px 2px 0;
  }
  .mob-greeting {
    margin: 0;
    font-family: var(--font-display);
    font-size: 20px;
    font-weight: 700;
    letter-spacing: -0.025em;
    color: var(--ink-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mob-count {
    font-size: 11.5px;
    color: var(--ink-3);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .search {
    width: 100%;
    height: 44px;
    padding: 0 14px;
    border-radius: 13px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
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
    height: 34px;
    padding: 0 13px;
    border-radius: 999px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-2);
    font-size: 12px;
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: pointer;
  }
  .chip.active { background: var(--accent-soft); border-color: var(--accent-rim); color: var(--ink-1); }

  .action-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }
  .span-2 { grid-column: 1 / -1; }

  .act {
    min-height: 44px;
    padding: 0 12px;
    border-radius: 12px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
  }
  .act.danger { background: var(--crimson-soft); border-color: var(--crimson-rim-mid); color: var(--crimson); }
  .full { width: 100%; min-height: 44px; }
  .act:disabled { opacity: 0.42; }

  .cards {
    display: grid;
    grid-template-columns: 1fr;
    gap: 11px;
  }
  .mob-accounts.two-col .cards {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .acc-card, .edit-card, .launch-card, .empty {
    padding: 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .acc-card {
    content-visibility: auto;
    contain-intrinsic-size: auto 176px;
  }

  .acc-top, .edit-head, .launch-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
  }

  .acc-pick { display: flex; align-items: center; gap: 9px; min-width: 0; font-weight: 650; font-size: 14px; }
  .acc-pick input { width: 18px; height: 18px; accent-color: var(--accent); flex-shrink: 0; }
  .uname { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; color: var(--ink-1); }

  .st {
    font-size: 10.5px;
    font-weight: 650;
    text-transform: capitalize;
    padding: 3px 9px;
    border-radius: 999px;
    background: var(--well);
    color: var(--ink-2);
    flex-shrink: 0;
  }
  .st.ok { background: var(--live-soft); color: var(--live); border: 1px solid var(--live-rim); }
  .st.amber { background: var(--amber-soft); color: var(--amber); border: 1px solid var(--amber-rim-mid); }
  .st.crimson { background: var(--crimson-soft); color: var(--crimson); border: 1px solid var(--crimson-rim-mid); }

  .tags { display: flex; flex-wrap: wrap; gap: 6px; }
  .tags span { font-size: 11px; padding: 3px 8px; border-radius: 7px; background: var(--well); border: 1px solid var(--rim); color: var(--ink-2); }
  .tags .hba-tag { background: var(--live-soft); border-color: var(--live-rim); color: var(--live); font-weight: 600; }
  .tags .raw-tag { background: var(--amber-soft); border-color: var(--amber-rim-mid); color: var(--amber); font-weight: 600; }
  .tags .totp-tag { background: var(--purple-soft); border-color: transparent; color: var(--purple); font-weight: 600; }
  .no-ref-row { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--ink-2); padding: 2px 0; }

  .note { margin: 0; font-size: 12px; color: var(--ink-3); word-break: break-word; }
  .card-btns { display: flex; flex-wrap: wrap; gap: 6px; }
  .mini {
    height: 36px;
    padding: 0 12px;
    border-radius: 10px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }
  .mini.browser-rescue { border-color: var(--amber-rim-mid); background: var(--amber-soft); color: var(--amber); }
  .mini.hba-rebind { border-color: var(--accent-rim); background: var(--accent-soft); color: var(--accent); }

  .field-in {
    width: 100%;
    height: 44px;
    padding: 0 12px;
    border-radius: 12px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-1);
  }

  .hint { font-size: 11px; color: var(--accent); font-weight: 600; }
  .empty { text-align: center; align-items: center; padding: 26px 16px; }
  .empty h3 { margin: 0; font-size: 16px; }
  .empty p { margin: 0; font-size: 13px; color: var(--ink-2); }
  .empty-btns { display: flex; gap: 8px; width: 100%; }
  .empty-btns > * { flex: 1; }
</style>
