<!--
  Grouped Account Context Menu (Desktop right-click popup clamped to viewport; Mobile Bottom Action Sheet).
  Invokes existing SAM tools and store actions directly without duplicating tool logic.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Add desktop-only Open External Chromium (Extensions) action per account and align mobile sheet media breakpoint to 860px.
  - 1.0.0 (2026-12-15): Initial AccountContextMenu supporting all 26 built-in tools, Open Browser / Verify Account, Open Multi-Browser (2+), Edit, and Delete across Desktop and Mobile.
-->
<script lang="ts">
  import type { AccountViewDto } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { isAccountLive } from '../utils/login-source-labels';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  interface Props {
    open: boolean;
    x: number;
    y: number;
    isMobileSheet?: boolean;
    targetAccount: AccountViewDto | null;
    selectedIds: string[];
    onClose: () => void;
    onEdit?: (acc: AccountViewDto) => void;
    onDelete?: (ids: string[]) => void;
  }

  let {
    open,
    x,
    y,
    isMobileSheet = false,
    targetAccount,
    selectedIds,
    onClose,
    onEdit,
    onDelete,
  }: Props = $props();

  let effectiveIds = $derived.by(() => {
    if (!targetAccount) return selectedIds;
    if (selectedIds.includes(targetAccount.account_id) && selectedIds.length > 0) {
      return selectedIds;
    }
    return [targetAccount.account_id];
  });

  let effectiveAccounts = $derived.by(() => {
    const idSet = new Set(effectiveIds);
    return appStore.accounts.filter((a) => idSet.has(a.account_id));
  });

  let liveCount = $derived(effectiveAccounts.filter(isAccountLive).length);
  let targetIsLive = $derived(Boolean(targetAccount && isAccountLive(targetAccount)));
  let multiSelected = $derived(effectiveIds.length > 1);

  let clampedPos = $derived.by(() => {
    if (typeof window === 'undefined') return { left: x, top: y };
    const menuW = 276;
    const menuH = Math.min(540, window.innerHeight - 20);
    const left = Math.max(8, Math.min(x, window.innerWidth - menuW - 8));
    const top = Math.max(8, Math.min(y, window.innerHeight - menuH - 8));
    return { left, top };
  });

  function syncSelectionForAction() {
    if (targetAccount && !appStore.selectedAccountIds.includes(targetAccount.account_id)) {
      appStore.selectedAccountIds = [targetAccount.account_id];
    }
  }

  function invokeTool(toolId: string, autoRun = false) {
    syncSelectionForAction();
    if (toolId === 'open_multi_browser') {
      const ids = [...effectiveIds];
      onClose();
      void appStore.openMultiBrowser(ids);
      return;
    }
    const tool = appStore.toolsCatalog.find((t) => t.id === toolId);
    onClose();
    if (!tool) {
      appStore.pushToast('warn', `Tool '${toolId}' is not loaded yet.`);
      return;
    }
    appStore.openToolModal(tool, autoRun);
  }

  function openSingleBrowser() {
    if (!targetAccount) return;
    const acc = targetAccount;
    onClose();
    void appStore.openAccountBrowser(acc.account_id, acc.username);
  }

  function openExternalChromium() {
    if (!targetAccount) return;
    const acc = targetAccount;
    const url = isAccountLive(acc) ? 'https://www.roblox.com/home' : 'https://www.roblox.com/login';
    onClose();
    void appStore.openExternalChromiumBrowser(acc.account_id, undefined, url);
  }

  function triggerCopyAction(kind: 'username' | 'password' | 'credentials' | 'full') {
    syncSelectionForAction();
    const ids = [...effectiveIds];
    onClose();
    if (ids.length === 1) {
      if (kind === 'password') {
        void appStore.copyPasswordWithGuard(ids[0]);
        return;
      }
      if (kind === 'credentials') {
        void appStore.copyCredentialsWithGuard(ids[0]);
        return;
      }
    }
    const toolId =
      kind === 'username'
        ? 'copy_username'
        : kind === 'password'
          ? 'copy_password'
          : kind === 'credentials'
            ? 'copy_credentials'
            : 'copy_full_credentials';
    void appStore.copyBatchWithGuard(toolId, ids);
  }

  function triggerEdit() {
    if (!targetAccount || !onEdit) return;
    const acc = targetAccount;
    onClose();
    onEdit(acc);
  }

  function triggerDelete() {
    if (!onDelete || effectiveIds.length === 0) return;
    const ids = [...effectiveIds];
    onClose();
    onDelete(ids);
  }

  interface MenuItemSpec {
    id: string;
    label: string;
    singleOnly?: boolean;
    requiresMultiLive?: boolean;
    autoRun?: boolean;
  }

  const GROUPS: Array<{ title: string; items: MenuItemSpec[] }> = [
    {
      title: 'Session & Health',
      items: [
        { id: 'open_multi_browser', label: 'Open Multi-Browser (2+)', requiresMultiLive: true },
        { id: 'check_live', label: 'Check Live', autoRun: true },
        { id: 'check_robux', label: 'Check Robux', autoRun: true },
        { id: 'get_cookies', label: 'Get Cookies' },
        { id: 'signout_other_sessions', label: 'Sign Out Other Sessions', autoRun: true },
      ],
    },
    {
      title: 'Account & Security',
      items: [
        { id: 'change_password', label: 'Change Password' },
        { id: 'change_display_name', label: 'Change Display Name' },
        { id: 'change_birthday', label: 'Change Birthday', singleOnly: true },
        { id: 'read_mail', label: 'Read Mail', autoRun: true },
        { id: 'add_or_change_mail', label: 'Add / Change Mail' },
        { id: 'two_factor_config', label: 'Two-Factor & Passkey Manager', singleOnly: true },
        { id: 'privacy_and_social', label: 'Privacy & Social' },
      ],
    },
    {
      title: 'Avatar & Creator',
      items: [
        { id: 'avatar_inspector', label: 'Avatar Inspector', singleOnly: true, autoRun: true },
        { id: 'auto_avatar_bundle', label: 'Auto Avatar Bundle' },
        { id: 'outfit_viewer_and_equip', label: 'Outfit Viewer & Equip', singleOnly: true },
        { id: 'user_games_listing', label: 'List Account Experiences', singleOnly: true, autoRun: true },
        { id: 'universe_places', label: 'Universe Places', singleOnly: true },
        { id: 'publish_game', label: 'Publish Experience (Public)', singleOnly: true },
        { id: 'create_gamepass', label: 'Create Gamepass', singleOnly: true },
        { id: 'buy_gamepass', label: 'Buy Gamepass' },
        { id: 'buy_paid_game', label: 'Buy Paid Game' },
      ],
    },
  ];
