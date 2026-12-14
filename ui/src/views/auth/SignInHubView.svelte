<!--
  Dedicated Sign In & Import workspace tab redesigned from scratch with 5 clean authentication and migration flows.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-14): Collapse multi-column auth grids to single column below 820px for clean mobile usability without horizontal overflow.
  - 1.0.3 (2026-12-14): Filter Outbound Quick Login and Browser account selectors strictly to authenticated live accounts with valid cookies.
  - 1.0.2 (2026-12-14): Prevent overlapping Quick Login poll/redemption races and surface redemption errors directly in UI and toast instead of silently swallowing failures.
  - 1.0.1 (2026-12-14): Wire official Roblox Quick Login QR PNG, live 2.5s auto-polling + AuthToken cookie redemption, Cancel cleanup, and VietnamLoginGuard modal support on Quick Login.
  - 1.0.0 (2026-12-13): Initial dedicated SignInHubView with Password+2FA, Cookie, 2-Way Quick Login, Browser+CRX Extensions, and Bulk/Legacy Migration.
-->
<script lang="ts">
  import { onDestroy } from 'svelte';
  import { samApi } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { isAccountOperational } from '../../lib/utils/clipboard';

  let liveAccounts = $derived(appStore.accounts.filter(isAccountOperational));

  type SignInMethod = 'credentials' | 'cookie' | 'quicklogin' | 'browser' | 'migrate';
  let activeMethod = $state<SignInMethod>('credentials');

  // Credentials form
  let username = $state('');
  let password = $state('');
  let totpSecret = $state('');
  let credGroup = $state('001 Main');
  let savePassword = $state(true);
  let busy = $state(false);

  // Cookie form
  let rawCookie = $state('');
  let cookieAlias = $state('');
  let cookieGroup = $state('002 Cookies');

  // Quick Login
  let inboundCode = $state('');
  let inboundExpires = $state('');
  let inboundQrB64 = $state<string | null>(null);
  let inboundStatusText = $state('');
  let inboundErrorText = $state('');
  let inboundPollTimer: ReturnType<typeof setInterval> | null = null;
  let inboundPollBusy = false;
  let outboundCode = $state('');
  let outboundAccountId = $state('');

  onDestroy(() => {
    stopQuickLoginPolling(true);
  });

  function stopQuickLoginPolling(cancelOnServer = false) {
    if (inboundPollTimer) {
      clearInterval(inboundPollTimer);
      inboundPollTimer = null;
    }
    if (cancelOnServer && inboundCode) {
      void samApi.authCancelQuickLogin();
    }
  }

  // Browser & Extensions
  let browserAccountId = $state('');
  let browserProxyId = $state('');
  let selectedChromium = $state('');

  // Bulk & Migration
  let bulkLines = $state('');
  let bulkGroup = $state('001 Main');
  let ramPath = $state('');
  let ramPassword = $state('');
  let bundleAccPath = $state('');
  let bundleProxPath = $state('');

  async function ensureUnlocked(): Promise<boolean> {
    if (appStore.vaultStatus.unlocked) return true;
    const res = await samApi.vaultUnlockOrCreate();
    if (res.ok && res.data) {
      appStore.vaultStatus = res.data;
      await appStore.refreshAccounts();
      return true;
    }
    appStore.pushToast('warn', 'Unlock your encrypted vault in Accounts Deck first.');
    appStore.activeTab = 'accounts';
    return false;
  }

  async function submitCredentials(overrideTokenId?: string) {
    if (!(await ensureUnlocked())) return;
    if (!username.trim() || !password) {
      appStore.pushToast('warn', 'Enter both username and password.');
      return;
    }
    busy = true;
    const res = await samApi.authLoginCredentials({
      username: username.trim(),
      password,
      totpSecret: totpSecret.trim() || undefined,
      group: credGroup.trim() || undefined,
      savePassword,
      overrideTokenId,
    });
    busy = false;
    if (!res.ok) {
      if (res.error?.code === 'vietnam_region_blocked') {
        const vn = await samApi.authCheckVietnamGuard('password_login');
        if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
          appStore.vietnamAdvisory = vn.data;
          appStore.vietnamPendingCallback = async (tok?: string) => submitCredentials(tok);
          return;
        }
      }
      appStore.pushToast('error', res.error?.message ?? 'Credential login failed.');
      return;
    }
    username = '';
    password = '';
    totpSecret = '';
    await appStore.refreshAccounts();
    appStore.pushToast('success', `Signed in @${res.data?.account.username} (${res.data?.detail}).`);
  }

  async function submitCookie(overrideTokenId?: string) {
    if (!(await ensureUnlocked())) return;
    if (!rawCookie.trim()) {
      appStore.pushToast('warn', 'Paste a .ROBLOSECURITY cookie first.');
      return;
    }
    busy = true;
    const res = await samApi.authLoginCookie({
      cookie: rawCookie.trim(),
      alias: cookieAlias.trim() || undefined,
      group: cookieGroup.trim() || undefined,
      overrideTokenId,
    });
    busy = false;
    if (!res.ok) {
      if (res.error?.code === 'vietnam_region_blocked') {
        const vn = await samApi.authCheckVietnamGuard('cookie_import_or_validate');
        if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
          appStore.vietnamAdvisory = vn.data;
          appStore.vietnamPendingCallback = async (tok?: string) => submitCookie(tok);
          return;
        }
      }
      appStore.pushToast('error', res.error?.message ?? 'Cookie verification failed.');
      return;
    }
    rawCookie = '';
    cookieAlias = '';
    await appStore.refreshAccounts();
    appStore.pushToast('success', `Verified cookie for @${res.data?.account.username}.`);
  }

  async function startInboundQuickLogin(overrideTokenId?: string) {
    if (!(await ensureUnlocked())) return;
    stopQuickLoginPolling(true);
    busy = true;
    const res = await samApi.authStartQuickLogin(overrideTokenId);
    busy = false;
    if (!res.ok || !res.data) {
      if (res.error?.code === 'vietnam_region_blocked') {
        const vn = await samApi.authCheckVietnamGuard('quick_login_inbound');
        if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
          appStore.vietnamAdvisory = vn.data;
          appStore.vietnamPendingCallback = async (tok?: string) => startInboundQuickLogin(tok);
          return;
        }
      }
      appStore.pushToast('error', res.error?.message ?? 'Failed generating Quick Login QR.');
      return;
    }

    inboundCode = res.data.code;
    inboundExpires = res.data.expiration_time ?? '';
    inboundQrB64 = res.data.qr_png_base64;
    inboundErrorText = '';
    inboundStatusText = 'Scan the official Roblox QR code or enter the code on another device, then tap Confirm…';
    appStore.pushToast('success', `Official Roblox Quick Login QR ready (${res.data.code}).`);

    inboundPollBusy = false;
    inboundPollTimer = setInterval(async () => {
      if (inboundPollBusy) return;
      inboundPollBusy = true;
      try {
        const poll = await samApi.authPollQuickLogin(credGroup, undefined);
        if (!poll.ok || !poll.data) {
          const errMsg = poll.error?.message ?? 'Quick Login redemption failed.';
          inboundErrorText = errMsg;
          inboundStatusText = 'Quick Login could not complete. Click Refresh QR Code to try again.';
          stopQuickLoginPolling(false);
          inboundCode = '';
          inboundQrB64 = null;
          appStore.pushToast('error', errMsg);
          await appStore.refreshLogs();
          return;
        }
        inboundStatusText = poll.data.detail;
        if (poll.data.status === 'Redeemed' && poll.data.account) {
          stopQuickLoginPolling(false);
          inboundCode = '';
          inboundQrB64 = null;
          inboundErrorText = '';
          await Promise.all([appStore.refreshAccounts(), appStore.refreshLogs()]);
          appStore.pushToast('success', `Quick Login signed in @${poll.data.account.username} and saved to vault!`);
        } else if (poll.data.status === 'Expired' || poll.data.status === 'Cancelled' || poll.data.status === 'Idle') {
          stopQuickLoginPolling(false);
          inboundCode = '';
          inboundQrB64 = null;
        }
      } finally {
        inboundPollBusy = false;
      }
    }, 2500);
  }

  async function cancelInboundQuickLogin() {
    stopQuickLoginPolling(true);
    inboundCode = '';
    inboundQrB64 = null;
    inboundStatusText = 'Quick Login session cancelled.';
  }

  async function approveOutboundQuickLogin(overrideTokenId?: string) {
    if (!outboundAccountId || !outboundCode.trim()) {
      appStore.pushToast('warn', 'Choose an authenticated account and enter the 6-char device code.');
      return;
    }
    busy = true;
    const res = await samApi.authApproveQuickLogin(outboundAccountId, outboundCode.trim(), overrideTokenId);
    busy = false;
    if (res.ok) {
      outboundCode = '';
      appStore.pushToast('success', res.data ?? 'Device Quick Login code approved.');
    } else {
      if (res.error?.code === 'vietnam_region_blocked') {
        const vn = await samApi.authCheckVietnamGuard('quick_login_outbound');
        if (vn.ok && vn.data?.verdict === 'vietnam_warning') {
          appStore.vietnamAdvisory = vn.data;
          appStore.vietnamPendingCallback = async (tok?: string) => approveOutboundQuickLogin(tok);
          return;
        }
      }
      appStore.pushToast('error', res.error?.message ?? 'Failed approving Quick Login code.');
    }
  }

  async function launchNativeWebview(overrideTokenId?: string) {
    if (!(await ensureUnlocked())) return;
    const targetId = browserAccountId || appStore.accounts[0]?.account_id || crypto.randomUUID();
    const res = await samApi.authOpenIsolatedWebview(
      targetId,
      'https://www.roblox.com/login',
      browserProxyId || undefined,
      overrideTokenId,
    );
    if (!res.ok) {
      appStore.pushToast('error', res.error?.message ?? 'Failed opening isolated WebView.');
      return;
    }
    const payload = res.data as { status?: string; advisory?: typeof appStore.vietnamAdvisory } | null;
    if (payload?.status === 'vietnam_warning' && payload.advisory) {
      appStore.vietnamAdvisory = payload.advisory;
      appStore.vietnamPendingCallback = async (tok?: string) => launchNativeWebview(tok);
      return;
    }
    appStore.pushToast('success', 'Opened isolated native WebView login window.');
  }

  async function launchExternalBrowser() {
    const targetId = browserAccountId || appStore.accounts[0]?.account_id || crypto.randomUUID();
    const res = await samApi.authLaunchExternalChromium(targetId, selectedChromium || undefined);
    if (res.ok) {
      appStore.pushToast('success', `Launched isolated external Chromium (PID ${res.data}).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed launching external browser.');
    }
  }

  async function syncExtensionsNow() {
    const res = await samApi.authSyncExtensionsFolder();
    if (res.ok && res.data) {
      appStore.pushToast(
        'success',
        `Extensions synced: ${res.data.active_dirs.length} active (${res.data.unpacked_count} unpacked, ${res.data.removed_count} cleaned).`,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Extension sync failed.');
    }
  }

  async function importBulk() {
    if (!(await ensureUnlocked())) return;
    if (!bulkLines.trim()) return;
    const res = await samApi.vaultAddAccountsBulk(bulkLines, bulkGroup);
    if (res.ok && res.data !== null) {
      bulkLines = '';
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Imported ${res.data} account(s) into encrypted vault.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Bulk import failed.');
    }
  }

  async function importLegacyRam() {
    if (!(await ensureUnlocked())) return;
    if (!ramPath.trim()) return;
    const res = await samApi.vaultImportLegacyRam(ramPath.trim(), ramPassword || undefined);
    if (res.ok && res.data !== null) {
      ramPath = '';
      ramPassword = '';
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Migrated ${res.data} legacy AccountData.json account(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Legacy migration failed.');
    }
  }

  async function importExternalBundle() {
    if (!(await ensureUnlocked())) return;
    if (!bundleAccPath.trim()) return;
    const res = await samApi.vaultImportExternalBundle(
      bundleAccPath.trim(),
      bundleProxPath.trim() || undefined,
    );
    if (res.ok && res.data) {
      bundleAccPath = '';
      bundleProxPath = '';
      await Promise.all([appStore.refreshAccounts(), appStore.refreshProxies()]);
      appStore.pushToast('success', `Imported ${res.data[0]} account(s) and ${res.data[1]} proxy profile(s).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'JSON bundle import failed.');
    }
  }
