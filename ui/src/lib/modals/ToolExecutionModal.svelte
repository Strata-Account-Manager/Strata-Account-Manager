<!--
  Centered Tool Configuration, Live Batch Progress, Status Summary, and Result Popup Modal for all 25 SAM tools.
  @version 1.0.9
  Changelog:
  - 1.0.9 (2026-12-15): Always allow optional Current Password override on Change Password (even for UserPass accounts with outdated saved passwords) and Add Or Change Mail.
  - 1.0.8 (2026-12-15): Include copy_username, copy_password, copy_credentials, and formatted_text_export as status-agnostic tools, guard double-clicks in executeTool, and mark sensitive password/PIN inputs data-no-persist.
  - 1.0.7 (2026-12-14): Display target @usernames in modal header, add 1-click Open Browser recovery button on HTTP 401/expired/CAPTCHA rows, and pass exact PasswordLogin touchpoint + batch count to VietnamWarningModal.
  - 1.0.6 (2026-12-14): Add batch Change Password variable builder + shared/per-account old-password inputs for cookie accounts, auto-open global 2FA Challenge Queue with live row updates on replay, Check Live status summary/filter chips, 1-line-per-account Copy All for copy/cookies/read_mail tools, and mobile/desktop responsive polish.
  - 1.0.5 (2026-12-14): Optimize ToolExecutionModal for mobile touch scrolling (`max-height: 90dvh`, single-column params, wrapped footer).
  - 1.0.0 (2026-12-14): Initial ToolExecutionModal streaming live batch progress, structured per-account results, Copy All, WarningPopup, and VietnamLoginGuard handoff.
