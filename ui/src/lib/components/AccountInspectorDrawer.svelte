<!--
  Desktop Slide-Over Frosted Glass Account Inspector Drawer displaying real avatar, status rim badge,
  login method & HBA provenance, Saved Place/Job quick launch, and direct account actions.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-16): Add Open External Chromium (Extensions) action button and position compact drawer absolutely inside .vault-layout so 2-row TopBar and Debug ribbon never overlap.
  - 1.0.0 (2026-12-15): Initial AccountInspectorDrawer for Desktop Vault inspection with zero clutter.
-->
<script lang="ts">
  import type { AccountViewDto } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import AccountAvatar from './AccountAvatar.svelte';
  import {
    computeAccountStatusRim,
    describeCookieAging,
    formatHbaBadgeLabel,
    formatLoginSourceLabel,
  } from '../utils/account-status-rim';

  let {
    account,
    onClose,
    onEdit,
    onLaunchSaved,
    onCheckLive,
    onDelete,
  }: {
    account: AccountViewDto | null;
    onClose: () => void;
    onEdit: (acc: AccountViewDto) => void;
    onLaunchSaved: (acc: AccountViewDto) => void;
    onCheckLive: (acc: AccountViewDto) => void;
    onDelete: (acc: AccountViewDto) => void;
  } = $props();
</script>