</script>

<svelte:window
  onkeydown={(e) => {
    if (open && e.key === 'Escape') onClose();
  }}
/>

{#if open && targetAccount}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="ctx-backdrop"
    class:mobile-sheet={isMobileSheet}
    onclick={onClose}
    oncontextmenu={(e) => {
      e.preventDefault();
      onClose();
    }}
  >
    <div
      class="ctx-menu"
      class:mobile-sheet={isMobileSheet}
      style={isMobileSheet ? '' : `left:${clampedPos.left}px;top:${clampedPos.top}px;`}
      role="menu"
      tabindex="-1"
      onclick={(e) => e.stopPropagation()}
    >
      <div class="sheet-grabber" aria-hidden="true"></div>
      <div class="ctx-head">
        <div class="ctx-title">
          <strong>@{targetAccount.username}</strong>
          {#if multiSelected}
            <span class="sel-pill">{effectiveIds.length} selected</span>
          {/if}
        </div>
        <button type="button" class="close-btn" onclick={onClose}>Close</button>
      </div>

      <div class="ctx-scroll">
        <div class="ctx-group">
          <div class="group-lbl">Browser &amp; Export</div>
          <button type="button" class="ctx-item primary-item" role="menuitem" onclick={openSingleBrowser}>
            <span>{targetIsLive ? 'Open Browser (Logged In)' : 'Verify Account'}</span>
            <span class="tag">{targetIsLive ? 'Live' : 'Sign In'}</span>
          </button>
          {#if !deviceProfile.isNativeMobile && !isMobileSheet}
            <button type="button" class="ctx-item" role="menuitem" onclick={openExternalChromium}>
              <span>Open External Chromium (Extensions)</span>
              <span class="tag">CRX</span>
            </button>
          {/if}
          <button type="button" class="ctx-item" role="menuitem" onclick={() => triggerCopyAction('username')}>
            <span>Copy Username{multiSelected ? ` (${effectiveIds.length})` : ''}</span>
          </button>
          <button type="button" class="ctx-item" role="menuitem" onclick={() => triggerCopyAction('password')}>
            <span>Copy Password{multiSelected ? ` (${effectiveIds.length})` : ''}</span>
          </button>
          <button type="button" class="ctx-item" role="menuitem" onclick={() => triggerCopyAction('credentials')}>
            <span>Copy User:Pass{multiSelected ? ` (${effectiveIds.length})` : ''}</span>
          </button>
          <button type="button" class="ctx-item" role="menuitem" onclick={() => triggerCopyAction('full')}>
            <span>Copy Full Credentials{multiSelected ? ` (${effectiveIds.length})` : ''}</span>
          </button>
          <button type="button" class="ctx-item" role="menuitem" onclick={() => invokeTool('formatted_text_export')}>
            <span>Export Accounts (Save As…)</span>
          </button>
        </div>

        {#each GROUPS as grp (grp.title)}
          <div class="ctx-group">
            <div class="group-lbl">{grp.title}</div>
            {#each grp.items as item (item.id)}
              {@const disabledSingle = Boolean(item.singleOnly && multiSelected)}
              {@const disabledMulti = Boolean(item.requiresMultiLive && liveCount < 2)}
              {@const isDisabled = disabledSingle || disabledMulti}
              <button
                type="button"
                class="ctx-item"
                class:dimmed={isDisabled}
                disabled={isDisabled}
                role="menuitem"
                onclick={() => invokeTool(item.id, Boolean(item.autoRun))}
              >
                <span>{item.label}</span>
                {#if disabledSingle}
                  <span class="tag warn">Single Only</span>
                {:else if disabledMulti}
                  <span class="tag warn">Min 2 Live</span>
                {/if}
              </button>
            {/each}
          </div>
        {/each}

        <div class="ctx-group">
          <div class="group-lbl">Vault Record</div>
          {#if onEdit}
            <button
              type="button"
              class="ctx-item"
              class:dimmed={multiSelected}
              disabled={multiSelected}
              role="menuitem"
              onclick={triggerEdit}
            >
              <span>Edit Account Details</span>
              {#if multiSelected}
                <span class="tag warn">Single Only</span>
              {/if}
            </button>
          {/if}
          {#if onDelete}
            <button type="button" class="ctx-item danger-item" role="menuitem" onclick={triggerDelete}>
              <span>Delete {multiSelected ? `Selected (${effectiveIds.length})` : 'Account'}</span>
            </button>
          {/if}
        </div>
      </div>
    </div>
  </div>
{/if}

<style>
  .ctx-backdrop {
    position: fixed;
    inset: 0;
    z-index: 120;
    background: transparent;
  }
  .ctx-backdrop.mobile-sheet {
    background: rgba(5, 6, 8, 0.72);
    backdrop-filter: blur(8px);
    display: flex;
    align-items: flex-end;
    justify-content: center;
  }

  .ctx-menu {
    position: fixed;
    width: 276px;
    max-height: min(540px, calc(100dvh - 16px));
    background: var(--sam-surface-elevated);
    border: 1px solid var(--sam-border-strong);
    border-radius: 14px;
    box-shadow: 0 22px 60px rgba(0, 0, 0, 0.65);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .ctx-menu.mobile-sheet {
    position: relative;
    width: 100%;
    max-width: 540px;
    max-height: 82dvh;
    border-radius: 22px 22px 0 0;
    padding-bottom: env(safe-area-inset-bottom, 0px);
  }

  .sheet-grabber {
    display: none;
  }
  .ctx-menu.mobile-sheet .sheet-grabber {
    display: block;
    width: 38px;
    height: 4px;
    border-radius: 99px;
    background: rgba(255, 255, 255, 0.24);
    margin: 8px auto 2px;
    flex-shrink: 0;
  }

  .ctx-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--sam-border);
    flex-shrink: 0;
  }
  .ctx-title {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    font-size: 13px;
  }
  .ctx-title strong {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sel-pill {
    font-size: 10.5px;
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 999px;
    background: rgba(127, 178, 255, 0.16);
    color: var(--sam-blue);
    flex-shrink: 0;
  }
  .close-btn {
    height: 26px;
    padding: 0 9px;
    border-radius: 7px;
    border: 1px solid var(--sam-border);
    background: transparent;
    color: var(--sam-muted);
    font-size: 11px;
    cursor: pointer;
    flex-shrink: 0;
  }

  .ctx-scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
    padding: 6px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .ctx-group {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding-bottom: 6px;
    border-bottom: 1px solid var(--sam-border);
  }
  .ctx-group:last-child {
    border-bottom: none;
    padding-bottom: 2px;
  }

  .group-lbl {
    font-size: 10px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--sam-dim);
    padding: 4px 8px 2px;
  }

  .ctx-item {
    width: 100%;
    min-height: 32px;
    padding: 5px 9px;
    border: none;
    border-radius: 8px;
    background: transparent;
    color: var(--sam-ink);
    font-size: 12.5px;
    text-align: left;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    cursor: pointer;
  }
  .ctx-item:hover:not(:disabled) {
    background: rgba(127, 178, 255, 0.14);
  }
  .ctx-item.primary-item {
    color: var(--sam-blue);
    font-weight: 600;
  }
  .ctx-item.danger-item {
    color: var(--sam-red);
    font-weight: 600;
  }
  .ctx-item.danger-item:hover:not(:disabled) {
    background: rgba(255, 69, 58, 0.14);
  }
  .ctx-item.dimmed {
    opacity: 0.42;
    cursor: not-allowed;
  }

  .tag {
    font-size: 10px;
    font-weight: 700;
    padding: 2px 6px;
    border-radius: 999px;
    background: rgba(127, 178, 255, 0.16);
    color: var(--sam-blue);
    flex-shrink: 0;
  }
  .tag.warn {
    background: rgba(255, 159, 10, 0.16);
    color: var(--sam-amber);
  }

  @media (max-width: 860px) {
    .ctx-backdrop {
      background: rgba(5, 6, 8, 0.72);
      backdrop-filter: blur(8px);
      display: flex;
      align-items: flex-end;
      justify-content: center;
    }
    .ctx-menu {
      position: relative;
      left: auto !important;
      top: auto !important;
      width: 100%;
      max-width: 540px;
      max-height: 82dvh;
      border-radius: 22px 22px 0 0;
      padding-bottom: env(safe-area-inset-bottom, 0px);
    }
    .sheet-grabber {
      display: block;
      width: 38px;
      height: 4px;
      border-radius: 99px;
      background: rgba(255, 255, 255, 0.24);
      margin: 8px auto 2px;
      flex-shrink: 0;
    }
    .ctx-item {
      min-height: 44px;
      font-size: 13.5px;
      padding: 8px 12px;
    }
  }
</style>