</script>

<section class="signin-shell">
  <header class="hero-bar">
    <div>
      <h1>Sign In &amp; Account Onboarding</h1>
      <p>Every sign-in flow is protected by Vietnam Region Login Guard, per-account ProxyRouter, and encrypted vault persistence.</p>
    </div>
    <span class="guard-badge">Vietnam Login Guard: Active</span>
  </header>

  <div class="method-tabs" role="tablist">
    <button type="button" class:active={activeMethod === 'credentials'} onclick={() => (activeMethod = 'credentials')}>
      Username &amp; Password
    </button>
    <button type="button" class:active={activeMethod === 'cookie'} onclick={() => (activeMethod = 'cookie')}>
      Cookie Sign-In
    </button>
    <button type="button" class:active={activeMethod === 'quicklogin'} onclick={() => (activeMethod = 'quicklogin')}>
      Quick Login (2-Way)
    </button>
    <button type="button" class:active={activeMethod === 'browser'} onclick={() => (activeMethod = 'browser')}>
      Browser &amp; Extensions
    </button>
    <button type="button" class:active={activeMethod === 'migrate'} onclick={() => (activeMethod = 'migrate')}>
      Bulk Paste &amp; Migration
    </button>
  </div>

  <div class="workspace-card">
    {#if activeMethod === 'credentials'}
      <div class="panel-grid">
        <div class="form-col">
          <h2>Sign In With Username &amp; Password</h2>
          <p class="sub">Supports automatic RFC 6238 TOTP / static 6-digit 2FA solving and enables password-dependent tools such as Copy Password and Change Password.</p>
          <label class="field-label">
            <span>Username</span>
            <input class="input" type="text" bind:value={username} placeholder="Roblox username" />
          </label>
          <label class="field-label">
            <span>Password</span>
            <input class="input" type="password" bind:value={password} placeholder="Account password" />
          </label>
          <div class="two-col">
            <label class="field-label">
              <span>2FA TOTP Secret or 6-Digit Code (Optional)</span>
              <input class="input" type="text" bind:value={totpSecret} placeholder="JBSW Y3DP… or 123456" />
            </label>
            <label class="field-label">
              <span>Target Group</span>
              <input class="input" type="text" bind:value={credGroup} placeholder="001 Main" />
            </label>
          </div>
          <label class="check-row">
            <input type="checkbox" bind:checked={savePassword} />
            <span>Store password inside encrypted vault (required for Copy Password &amp; auto cookie recovery)</span>
          </label>
          <button type="button" class="btn primary" disabled={busy} onclick={() => submitCredentials()}>
            {busy ? 'Authenticating…' : 'Sign In & Save to Vault'}
          </button>
        </div>
        <aside class="info-col">
          <h3>Credential Security</h3>
          <ul>
            <li>Encrypted immediately inside <code>vault.samv</code> (AES-256-GCM).</li>
            <li>Zeroized from RAM on drop; never printed to logs.</li>
            <li>Automatically recovers expired cookies if 401 occurs later.</li>
          </ul>
        </aside>
      </div>

    {:else if activeMethod === 'cookie'}
      <div class="panel-grid">
        <div class="form-col">
          <h2>Validate &amp; Add .ROBLOSECURITY Cookie</h2>
          <p class="sub">Instantly verifies user profile and ban status via Roblox API without touching a browser.</p>
          <label class="field-label">
            <span>.ROBLOSECURITY Token</span>
            <textarea class="area" rows="4" bind:value={rawCookie} placeholder="_|WARNING:-DO-NOT-SHARE-THIS..."></textarea>
          </label>
          <div class="two-col">
            <label class="field-label">
              <span>Optional Alias</span>
              <input class="input" type="text" bind:value={cookieAlias} placeholder="Short label (max 50 chars)" />
            </label>
            <label class="field-label">
              <span>Target Group</span>
              <input class="input" type="text" bind:value={cookieGroup} placeholder="002 Cookies" />
            </label>
          </div>
          <button type="button" class="btn primary" disabled={busy} onclick={() => submitCookie()}>
            {busy ? 'Validating Cookie…' : 'Verify & Add Account'}
          </button>
        </div>
        <aside class="info-col warn">
          <h3>Cookie Login Notice</h3>
          <p>Accounts signed in with a Cookie do not have a stored password. Password-dependent tools (Copy Password, Copy User:Pass, Change Password) will log a WARN entry and show a reminder popup if invoked on this account.</p>
        </aside>
      </div>

    {:else if activeMethod === 'quicklogin'}
      <div class="split-cards">
        <div class="sub-card">
          <h2>Inbound Quick Login (Official Roblox QR)</h2>
          <p class="sub">Fetches Roblox's live QR code from <code>apis.roblox.com/auth-token-service</code>, polls approval automatically, and redeems a real <code>.ROBLOSECURITY</code> cookie via <code>auth.roblox.com/v2/login</code>.</p>
          <div class="btn-row">
            <button type="button" class="btn primary" disabled={busy} onclick={() => startInboundQuickLogin()}>
              {inboundCode ? 'Refresh QR Code' : 'Generate Official Roblox QR'}
            </button>
            {#if inboundCode}
              <button type="button" class="btn ghost" onclick={cancelInboundQuickLogin}>Cancel</button>
            {/if}
          </div>
          {#if inboundCode}
            <div class="code-box">
              {#if inboundQrB64}
                <img class="qr-img" src="data:image/png;base64,{inboundQrB64}" alt="Official Roblox Quick Login QR" />
              {/if}
              <span class="big-code">{inboundCode}</span>
              {#if inboundStatusText}<span class="exp">{inboundStatusText}</span>{/if}
              {#if inboundExpires}<span class="exp">Expires: {inboundExpires}</span>{/if}
            </div>
          {:else if inboundErrorText}
            <div class="code-box err-box">
              <span class="exp err-txt">{inboundErrorText}</span>
            </div>
          {:else if inboundStatusText}
            <div class="code-box">
              <span class="exp">{inboundStatusText}</span>
            </div>
          {/if}
        </div>

        <div class="sub-card">
          <h2>Outbound Approval (Sign Into Another Device)</h2>
          <p class="sub">Approve a Quick Login code shown on Console, TV, or another PC using an account already in SAM (executes Roblox <code>enterCode</code> then <code>validateCode</code>).</p>
          <select class="input" bind:value={outboundAccountId}>
            <option value="">Select authenticated account…</option>
            {#each liveAccounts as acc}
              <option value={acc.account_id}>@{acc.username}</option>
            {/each}
          </select>
          <input class="input" type="text" bind:value={outboundCode} placeholder="Enter 6-character code (e.g. ABC123)" />
          <button type="button" class="btn ghost" disabled={busy} onclick={() => approveOutboundQuickLogin()}>
            Approve Device Code
          </button>
        </div>
      </div>

    {:else if activeMethod === 'browser'}
      <div class="split-cards">
        <div class="sub-card">
          <h2>Isolated Native WebView Login</h2>
          <p class="sub">Each account gets a completely isolated cookie directory + optional per-account SOCKS5/HTTP loopback proxy relay.</p>
          <select class="input" bind:value={browserAccountId}>
            <option value="">Fresh temporary profile / New account</option>
            {#each liveAccounts as acc}
              <option value={acc.account_id}>@{acc.username}</option>
            {/each}
          </select>
          <select class="input" bind:value={browserProxyId}>
            <option value="">Direct Connection (Vietnam Guard Checked)</option>
            {#each appStore.proxies as p}
              <option value={p.id}>{p.name} ({p.country_code ?? '??'} — {p.display_endpoint})</option>
            {/each}
          </select>
          <button type="button" class="btn primary" onclick={() => launchNativeWebview()}>
            Open Isolated Native Browser
          </button>
        </div>

        <div class="sub-card">
          <h2>External Chromium &amp; CRX2/CRX3 Extension Sync</h2>
          <p class="sub">Launch Chrome, Edge, or Brave with isolated <code>--user-data-dir</code> and 1-to-1 synced extensions from <code>SAMData/Extensions/</code> (syncs storage safely only after browser exit).</p>
          <select class="input" bind:value={selectedChromium}>
            <option value="">Auto-detect installed Chrome / Edge / Brave ({appStore.externalBrowsers.length} found)</option>
            {#each appStore.externalBrowsers as b}
              <option value={b}>{b}</option>
            {/each}
          </select>
          <div class="btn-row">
            <button type="button" class="btn primary" onclick={launchExternalBrowser}>Launch External Browser</button>
            <button type="button" class="btn ghost" onclick={syncExtensionsNow}>Sync Extensions Folder</button>
          </div>
        </div>
      </div>

    {:else}
      <div class="split-cards">
        <div class="sub-card">
          <h2>Multi-Format Bulk Paste</h2>
          <p class="sub">Automatically recognizes <code>user:pass</code>, <code>user:pass:totp</code>, <code>user:cookie</code>, and raw cookies (1 per line).</p>
          <input class="input" type="text" bind:value={bulkGroup} placeholder="Group (e.g. 001 Main)" />
          <textarea class="area" rows="5" bind:value={bulkLines} placeholder="Paste lines here…"></textarea>
          <button type="button" class="btn primary" onclick={importBulk}>Parse &amp; Save Accounts</button>
        </div>

        <div class="sub-card">
          <h2>1-Click Legacy Migration</h2>
          <p class="sub">Import <code>AccountData.json</code> (Password SHA-512+Argon2+XSalsa20, Windows DPAPI 56B entropy, or Plain) or JSON bundles.</p>
          <input class="input" type="text" bind:value={ramPath} placeholder="Path to legacy AccountData.json" />
          <input class="input" type="password" bind:value={ramPassword} placeholder="Legacy password (leave blank for DPAPI / Plain)" />
          <button type="button" class="btn ghost" onclick={importLegacyRam}>Import Legacy AccountData.json</button>

          <div class="divider"></div>
          <input class="input" type="text" bind:value={bundleAccPath} placeholder="Path to external accounts.json" />
          <input class="input" type="text" bind:value={bundleProxPath} placeholder="Optional path to proxies.json" />
          <button type="button" class="btn ghost" onclick={importExternalBundle}>Import External JSON Bundle</button>
        </div>
      </div>
    {/if}
  </div>
</section>

<style>
  .signin-shell {
    height: 100%;
    padding: 24px 28px;
    display: flex;
    flex-direction: column;
    gap: 18px;
    overflow-y: auto;
  }

  .hero-bar {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 16px;
  }
  .hero-bar h1 { margin: 0 0 4px; font-size: 22px; letter-spacing: -0.02em; }
  .hero-bar p { margin: 0; color: var(--sam-muted); font-size: 13px; }

  .guard-badge {
    padding: 6px 12px;
    border-radius: var(--sam-radius-pill);
    background: rgba(48, 209, 88, 0.12);
    border: 1px solid rgba(48, 209, 88, 0.35);
    color: var(--sam-green);
    font-size: 11.5px;
    font-weight: 600;
    white-space: nowrap;
  }

  .method-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 8px;
  }

  .method-tabs button {
    height: 36px;
    padding: 0 16px;
    border-radius: 12px;
    border: 1px solid var(--sam-border);
    background: var(--sam-surface);
    color: var(--sam-muted);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    transition: all 0.15s ease;
  }

  .method-tabs button:hover { color: var(--sam-ink); border-color: var(--sam-border-strong); }
  .method-tabs button.active {
    background: rgba(127, 178, 255, 0.16);
    border-color: rgba(127, 178, 255, 0.45);
    color: var(--sam-ink);
  }

  .workspace-card {
    background: var(--sam-surface);
    border: 1px solid var(--sam-border-strong);
    border-radius: 22px;
    padding: 24px;
  }

  .panel-grid {
    display: grid;
    grid-template-columns: 1.5fr 1fr;
    gap: 24px;
    align-items: start;
  }

  .split-cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(320px, 1fr));
    gap: 20px;
  }

  .form-col, .sub-card {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .sub-card {
    padding: 18px;
    border-radius: 16px;
    background: rgba(255, 255, 255, 0.02);
    border: 1px solid var(--sam-border);
  }

  h2 { margin: 0; font-size: 16px; }
  .sub { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.5; }

  .field-label {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
    color: var(--sam-muted);
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }

  .input, .area {
    width: 100%;
    padding: 10px 12px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    background: #08090e;
    color: var(--sam-ink);
    font-size: 13px;
    outline: none;
  }
  .input:focus, .area:focus { border-color: var(--sam-blue); }

  .check-row {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12.5px;
    color: var(--sam-muted);
    cursor: pointer;
  }

  .info-col {
    padding: 18px;
    border-radius: 16px;
    background: rgba(127, 178, 255, 0.06);
    border: 1px solid rgba(127, 178, 255, 0.22);
  }
  .info-col.warn {
    background: rgba(255, 159, 10, 0.08);
    border-color: rgba(255, 159, 10, 0.32);
  }
  .info-col h3 { margin: 0 0 8px; font-size: 14px; }
  .info-col p, .info-col li { font-size: 12.5px; color: var(--sam-muted); line-height: 1.55; }
  .info-col ul { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 6px; }

  .code-box {
    padding: 18px;
    border-radius: 14px;
    background: #08090e;
    border: 1px solid rgba(127, 178, 255, 0.35);
    text-align: center;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .big-code { font-size: 28px; font-weight: 800; letter-spacing: 0.18em; color: var(--sam-blue); }
  .qr-img { width: 176px; height: 176px; border-radius: 12px; background: #ffffff; padding: 8px; object-fit: contain; margin: 0 auto 6px; }
  .exp { font-size: 11.5px; color: var(--sam-dim); }
  .err-box { border-color: rgba(255, 69, 58, 0.45); background: rgba(255, 69, 58, 0.08); }
  .err-txt { color: var(--sam-red); }

  .btn-row { display: flex; gap: 8px; flex-wrap: wrap; }
  .divider { height: 1px; background: var(--sam-border); margin: 4px 0; }

  .btn {
    height: 38px;
    padding: 0 18px;
    border-radius: 12px;
    border: 1px solid var(--sam-border-strong);
    font-size: 13px;
    font-weight: 600;
    cursor: pointer;
    align-self: flex-start;
  }
  .btn.primary {
    background: linear-gradient(135deg, var(--sam-blue), var(--sam-purple));
    color: #050608;
    border: none;
  }
  .btn.ghost { background: rgba(255, 255, 255, 0.06); color: var(--sam-ink); }
  code { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 11.5px; color: var(--sam-blue); }

  @media (max-width: 820px) {
    .signin-shell { padding: 14px 12px 24px; gap: 14px; }
    .hero-bar { flex-direction: column; gap: 8px; }
    .hero-bar h1 { font-size: 19px; }
    .workspace-card { padding: 14px; border-radius: 16px; }
    .panel-grid, .split-cards, .two-col { grid-template-columns: 1fr; gap: 14px; }
    .method-tabs button { padding: 0 12px; font-size: 12px; height: 34px; }
    .btn { width: 100%; align-self: stretch; text-align: center; }
    .big-code { font-size: 22px; }
  }
</style>