-->
<script lang="ts">
  import { listen, type UnlistenFn } from '@tauri-apps/api/event';
  import {
    isTauriRuntime,
    samApi,
    type BatchAccountResult,
    type BatchProgressEvent,
    type ChallengeReplayResultDto,
    type ToolMetadata,
    type ToolOutcome,
  } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';
  import { copyTextToClipboard, isAccountOperational } from '../utils/clipboard';

  interface RowView {
    accountId?: string;
    label: string;
    status: 'success' | 'warning' | 'challenge' | 'failed' | 'cancelled';
    detail: string;
    copyValue?: string;
    fallbackUrl?: string;
    headshotUrl?: string;
  }

  let paramText1 = $state('');
  let paramText2 = $state('');
  let paramNum1 = $state('');
  let paramNum2 = $state('');
  let paramBool1 = $state(false);
  let paramBool2 = $state(false);
  let sharedOldPassword = $state('');
  let perAccountOldPasswords = $state<Record<string, string>>({});
  let showPerAccountOld = $state(false);
  let rowFilter = $state<'all' | 'success' | 'challenge' | 'warning' | 'failed'>('all');

  let running = $state(false);
  let totalCount = $state(0);
  let doneCount = $state(0);
  let rows = $state<RowView[]>([]);
  let lastToolId = $state<string | null>(null);
  let previewSeed = $state(0);

  const RENAME_VARS = [
    { tag: '[random_char:4]', label: 'Letters (A-Z, a-z)' },
    { tag: '[random_num:4]', label: 'Digits (0-9)' },
    { tag: '[random_alnum:4]', label: 'Letters + Digits' },
    { tag: '[random_upper:4]', label: 'UPPERCASE' },
    { tag: '[random_lower:4]', label: 'lowercase' },
    { tag: '[random_word]', label: 'Short word' },
    { tag: '[index]', label: '1, 2, 3…' },
    { tag: '[index:3]', label: '001, 002…' },
    { tag: '[username]', label: 'Account username' },
  ];

  const PASSWORD_VARS = [
    ...RENAME_VARS,
    { tag: '[random_symbol:2]', label: 'Symbols (!@#$…)' },
  ];

  const PREVIEW_WORDS = ['Nova', 'Vex', 'Kiro', 'Zyn', 'Lux', 'Aero', 'Nyx', 'Echo', 'Flux', 'Kaze', 'Sora', 'Volt'];

  const TOOLS_WITHOUT_INPUT = new Set([
    'check_live',
    'check_robux',
    'read_mail',
    'signout_other_sessions',
    'avatar_inspector',
    'user_games_listing',
    'copy_password',
    'copy_credentials',
    'copy_full_credentials',
    'copy_username',
  ]);

  const SINGLE_LINE_COPY_TOOLS = new Set([
    'copy_password',
    'copy_credentials',
    'copy_full_credentials',
    'copy_username',
    'get_cookies',
    'read_mail',
  ]);

  let modal = $derived(appStore.activeToolModal);

  let targetIds = $derived.by(() => {
    const tid = modal?.tool.id ?? '';
    const statusAgnostic =
      tid === 'check_live' ||
      tid === 'get_cookies' ||
      tid === 'copy_username' ||
      tid === 'copy_password' ||
      tid === 'copy_credentials' ||
      tid === 'formatted_text_export';
    if (statusAgnostic) {
      if (appStore.selectedAccountIds.length > 0) return [...appStore.selectedAccountIds];
      return appStore.accounts.map((a) => a.account_id);
    }
    const liveSet = new Set(appStore.accounts.filter(isAccountOperational).map((a) => a.account_id));
    const picked = appStore.selectedAccountIds.filter((id) => liveSet.has(id));
    if (picked.length > 0) return picked;
    const firstLive = appStore.accounts.find(isAccountOperational);
    return firstLive ? [firstLive.account_id] : [];
  });

  let targetAccounts = $derived.by(() => {
    const set = new Set(targetIds);
    return appStore.accounts.filter((a) => set.has(a.account_id));
  });

  let accountsNeedingOldPassword = $derived.by(() => {
    if (modal?.tool.id !== 'change_password') return [];
    return targetAccounts.filter((a) => a.login_source !== 'user_pass' || !a.has_password);
  });

  let passwordMismatchDetected = $derived(
    rows.some((r) => r.status === 'failed' && r.detail.toLowerCase().includes('current password')),
  );

  let rowStats = $derived.by(() => ({
    all: rows.length,
    success: rows.filter((r) => r.status === 'success').length,
    challenge: rows.filter((r) => r.status === 'challenge').length,
    warning: rows.filter((r) => r.status === 'warning').length,
    failed: rows.filter((r) => r.status === 'failed' || r.status === 'cancelled').length,
  }));

  let visibleRows = $derived.by(() => {
    if (rowFilter === 'all') return rows;
    if (rowFilter === 'failed') return rows.filter((r) => r.status === 'failed' || r.status === 'cancelled');
    return rows.filter((r) => r.status === rowFilter);
  });

  function sampleFrom(alphabet: string, len: number): string {
    let out = '';
    for (let i = 0; i < len; i++) {
      out += alphabet[Math.floor(Math.random() * alphabet.length)];
    }
    return out;
  }

  function expandTemplate(template: string, idx: number, fallbackUser: string, sanitizeDisplayName: boolean): string {
    const raw = sanitizeDisplayName ? template.trim() : template;
    if (!raw) return '';
    const hasVar = /\[[^\]]+\]/.test(raw);
    const expanded = raw.replace(/\[([^\]]+)\]/g, (whole, inner: string) => {
      const [namePart, argPart] = inner.split(':');
      const norm = namePart.trim().toLowerCase().replace(/[-\s]+/g, '_');
      const count = argPart ? Math.min(24, Math.max(1, Number(argPart.trim()) || 4)) : undefined;
      if (['random_char', 'random_character', 'random_characters', 'rand_char', 'letter', 'letters', 'a_z'].includes(norm)) {
        return sampleFrom('abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ', count ?? 4);
      }
      if (['random_upper', 'rand_upper', 'upper'].includes(norm)) {
        return sampleFrom('ABCDEFGHIJKLMNOPQRSTUVWXYZ', count ?? 4);
      }
      if (['random_lower', 'rand_lower', 'lower'].includes(norm)) {
        return sampleFrom('abcdefghijklmnopqrstuvwxyz', count ?? 4);
      }
      if (['random_num', 'random_number', 'random_numbers', 'rand_num', 'num', 'number', 'digits', '0_9'].includes(norm)) {
        return sampleFrom('0123456789', count ?? 4);
      }
      if (['random_alnum', 'random_alphanumeric', 'rand_alnum', 'random', 'rand'].includes(norm)) {
        return sampleFrom('abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789', count ?? 4);
      }
      if (['random_symbol', 'rand_symbol', 'symbol', 'sym'].includes(norm)) {
        return sampleFrom('!@#$%^&*_-+=?', count ?? 2);
      }
      if (['random_word', 'rand_word', 'word'].includes(norm)) {
        return PREVIEW_WORDS[Math.floor(Math.random() * PREVIEW_WORDS.length)];
      }
      if (['username', 'user'].includes(norm)) {
        return fallbackUser;
      }
      if (['index', 'i', 'seq'].includes(norm)) {
        return count ? String(idx).padStart(count, '0') : String(idx);
      }
      return whole;
    });
    if (!sanitizeDisplayName) return expanded;

    let out = '';
    let usedUnderscore = false;
    for (const ch of expanded) {
      if (/[A-Za-z0-9]/.test(ch)) {
        out += ch;
      } else if (ch === '_' && !usedUnderscore && out.length > 0) {
        out += '_';
        usedUnderscore = true;
      }
    }
    out = out.replace(/_+$/, '');
    if (hasVar && out.length > 20) out = out.slice(0, 20).replace(/_+$/, '');
    return out;
  }

  function insertVar(tag: string) {
    paramText1 = `${paramText1}${tag}`;
    previewSeed += 1;
  }

  let templatePreviews = $derived.by(() => {
    void previewSeed;
    if (!paramText1.trim()) return [];
    const isDisplay = modal?.tool.id === 'change_display_name';
    const isPassword = modal?.tool.id === 'change_password';
    if (!isDisplay && !isPassword) return [];
    const sampleUser = appStore.accounts.find((a) => a.account_id === targetIds[0])?.username || 'PlayerOne';
    return [1, 2, 3].map((idx) => expandTemplate(paramText1, idx, sampleUser, isDisplay));
  });

  $effect(() => {
    const current = appStore.activeToolModal;
    if (!current) {
      lastToolId = null;
      appStore.challengeReplayListener = null;
      return;
    }
    appStore.challengeReplayListener = (replay: ChallengeReplayResultDto) => {
      if (modal && replay.tool_id === modal.tool.id) {
        const updated = mapOutcomeRow(replay.username, replay.outcome, replay.account_id);
        const idx = rows.findIndex(
          (r) => r.accountId === replay.account_id || r.label === replay.username,
        );
        if (idx >= 0) {
          rows = rows.map((r, i) => (i === idx ? updated : r));
        } else {
          rows = [...rows, updated];
        }
      }
    };
    if (current.tool.id !== lastToolId) {
      lastToolId = current.tool.id;
      paramText1 = defaultText1(current.tool.id);
      paramText2 = '';
      paramNum1 = '';
      paramNum2 = '';
      paramBool1 = false;
      paramBool2 = false;
      sharedOldPassword = '';
      perAccountOldPasswords = {};
      showPerAccountOld = false;
      rowFilter = 'all';
      rows = [];
      totalCount = 0;
      doneCount = 0;
      if (current.autoRun || TOOLS_WITHOUT_INPUT.has(current.tool.id)) {
        void executeTool(current.tool);
      }
    }
  });

  function defaultText1(toolId: string): string {
    if (toolId === 'two_factor_config') return 'inspect';
    if (toolId === 'privacy_and_social') return 'unblock_all';
    if (toolId === 'get_cookies') return 'raw';
    if (toolId === 'formatted_text_export') return 'five_line';
    if (toolId === 'create_gamepass') return 'VIP Pass';
    return '';
  }

  function buildParams(tool: ToolMetadata, overrideTokenId?: string): Record<string, unknown> {
    const p: Record<string, unknown> = {};
    if (overrideTokenId) p.override_token_id = overrideTokenId;
    switch (tool.id) {
      case 'add_or_change_mail':
        p.email = paramText1.trim();
        p.skip_verification = paramBool1;
        if (paramText2) p.current_password = paramText2;
        break;
      case 'change_password':
        p.new_password = paramText1;
        if (sharedOldPassword) p.current_password = sharedOldPassword;
        if (Object.keys(perAccountOldPasswords).length > 0) {
          p.current_passwords = perAccountOldPasswords;
        }
        break;
      case 'change_display_name':
        p.display_name = paramText1.trim();
        break;
      case 'change_birthday':
        p.year = Number(paramNum1) || 2000;
        p.month = Number(paramNum2) || 1;
        p.day = Number(paramText1) || 15;
        break;
      case 'two_factor_config':
        p.action = paramText1 || 'inspect';
        p.pin = paramText2;
        if (paramText1 === 'disable') p.method = paramText2 || 'authenticator';
        break;
      case 'privacy_and_social':
        p.action = paramText1 || 'unblock_all';
        p.target_user_id = paramNum1.trim();
        p.privacy_level = paramText2 || 'AllUsers';
        break;
      case 'auto_avatar_bundle':
        p.bundle_id = Number(paramNum1) || 0;
        break;
      case 'outfit_viewer_and_equip':
        p.target_user = paramNum1.trim();
        p.outfit_id = paramNum2.trim();
        break;
      case 'universe_places':
      case 'publish_game':
        p.universe_id = paramNum1.trim();
        break;
      case 'create_gamepass':
        p.universe_id = Number(paramNum1) || 0;
        p.price = Number(paramNum2) || 10;
        p.name = paramText1.trim() || 'VIP Pass';
        p.description = paramText2.trim();
        break;
      case 'buy_gamepass':
        p.gamepass_url = paramText1.trim();
        if (paramNum2.trim()) p.max_price = Number(paramNum2);
        break;
      case 'buy_paid_game':
        p.game_url = paramText1.trim();
        if (paramNum2.trim()) p.max_price = Number(paramNum2);
        break;
      case 'get_cookies':
        p.format = paramText1 || 'raw';
        break;
      case 'formatted_text_export':
        p.format = paramText1 || 'five_line';
        p.include_passwords = paramBool1;
        p.include_cookies = paramBool2;
        break;
    }
    return p;
  }

  function mapOutcomeRow(label: string, outcome: ToolOutcome, accountId?: string): RowView {
    if (outcome.kind === 'success') {
      const data = outcome.data ?? {};
      const clip = typeof data.clipboard_text === 'string' ? data.clipboard_text : undefined;
      const headshot = typeof data.headshot_url === 'string' ? data.headshot_url : undefined;
      const url = typeof data.url === 'string' ? data.url : undefined;
      return { accountId, label, status: 'success', detail: outcome.summary, copyValue: clip ?? outcome.summary, fallbackUrl: url, headshotUrl: headshot };
    }
    if (outcome.kind === 'warning_popup') {
      return { accountId, label, status: 'warning', detail: `${outcome.title}: ${outcome.message}` };
    }
    if (outcome.kind === 'interactive_challenge_required') {
      return { accountId, label, status: 'challenge', detail: outcome.reason, fallbackUrl: outcome.fallback_url ?? undefined };
    }
    if (outcome.kind === 'cancelled') {
      return { accountId, label, status: 'cancelled', detail: 'Cancelled by user' };
    }
    return { accountId, label, status: 'failed', detail: outcome.reason };
  }

  function isVietnamBlockedReason(text: string): boolean {
    const low = text.toLowerCase();
    return low.includes('vietnam') || low.includes('vn ip') || low.includes('region guard');
  }

  let targetLabelsPreview = $derived.by(() => {
    const names = targetIds.map((id) => {
      const a = appStore.accounts.find((x) => x.account_id === id);
      return a?.username ? `@${a.username}` : id.slice(0, 8);
    });
    if (names.length <= 3) return names.join(', ');
    return `${names.slice(0, 3).join(', ')} +${names.length - 3} more`;
  });

  function needsBrowserRecovery(row: RowView): boolean {
    if (!row.accountId) return false;
    if (row.status === 'challenge') return true;
    const low = row.detail.toLowerCase();
    return low.includes('401') || low.includes('expired') || low.includes('not authenticated') || low.includes('captcha');
  }

  async function promptVietnamGuardAndRetry(tool: ToolMetadata) {
    const touchpoint =
      tool.id === 'check_live' || tool.id === 'get_cookies' ? 'password_login' : 'cookie_import_or_validate';
    const vn = await samApi.authCheckVietnamGuard(touchpoint);
    if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
      appStore.vietnamPendingUses = Math.max(1, targetIds.length);
      appStore.vietnamAdvisory = vn.data;
      appStore.vietnamPendingCallback = async (tok?: string) => executeTool(tool, tok);
    }
  }

  async function executeTool(tool: ToolMetadata, overrideTokenId?: string) {
    if (running) return;
    const ids = targetIds;
    if (ids.length === 0) {
      appStore.pushToast('warn', 'Select at least one account first.');
      return;
    }
    if (!tool.supports_batch && ids.length > 1) {
      appStore.pushToast('warn', `${tool.name} supports only 1 account at a time. Select a single account first.`);
      return;
    }

    running = true;
    rows = [];
    rowFilter = 'all';
    const useBatch = tool.supports_batch && ids.length > 1;
    totalCount = useBatch ? ids.length : 1;
    doneCount = 0;

    const params = buildParams(tool, overrideTokenId);
    let unlisten: UnlistenFn | null = null;

    if (useBatch && isTauriRuntime()) {
      unlisten = await listen<BatchProgressEvent>('sam://batch-progress', (ev) => {
        if (ev.payload.tool_id === tool.id) {
          doneCount = ev.payload.completed;
          totalCount = ev.payload.total;
          rows = [
            ...rows,
            mapOutcomeRow(
              ev.payload.latest.account_label,
              ev.payload.latest.outcome,
              ev.payload.latest.account_id,
            ),
          ];
        }
      });
    }

    try {
      if (useBatch) {
        const res = await samApi.toolsRunBatchGeneric(tool.id, ids, params, 6);
        if (!res.ok || !res.data) {
          appStore.pushToast('error', res.error?.message ?? 'Batch execution failed.');
          return;
        }
        const report = res.data;
        doneCount = report.results.length;
        totalCount = report.total;
        rows = report.results.map((r: BatchAccountResult) =>
          mapOutcomeRow(r.account_label, r.outcome, r.account_id),
        );

        if (report.warning_popup_summary && report.warning_popup_summary.warnings.length > 0) {
          appStore.toolWarning = report.warning_popup_summary.warnings[0];
        } else if (rows.some((r) => r.status === 'failed' && isVietnamBlockedReason(r.detail))) {
          await promptVietnamGuardAndRetry(tool);
        }

        if (rows.some((r) => r.status === 'challenge')) {
          await appStore.refreshPendingChallenges();
        }
        if (SINGLE_LINE_COPY_TOOLS.has(tool.id)) {
          const validLines = rows.filter((r) => r.status === 'success' && r.copyValue).map((r) => r.copyValue!);
          if (validLines.length > 0 && tool.id !== 'read_mail') {
            await copyTextToClipboard(validLines.join('\n'));
          }
        }
        await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);
        appStore.pushToast(
          report.failed > 0 && report.succeeded === 0 ? 'error' : 'success',
          `${tool.name}: ${report.succeeded} succeeded, ${report.failed} failed (${report.total} total).`,
        );
      } else {
        const aid = ids[0];
        const acc = appStore.accounts.find((a) => a.account_id === aid);
        const label = acc?.username || aid.slice(0, 8);
        const res = await samApi.toolsExecuteSingle(tool.id, aid, params);
        doneCount = 1;
        if (!res.ok || !res.data) {
          const msg = res.error?.message ?? 'Tool execution failed.';
          rows = [{ accountId: aid, label, status: 'failed', detail: msg }];
          appStore.pushToast('error', msg);
          return;
        }
        const outcome = res.data;
        rows = [mapOutcomeRow(label, outcome, aid)];
        if (outcome.kind === 'warning_popup') {
          appStore.toolWarning = {
            tool_id: outcome.tool_id,
            title: outcome.title,
            message: outcome.message,
            account_id: outcome.account_id,
            account_label: outcome.account_label,
            actual_login_source: outcome.actual_login_source,
          };
        } else if (outcome.kind === 'interactive_challenge_required') {
          await appStore.refreshPendingChallenges();
        } else if (outcome.kind === 'failed' && isVietnamBlockedReason(outcome.reason)) {
          await promptVietnamGuardAndRetry(tool);
        } else if (outcome.kind === 'success' && typeof outcome.data?.clipboard_text === 'string' && tool.id !== 'read_mail') {
          await copyTextToClipboard(outcome.data.clipboard_text);
        }
        await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);
        appStore.pushToast(
          outcome.kind === 'success' ? 'success' : outcome.kind === 'failed' ? 'error' : 'warn',
          rows[0].detail,
        );
      }
    } finally {
      if (unlisten) unlisten();
      running = false;
    }
  }

  async function copyAllResults() {
    const isSingleLine = modal ? SINGLE_LINE_COPY_TOOLS.has(modal.tool.id) : false;
    const sourceRows = isSingleLine ? rows.filter((r) => r.status === 'success' && r.copyValue) : rows;
    const lines = sourceRows
      .filter((r) => r.copyValue || r.detail)
      .map((r) => (r.copyValue && (isSingleLine || r.copyValue !== r.detail) ? r.copyValue : `${r.label}: ${r.detail}`));
    if (lines.length === 0) {
      appStore.pushToast('warn', 'No successful values available to copy.');
      return;
    }
    const ok = await copyTextToClipboard(lines.join(isSingleLine ? '\n' : '\n\n'));
    appStore.pushToast(
      ok ? 'success' : 'error',
      ok ? `Copied ${lines.length} line(s) to clipboard.` : 'Clipboard copy failed.',
    );
  }

  async function closeModal() {
    if (running) await samApi.toolsCancelActiveBatch();
    appStore.challengeReplayListener = null;
    appStore.activeToolModal = null;
  }