{#if account}
  {@const rim = computeAccountStatusRim(account)}
  {@const aging = describeCookieAging(account.cookie_aging_stage)}
  {@const hba = formatHbaBadgeLabel(account)}
  {@const isLive = account.has_cookie && account.status === 'valid'}
  {@const avatarUri = account.user_id ? appStore.accountAvatars[String(account.user_id)] ?? null : null}

  <aside class="inspector glass-drawer" aria-label="Account Inspector">
    <header class="drawer-head">
      <div class="identity">
        <AccountAvatar
          username={account.username}
          displayName={account.display_name}
          {avatarUri}
          {rim}
          {isLive}
          size={52}
        />
        <div class="id-copy">
          <h3>{account.alias || account.display_name || account.username}</h3>
          <span class="handle">@{account.username}</span>
          {#if account.user_id}
            <span class="uid">ID {account.user_id}</span>
          {/if}
        </div>
      </div>
      <button type="button" class="close-btn" onclick={onClose} aria-label="Close Inspector">✕</button>
    </header>

    <div class="drawer-body">
      <div class="status-banner" class:amber={rim === 'amber'} class:crimson={rim === 'crimson'} class:live={rim === 'neutral' && isLive}>
        <strong>{account.status.replaceAll('_', ' ')}</strong>
        {#if account.status_detail}
          <span>{account.status_detail}</span>
        {/if}
      </div>

      <div class="meta-grid">
        <div class="meta-cell">
          <small>Login Method</small>
          <strong>{formatLoginSourceLabel(account.login_source)}</strong>
        </div>
        <div class="meta-cell">
          <small>Session Binding</small>
          <strong>{hba.label}</strong>
        </div>
        <div class="meta-cell">
          <small>Robux</small>
          <strong>{account.robux_balance !== null ? `R$ ${account.robux_balance.toLocaleString()}` : '—'}</strong>
        </div>
        <div class="meta-cell">
          <small>Cookie Health</small>
          <strong>{aging.label}</strong>
        </div>
        <div class="meta-cell">
          <small>Group</small>
          <strong>{account.display_group || account.group || 'Default'}</strong>
        </div>
        <div class="meta-cell">
          <small>Session Region</small>
          <strong>{account.session_ip_country ?? '—'}</strong>
        </div>
      </div>

      {#if account.saved_place_id}
        <div class="saved-box">
          <div>
            <small>Saved Launch Target</small>
            <strong>Place {account.saved_place_id}{account.saved_job_id ? ` · Job ${account.saved_job_id.slice(0, 8)}…` : ''}</strong>
          </div>
          <button type="button" class="btn-cta" onclick={() => onLaunchSaved(account)}>Join</button>
        </div>
      {/if}

      {#if account.description}
        <div class="note-box">
          <small>Notes</small>
          <p>{account.description}</p>
        </div>
      {/if}

      <div class="action-stack">
        <button
          type="button"
          class="btn-cta full"
          onclick={() => appStore.openAccountBrowser(account.account_id, account.username)}
        >
          {isLive ? 'Open Isolated WebView' : 'Verify Account in WebView'}
        </button>

        <button
          type="button"
          class="btn-glass full"
          onclick={() =>
            appStore.openExternalChromiumBrowser(
              account.account_id,
              undefined,
              isLive ? 'https://www.roblox.com/home' : 'https://www.roblox.com/login',
            )}
          title="Opens Chromium/Edge/Brave with synced SAMData/Extensions/ and 2-way storage sync"
        >
          Open External Chromium (Extensions)
        </button>

        <div class="btn-row">
          <button type="button" class="btn-glass" onclick={() => onCheckLive(account)}>Check Live</button>
          <button type="button" class="btn-glass" onclick={() => onEdit(account)}>Edit Metadata</button>
        </div>

        <div class="btn-row">
          <button type="button" class="btn-glass" onclick={() => appStore.copyPasswordWithGuard(account.account_id)}>Copy Password</button>
          <button type="button" class="btn-glass" onclick={() => appStore.copyCredentialsWithGuard(account.account_id)}>Copy User:Pass</button>
        </div>

        <button type="button" class="btn-danger" onclick={() => onDelete(account)}>Delete Account</button>
      </div>
    </div>
  </aside>
{/if}

<style>
  .inspector {
    width: 320px;
    flex-shrink: 0;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    animation: sam-slide-in 180ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }

  @keyframes sam-slide-in {
    from { opacity: 0; transform: translateX(18px); }
    to { opacity: 1; transform: translateX(0); }
  }

  .drawer-head {
    flex-shrink: 0;
    padding: 16px;
    border-bottom: 1px solid var(--rim);
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: 10px;
  }

  .identity {
    display: flex;
    align-items: center;
    gap: 12px;
    min-width: 0;
  }

  .id-copy {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .id-copy h3 {
    margin: 0;
    font-size: 15px;
    font-weight: 700;
    color: var(--ink-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .handle {
    font-size: 12px;
    color: var(--ink-2);
  }

  .uid {
    font-family: var(--font-mono);
    font-size: 11px;
    color: var(--ink-3);
  }

  .close-btn {
    width: 28px;
    height: 28px;
    border-radius: 8px;
    border: 1px solid var(--rim);
    background: var(--well);
    color: var(--ink-2);
    cursor: pointer;
    flex-shrink: 0;
  }

  .drawer-body {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
    padding: 16px;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .status-banner {
    padding: 11px 13px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .status-banner strong { font-size: 12px; text-transform: uppercase; letter-spacing: 0.05em; color: var(--ink-1); }
  .status-banner span { font-size: 12px; color: var(--ink-2); line-height: 1.4; }
  .status-banner.live { border-color: var(--live-rim); background: var(--live-soft); }
  .status-banner.live strong { color: var(--live); }
  .status-banner.amber { border-color: var(--amber-rim-mid); background: var(--amber-soft); }
  .status-banner.amber strong { color: var(--amber); }
  .status-banner.crimson { border-color: var(--crimson-rim-mid); background: var(--crimson-soft); }
  .status-banner.crimson strong { color: var(--crimson); }

  .meta-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .meta-cell {
    padding: 10px 11px;
    border-radius: 12px;
    background: var(--well);
    border: 1px solid var(--rim);
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .meta-cell small { font-size: 10.5px; color: var(--ink-3); text-transform: uppercase; letter-spacing: 0.04em; }
  .meta-cell strong { font-size: 12.5px; color: var(--ink-1); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }

  .saved-box {
    padding: 11px 13px;
    border-radius: 13px;
    background: var(--accent-soft);
    border: 1px solid var(--accent-rim);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .saved-box small { display: block; font-size: 10.5px; color: var(--accent); text-transform: uppercase; }
  .saved-box strong { font-size: 12.5px; color: var(--ink-1); }

  .note-box {
    padding: 11px 13px;
    border-radius: 13px;
    background: var(--well);
    border: 1px solid var(--rim);
  }
  .note-box small { display: block; font-size: 10.5px; color: var(--ink-3); margin-bottom: 4px; text-transform: uppercase; }
  .note-box p { margin: 0; font-size: 12.5px; color: var(--ink-2); line-height: 1.45; white-space: pre-wrap; }

  .action-stack {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .full { width: 100%; }

  .btn-row {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
  }

  .btn-glass {
    height: 36px;
    padding: 0 11px;
    border-radius: 11px;
    border: 1px solid var(--rim);
    background: var(--surface);
    color: var(--ink-1);
    font-size: 12.5px;
    font-weight: 560;
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }
  .btn-glass:hover {
    background: var(--surface-hover);
    border-color: var(--rim-hover);
  }

  .btn-danger {
    height: 36px;
    border-radius: 11px;
    border: 1px solid var(--crimson-rim-mid);
    background: var(--crimson-soft);
    color: var(--crimson);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  @media (max-width: 1120px) {
    .inspector {
      position: absolute;
      top: 0;
      right: 0;
      bottom: 0;
      z-index: 45;
      max-width: min(320px, 92vw);
    }
  }
</style>