</script>

{#if modal}
  <!-- svelte-ignore a11y_click_events_have_key_events -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="backdrop" onclick={closeModal}>
    <div class="dialog" onclick={(e) => e.stopPropagation()} role="dialog" aria-modal="true" tabindex="-1">
      <header class="head">
        <div>
          <h2>{modal.tool.name}</h2>
          <p>{modal.tool.description}</p>
        </div>
        <button type="button" class="close-x" onclick={closeModal}>Close</button>
      </header>

      <div class="target-strip">
        <span>
          Target: <strong>{targetIds.length}</strong> account(s)
          {#if targetLabelsPreview}
            <span class="mono">({targetLabelsPreview})</span>
          {/if}
          —
          <span class="mode-tag" class:batch={modal.tool.supports_batch} class:single={!modal.tool.supports_batch}>
            {modal.tool.supports_batch ? 'Batch + Single' : 'Single Account Only'}
          </span>
        </span>
        {#if totalCount > 0}
          <span class="prog-text">{doneCount} / {totalCount}</span>
        {/if}
      </div>

      {#if !modal.tool.supports_batch && targetIds.length > 1}
        <div class="warn-strip">
          This tool only runs on <strong>1 account at a time</strong> to prevent accidental bulk actions. Close this window and select a single account.
        </div>
      {/if}

      {#if !TOOLS_WITHOUT_INPUT.has(modal.tool.id)}
        <div class="params-grid">
          {#if modal.tool.id === 'add_or_change_mail'}
            <input class="input" bind:value={paramText1} placeholder="New email address" />
            <input
              class="input"
              type="password"
              bind:value={paramText2}
              autocapitalize="none"
              autocorrect="off"
              spellcheck="false"
              data-no-persist="true"
              placeholder="Current password (optional — override if saved password is missing/outdated)"
            />
            <label class="chk"><input type="checkbox" bind:checked={paramBool1} /> Skip verification email</label>
          {:else if modal.tool.id === 'change_password'}
            <div class="rename-builder">
              <input
                class="input"
                type="text"
                bind:value={paramText1}
                autocapitalize="none"
                autocorrect="off"
                spellcheck="false"
                data-no-persist="true"
                placeholder="New password or template (e.g. Strata![random_char:4][random_num:3])"
              />
              <div class="var-guide">
                <div class="guide-head">
                  <strong>Password Variables (click to insert)</strong>
                  <button type="button" class="tiny-btn" onclick={() => (previewSeed += 1)}>Shuffle Preview</button>
                </div>
                <div class="var-chips">
                  {#each PASSWORD_VARS as v}
                    <button type="button" class="var-chip" onclick={() => insertVar(v.tag)} title={v.label}>
                      <code class="v-tag">{v.tag}</code>
                      <span class="v-desc">{v.label}</span>
                    </button>
                  {/each}
                </div>
                <p class="guide-note">
                  Supports batch multi-account updates. Minimum <strong>8 characters</strong>, cannot equal username. If Roblox prompts 2FA, the verification queue opens sequentially per account.
                </p>
              </div>
              {#if templatePreviews.length > 0}
                {@const firstLen = templatePreviews[0].length}
                <div class="preview-strip">
                  <span class="pv-label">Live Preview:</span>
                  <div class="pv-pills">
                    {#each templatePreviews as sample}
                      <span class="pv-pill mono">{sample}</span>
                    {/each}
                  </div>
                  <span class="len-pill" class:bad={firstLen < 8}>{firstLen} chars</span>
                </div>
              {/if}

              <div class="old-pw-box" class:highlight-old={passwordMismatchDetected || accountsNeedingOldPassword.length > 0}>
                <div class="guide-head">
                  <strong>
                    {#if accountsNeedingOldPassword.length > 0}
                      Current Password Required ({accountsNeedingOldPassword.length} account(s) without saved password)
                    {:else if passwordMismatchDetected}
                      Current Password Mismatch — Enter Real Current Password Below
                    {:else}
                      Current Password Override (Optional — uses saved vault password when blank)
                    {/if}
                  </strong>
                  {#if targetAccounts.length > 1}
                    <button type="button" class="tiny-btn" onclick={() => (showPerAccountOld = !showPerAccountOld)}>
                      {showPerAccountOld ? 'Hide Per-Account' : 'Per-Account Overrides'}
                    </button>
                  {/if}
                </div>
                <input
                  class="input"
                  type="password"
                  bind:value={sharedOldPassword}
                  autocapitalize="none"
                  autocorrect="off"
                  spellcheck="false"
                  data-no-persist="true"
                  placeholder={accountsNeedingOldPassword.length > 0
                    ? 'Current password for cookie/session accounts'
                    : 'Optional: override saved password if outdated'}
                />
                {#if showPerAccountOld}
                  <div class="per-acc-old">
                    {#each targetAccounts as acc (acc.account_id)}
                      <label class="old-row">
                        <span class="old-user">@{acc.username}</span>
                        <input
                          class="input compact-in"
                          type="password"
                          data-no-persist="true"
                          value={perAccountOldPasswords[acc.account_id] ?? ''}
                          oninput={(e) => {
                            perAccountOldPasswords = {
                              ...perAccountOldPasswords,
                              [acc.account_id]: (e.currentTarget as HTMLInputElement).value,
                            };
                          }}
                          placeholder="Custom current password (optional)"
                        />
                      </label>
                    {/each}
                  </div>
                {/if}
              </div>
            </div>
          {:else if modal.tool.id === 'change_display_name'}
            <div class="rename-builder">
              <input
                class="input"
                bind:value={paramText1}
                placeholder="Display name or template (e.g. Strata_[random_char:4][random_num:3])"
              />
              <div class="var-guide">
                <div class="guide-head">
                  <strong>Template Variables (click to insert)</strong>
                  <button type="button" class="tiny-btn" onclick={() => (previewSeed += 1)}>Shuffle Preview</button>
                </div>
                <div class="var-chips">
                  {#each RENAME_VARS as v}
                    <button type="button" class="var-chip" onclick={() => insertVar(v.tag)} title={v.label}>
                      <code class="v-tag">{v.tag}</code>
                      <span class="v-desc">{v.label}</span>
                    </button>
                  {/each}
                </div>
                <p class="guide-note">
                  Roblox rules: <strong>3–20 chars</strong>, letters/digits + max 1 underscore <code>_</code>, <strong>7-day cooldown</strong> per account.
                </p>
              </div>
              {#if templatePreviews.length > 0}
                {@const firstLen = templatePreviews[0].length}
                <div class="preview-strip">
                  <span class="pv-label">Live Preview:</span>
                  <div class="pv-pills">
                    {#each templatePreviews as sample}
                      <span class="pv-pill mono">{sample}</span>
                    {/each}
                  </div>
                  <span class="len-pill" class:bad={firstLen < 3 || firstLen > 20}>
                    {firstLen}/20 chars
                  </span>
                </div>
              {/if}
            </div>
          {:else if modal.tool.id === 'change_birthday'}
            <input class="input" bind:value={paramNum1} placeholder="Year (e.g. 2000)" />
            <input class="input" bind:value={paramNum2} placeholder="Month (1-12)" />
            <input class="input" bind:value={paramText1} placeholder="Day (1-31)" />
          {:else if modal.tool.id === 'two_factor_config'}
            <select class="input" bind:value={paramText1}>
              <option value="inspect">Inspect 2FA &amp; Passkey Status</option>
              <option value="enable_totp">Enable Authenticator TOTP</option>
              <option value="disable">Disable 2FA Method</option>
            </select>
            <input class="input" bind:value={paramText2} data-no-persist="true" placeholder={paramText1 === 'disable' ? 'Method: authenticator / email / sms' : 'Account PIN (optional)'} />
          {:else if modal.tool.id === 'privacy_and_social'}
            <select class="input" bind:value={paramText1}>
              <option value="unblock_all">Unblock All Users</option>
              <option value="friend_request">Send Friend Request</option>
              <option value="follow_privacy">Update Follow Privacy</option>
            </select>
            {#if paramText1 === 'friend_request'}
              <input class="input" bind:value={paramNum1} placeholder="Target numeric User ID" />
            {:else if paramText1 === 'follow_privacy'}
              <select class="input" bind:value={paramText2}>
                <option value="AllUsers">AllUsers</option>
                <option value="Followers">Followers</option>
                <option value="Following">Following</option>
                <option value="Friends">Friends</option>
                <option value="NoOne">NoOne</option>
              </select>
            {/if}
          {:else if modal.tool.id === 'auto_avatar_bundle'}
            <input class="input" bind:value={paramNum1} placeholder="Catalog Bundle ID (leave blank / 0 for free random bundle)" />
          {:else if modal.tool.id === 'outfit_viewer_and_equip'}
            <input class="input" bind:value={paramNum1} placeholder="Target Username or User ID (list outfits)" />
            <input class="input" bind:value={paramNum2} placeholder="Or Outfit ID (4-step equip)" />
          {:else if modal.tool.id === 'universe_places' || modal.tool.id === 'publish_game'}
            <input class="input" bind:value={paramNum1} placeholder="Universe ID" />
          {:else if modal.tool.id === 'create_gamepass'}
            <input class="input" bind:value={paramNum1} placeholder="Universe ID or Place ID (0 = auto pick & activate Public)" />
            <input class="input" bind:value={paramText1} placeholder="Gamepass Name" />
            <input class="input" bind:value={paramNum2} placeholder="Price in Robux (e.g. 10)" />
            <input class="input" bind:value={paramText2} placeholder="Description (optional)" />
          {:else if modal.tool.id === 'buy_gamepass'}
            <input class="input" bind:value={paramText1} placeholder="Gamepass URL or numeric Gamepass ID" />
            <input class="input" bind:value={paramNum2} placeholder="Max Price cap in Robux (optional)" />
          {:else if modal.tool.id === 'buy_paid_game'}
            <input class="input" bind:value={paramText1} placeholder="Experience URL or numeric Place ID" />
            <input class="input" bind:value={paramNum2} placeholder="Max Price cap in Robux (optional)" />
          {:else if modal.tool.id === 'get_cookies'}
            <select class="input" bind:value={paramText1}>
              <option value="raw">Cookie Only (1 cookie per line)</option>
              <option value="user_cookie">Username : Cookie (1 per line)</option>
            </select>
          {:else if modal.tool.id === 'formatted_text_export'}
            <select class="input" bind:value={paramText1}>
              <option value="five_line">5-Line Human Report</option>
              <option value="csv">CSV Spreadsheet</option>
              <option value="json">Pretty JSON</option>
            </select>
            <label class="chk"><input type="checkbox" bind:checked={paramBool1} /> Include Passwords (UserPass only)</label>
            <label class="chk"><input type="checkbox" bind:checked={paramBool2} /> Include Cookies</label>
          {/if}
        </div>
      {/if}

      {#if totalCount > 0}
        <div class="progress-track">
          <div class="progress-fill" style="width: {Math.round((doneCount / Math.max(totalCount, 1)) * 100)}%"></div>
        </div>
      {/if}

      {#if rows.length > 1 || modal.tool.id === 'check_live' || modal.tool.id === 'read_mail'}
        <div class="stats-bar">
          <button type="button" class="stat-chip" class:active={rowFilter === 'all'} onclick={() => (rowFilter = 'all')}>
            All ({rowStats.all})
          </button>
          <button type="button" class="stat-chip ok" class:active={rowFilter === 'success'} onclick={() => (rowFilter = 'success')}>
            Success ({rowStats.success})
          </button>
          {#if rowStats.challenge > 0}
            <button type="button" class="stat-chip warn" class:active={rowFilter === 'challenge'} onclick={() => (rowFilter = 'challenge')}>
              2FA / Captcha ({rowStats.challenge})
            </button>
          {/if}
          {#if rowStats.warning > 0}
            <button type="button" class="stat-chip warn" class:active={rowFilter === 'warning'} onclick={() => (rowFilter = 'warning')}>
              Warn ({rowStats.warning})
            </button>
          {/if}
          {#if rowStats.failed > 0}
            <button type="button" class="stat-chip bad" class:active={rowFilter === 'failed'} onclick={() => (rowFilter = 'failed')}>
              Failed ({rowStats.failed})
            </button>
          {/if}
        </div>
      {/if}

      <div class="results-box">
        {#if running && rows.length === 0}
          <div class="empty-msg">Executing {modal.tool.name} via ProxyRouter &amp; RobloxHttpPipeline…</div>
        {:else if visibleRows.length === 0}
          <div class="empty-msg">
            {rows.length === 0 ? 'Configure parameters above and click Execute to run.' : 'No results match the selected filter.'}
          </div>
        {:else}
          {#each visibleRows as r}
            <div class="res-row">
              {#if r.headshotUrl}
                <img class="headshot" src={r.headshotUrl} alt={r.label} />
              {/if}
              <div class="res-main">
                <div class="res-top">
                  <strong>@{r.label}</strong>
                  <span class="st-pill {r.status}">{r.status.toUpperCase()}</span>
                </div>
                {#if modal.tool.id === 'read_mail' && r.status === 'success' && r.copyValue}
                  <div class="mail-line mono">{r.copyValue}</div>
                {/if}
                <p class="res-detail">{r.detail}</p>
                {#if r.fallbackUrl}
                  <div class="res-link mono">{r.fallbackUrl}</div>
                {/if}
                {#if needsBrowserRecovery(r) && r.accountId}
                  <button
                    type="button"
                    class="tiny-btn"
                    onclick={() => void appStore.openAccountBrowser(r.accountId!, r.label, r.fallbackUrl)}
                  >
                    Open Browser to Fix @{r.label}
                  </button>
                {/if}
              </div>
            </div>
          {/each}
        {/if}
      </div>

      <footer class="foot">
        <button type="button" class="btn ghost" disabled={rows.length === 0} onclick={copyAllResults}>
          {modal.tool.id === 'read_mail'
            ? 'Copy All (username:mail)'
            : SINGLE_LINE_COPY_TOOLS.has(modal.tool.id)
              ? 'Copy All (1 per line)'
              : 'Copy All Results'}
        </button>
        <div class="foot-right">
          {#if appStore.challengeQueue.length > 0}
            <button type="button" class="btn warn-btn" onclick={() => void appStore.refreshPendingChallenges()}>
              Verify 2FA ({appStore.challengeQueue.length})
            </button>
          {/if}
          {#if running}
            <button type="button" class="btn danger" onclick={() => samApi.toolsCancelActiveBatch()}>
              Stop
            </button>
          {:else}
            <button
              type="button"
              class="btn primary"
              disabled={!modal.tool.supports_batch && targetIds.length > 1}
              onclick={() => executeTool(modal.tool)}
            >
              {rows.length > 0 ? 'Run Again' : modal.tool.supports_batch && targetIds.length > 1 ? `Execute Batch (${targetIds.length})` : 'Execute'}
            </button>
          {/if}
          <button type="button" class="btn ghost" onclick={closeModal}>Close</button>
        </div>
      </footer>
    </div>
  </div>
{/if}

<style>
  .backdrop { position: fixed; inset: 0; background: rgba(5, 6, 8, 0.78); backdrop-filter: blur(10px); display: grid; place-items: center; padding: 20px; z-index: 80; }
  .dialog { width: 100%; max-width: 720px; max-height: 88vh; background: var(--sam-surface-elevated); border: 1px solid var(--sam-border-strong); border-radius: var(--sam-radius-lg); padding: 22px; display: flex; flex-direction: column; gap: 12px; box-shadow: 0 28px 80px rgba(0, 0, 0, 0.65); }
  .head { display: flex; justify-content: space-between; align-items: flex-start; gap: 12px; }
  .head h2 { margin: 0 0 4px; font-size: 18px; }
  .head p { margin: 0; color: var(--sam-muted); font-size: 12.5px; }
  .close-x { height: 32px; padding: 0 12px; border-radius: 8px; border: 1px solid var(--sam-border); background: transparent; color: var(--sam-muted); cursor: pointer; flex-shrink: 0; }
  .target-strip { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12.5px; color: var(--sam-muted); padding: 8px 12px; border-radius: 10px; background: rgba(255, 255, 255, 0.03); }
  .mode-tag { font-size: 11px; font-weight: 700; padding: 2px 8px; border-radius: 999px; margin-left: 4px; }
  .mode-tag.batch { background: rgba(48, 209, 88, 0.14); color: var(--sam-green); }
  .mode-tag.single { background: rgba(255, 159, 10, 0.14); color: var(--sam-amber); }
  .warn-strip { padding: 10px 12px; border-radius: 10px; background: rgba(255, 159, 10, 0.12); border: 1px solid rgba(255, 159, 10, 0.4); color: var(--sam-amber); font-size: 12px; }
  .prog-text { color: var(--sam-blue); font-weight: 600; }
  .params-grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; }
  .rename-builder { grid-column: 1 / -1; display: flex; flex-direction: column; gap: 10px; }
  .var-guide, .old-pw-box { padding: 12px; border-radius: 10px; background: rgba(127, 178, 255, 0.06); border: 1px solid rgba(127, 178, 255, 0.24); display: flex; flex-direction: column; gap: 8px; }
  .old-pw-box { background: rgba(255, 159, 10, 0.05); border-color: rgba(255, 159, 10, 0.22); }
  .old-pw-box.highlight-old { background: rgba(255, 159, 10, 0.12); border-color: rgba(255, 159, 10, 0.55); }
  .guide-head { display: flex; justify-content: space-between; align-items: center; gap: 8px; flex-wrap: wrap; font-size: 12px; color: var(--sam-ink); }
  .tiny-btn { height: 26px; padding: 0 10px; border-radius: 6px; border: 1px solid var(--sam-border-strong); background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); font-size: 11px; cursor: pointer; }
  .var-chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .var-chip { display: inline-flex; align-items: center; gap: 6px; padding: 4px 8px; border-radius: 8px; border: 1px solid var(--sam-border-strong); background: rgba(8, 10, 15, 0.85); color: var(--sam-ink); font-size: 11px; cursor: pointer; }
  .var-chip:hover { border-color: var(--sam-blue); background: rgba(127, 178, 255, 0.14); }
  .v-tag { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--sam-blue); font-weight: 600; }
  .v-desc { color: var(--sam-muted); font-size: 10.5px; }
  .guide-note { margin: 0; font-size: 11.5px; color: var(--sam-muted); line-height: 1.45; }
  .guide-note code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; color: var(--sam-blue); font-size: 11px; }
  .per-acc-old { display: flex; flex-direction: column; gap: 6px; max-height: 130px; overflow-y: auto; }
  .old-row { display: flex; align-items: center; gap: 8px; }
  .old-user { min-width: 110px; font-size: 12px; font-weight: 600; color: var(--sam-ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .compact-in { flex: 1; height: 32px; font-size: 12px; }
  .preview-strip { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; padding: 8px 10px; border-radius: 10px; background: rgba(48, 209, 88, 0.08); border: 1px solid rgba(48, 209, 88, 0.28); font-size: 12px; }
  .pv-label { font-weight: 600; color: var(--sam-green); }
  .pv-pills { display: flex; flex-wrap: wrap; gap: 6px; flex: 1; }
  .pv-pill { padding: 2px 8px; border-radius: 6px; background: rgba(8, 10, 15, 0.75); border: 1px solid var(--sam-border); color: var(--sam-ink); font-size: 11.5px; }
  .len-pill { font-size: 11px; font-weight: 700; padding: 2px 8px; border-radius: 999px; background: rgba(48, 209, 88, 0.18); color: var(--sam-green); }
  .len-pill.bad { background: rgba(255, 159, 10, 0.2); color: var(--sam-amber); }
  .input { height: 38px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--sam-border-strong); background: var(--sam-bg); color: var(--sam-ink); font-size: 13px; }
  .chk { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--sam-muted); }
  .progress-track { height: 6px; border-radius: 99px; background: rgba(255, 255, 255, 0.08); overflow: hidden; }
  .progress-fill { height: 100%; background: linear-gradient(90deg, var(--sam-blue), var(--sam-green)); transition: width 0.2s ease; }

  .stats-bar { display: flex; flex-wrap: wrap; gap: 6px; }
  .stat-chip { height: 28px; padding: 0 10px; border-radius: 999px; border: 1px solid var(--sam-border); background: rgba(255, 255, 255, 0.04); color: var(--sam-muted); font-size: 11.5px; font-weight: 600; cursor: pointer; }
  .stat-chip.active { border-color: var(--sam-blue); background: rgba(127, 178, 255, 0.16); color: var(--sam-ink); }
  .stat-chip.ok.active { border-color: var(--sam-green); background: rgba(48, 209, 88, 0.16); color: var(--sam-green); }
  .stat-chip.warn.active { border-color: var(--sam-amber); background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }
  .stat-chip.bad.active { border-color: var(--sam-red); background: rgba(255, 69, 58, 0.16); color: var(--sam-red); }

  .results-box { flex: 1; min-height: 150px; max-height: 320px; overflow-y: auto; border: 1px solid var(--sam-border); border-radius: 12px; background: #080a0f; padding: 12px; display: flex; flex-direction: column; gap: 8px; }
  .empty-msg { color: var(--sam-dim); font-size: 13px; text-align: center; padding: 36px 12px; }
  .res-row { display: flex; gap: 12px; padding: 10px 12px; border-radius: 10px; background: rgba(255, 255, 255, 0.03); border: 1px solid var(--sam-border); }
  .headshot { width: 58px; height: 58px; border-radius: 10px; object-fit: cover; border: 1px solid var(--sam-border); }
  .res-main { flex: 1; min-width: 0; display: flex; flex-direction: column; gap: 4px; }
  .res-top { display: flex; justify-content: space-between; align-items: center; gap: 8px; font-size: 13px; }
  .mail-line { font-size: 12.5px; font-weight: 600; color: var(--sam-blue); word-break: break-all; }
  .st-pill { font-size: 10.5px; font-weight: 700; padding: 2px 8px; border-radius: 999px; flex-shrink: 0; }
  .st-pill.success { background: rgba(48, 209, 88, 0.16); color: var(--sam-green); }
  .st-pill.warning, .st-pill.challenge { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }
  .st-pill.failed { background: rgba(255, 69, 58, 0.16); color: var(--sam-red); }
  .st-pill.cancelled { background: rgba(255, 255, 255, 0.08); color: var(--sam-muted); }
  .res-detail { margin: 0; font-size: 12.5px; color: var(--sam-muted); word-break: break-word; }
  .res-link { font-size: 11.5px; color: var(--sam-blue); word-break: break-all; }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }
  .foot { display: flex; justify-content: space-between; align-items: center; gap: 10px; }
  .foot-right { display: flex; gap: 8px; flex-wrap: wrap; }
  .btn { height: 36px; padding: 0 14px; border-radius: 10px; border: 1px solid var(--sam-border); font-size: 13px; font-weight: 600; cursor: pointer; }
  .btn:disabled { opacity: 0.45; cursor: not-allowed; }
  .btn.primary { background: var(--sam-blue); color: #050608; border: none; }
  .btn.ghost { background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); }
  .btn.warn-btn { background: rgba(255, 159, 10, 0.16); border-color: rgba(255, 159, 10, 0.45); color: var(--sam-amber); }
  .btn.danger { background: rgba(255, 69, 58, 0.16); border-color: rgba(255, 69, 58, 0.45); color: var(--sam-red); }

  @media (max-width: 820px) {
    .backdrop { padding: 8px; }
    .dialog { max-height: 92dvh; padding: 14px; border-radius: 18px; overflow-y: auto; -webkit-overflow-scrolling: touch; gap: 10px; }
    .params-grid { grid-template-columns: 1fr; }
    .old-row { flex-direction: column; align-items: stretch; gap: 4px; }
    .results-box { max-height: 260px; padding: 10px; }
    .foot { flex-direction: column; align-items: stretch; gap: 8px; }
    .foot-right { width: 100%; justify-content: stretch; }
    .foot .btn { flex: 1; min-height: 42px; }
  }
</style>
