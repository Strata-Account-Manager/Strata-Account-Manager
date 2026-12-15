<!--
  SAM Debug Lab — Distinct opt-in interactive diagnostic & testing console for all 5 OSes.
  Provides safe Snapshot/Restore, Account Live <-> Die State Simulator + Round-Trip Invariant
  Verifier, Fast Unpair / Remote Disconnect Simulator, 7-Method 2FA Modal Stress Tester,
  Full Non-Destructive Diagnostics Runner, and Live Viewport / IPC Telemetry.
  @version 1.0.2
  Changelog:
  - 1.0.2 (2026-12-15): Use theme-aware surface and background tokens inside DebugLabView benches and report boxes for Clean Light compatibility.
  - 1.0.1 (2026-12-15): Reload cleanly to standard mode on Exit Debug Mode and note the cross-OS !debugmode activemode/deactivemode credential trigger.
  - 1.0.0 (2026-12-15): Initial SAM Debug Lab interactive diagnostic view for Desktop, iOS, and Android.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import {
    ipcTelemetrySamples,
    samApi,
    type AccountHealthStatus,
    type AccountLoginSource,
    type LiveDieRoundTripReportDto,
  } from '../../lib/api/tauri-client';
  import { appStore } from '../../lib/stores/app-state.svelte';
  import { accountDotClass, isAccountOperational } from '../../lib/utils/clipboard';
  import { deviceProfile } from '../../mobile/device-profile.svelte';

  let selectedAccId = $state('');
  let roundTripReport = $state<LiveDieRoundTripReportDto | null>(null);
  let unpairTimingMs = $state<number | null>(null);
  let diagResults = $state<Array<{ name: string; pass: boolean; ms: number; detail: string }>>([]);
  let layoutAudit = $state<{ vw: number; vh: number; overflow: boolean; clipped: number; domNodes: number } | null>(null);
  let busy = $state(false);
  let telemetryTick = $state(0);

  const targetAccount = $derived(
    appStore.accounts.find((a) => a.account_id === selectedAccId) ?? appStore.accounts[0] ?? null,
  );

  const liveMatrix = $derived.by(() => {
    const acc = targetAccount;
    if (!acc) return null;
    const live = isAccountOperational(acc);
    const isUserPassWithPw = acc.login_source === 'user_pass' && acc.has_password;
    return {
      live,
      dot: accountDotClass(acc),
      openBrowserRoute: live ? '/home (Live Session)' : '/login (Auto-Capture & Close)',
      copyUsername: 'ALLOWED',
      copyPassword: isUserPassWithPw ? 'ALLOWED' : 'WARN + POPUP',
      copyUserPass: isUserPassWithPw ? 'ALLOWED' : 'WARN + POPUP',
      copyFull: live && isUserPassWithPw ? 'ALLOWED' : 'WARN + POPUP',
      joinGame: live ? 'UNLOCKED' : 'LOCKED',
      liveTools: live ? '25 / 25 UNLOCKED' : '5 LOCAL/CHECK ONLY',
    };
  });

  onMount(() => {
    void appStore.refreshDebugStatus();
    if (appStore.accounts.length > 0 && !selectedAccId) {
      selectedAccId = appStore.accounts[0].account_id;
    }
    const iv = setInterval(() => {
      telemetryTick += 1;
    }, 1500);
    return () => clearInterval(iv);
  });

  async function takeSnapshot() {
    const res = await samApi.debugSnapshotVault();
    if (res.ok) {
      await appStore.refreshDebugStatus();
      appStore.pushToast('success', `Vault snapshot saved (${res.data} accounts). Safe to run mutations.`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Snapshot failed.');
    }
  }

  async function restoreSnapshot() {
    const ok = await appStore.requestConfirm({
      title: 'Restore Vault Snapshot?',
      message: `Roll back vault to the captured snapshot (${appStore.debugSnapshotCount} accounts)?`,
      confirmLabel: 'Restore Snapshot',
      tone: 'warn',
    });
    if (!ok) return;
    const res = await samApi.debugRestoreVault();
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('success', `Restored vault snapshot (${res.data} accounts).`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Restore failed.');
    }
  }

  async function forceStatus(status: AccountHealthStatus, ensureDummyCookie = false) {
    if (!targetAccount) return;
    busy = true;
    const res = await samApi.debugSetAccountState({
      accountId: targetAccount.account_id,
      status,
      ensureDummyCookie,
    });
    busy = false;
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('info', `@${targetAccount.username} -> ${status}`);
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Failed mutating status.');
    }
  }

  async function forceAging(days: number) {
    if (!targetAccount) return;
    const res = await samApi.debugSetAccountState({
      accountId: targetAccount.account_id,
      status: targetAccount.status,
      agingDays: days,
    });
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('info', `@${targetAccount.username} cookie age simulated: ${days}d`);
    }
  }

  async function forceLoginSource(src: AccountLoginSource) {
    if (!targetAccount) return;
    const res = await samApi.debugSetAccountState({
      accountId: targetAccount.account_id,
      status: targetAccount.status,
      loginSource: src,
    });
    if (res.ok) {
      await appStore.refreshAccounts();
      appStore.pushToast('info', `@${targetAccount.username} login_source -> ${src}`);
    }
  }

  async function runRoundTrip() {
    if (!targetAccount) return;
    busy = true;
    const res = await samApi.debugRunLiveDieRoundtrip(targetAccount.account_id);
    busy = false;
    if (res.ok && res.data) {
      roundTripReport = res.data;
      await appStore.refreshAccounts();
      appStore.pushToast(
        res.data.all_passed ? 'success' : 'error',
        res.data.all_passed
          ? `Live <-> Die round-trip PASSED (5/5) for @${res.data.username}`
          : `Live <-> Die round-trip had failures for @${res.data.username}`,
      );
    } else {
      appStore.pushToast('error', res.error?.message ?? 'Round-trip test failed.');
    }
  }

  async function injectMockPeer(disconnectedByRemote: boolean) {
    const label = disconnectedByRemote ? '[DEBUG] Remote-PC' : '[DEBUG] Mock-Phone';
    const res = await samApi.debugInjectMockPeer(label, !disconnectedByRemote, disconnectedByRemote);
    if (res.ok) {
      await appStore.refreshSyncBadgeCount();
      appStore.pushToast(
        disconnectedByRemote ? 'warn' : 'success',
        disconnectedByRemote
          ? `Injected DisconnectedByPeer card ("${label}") — open Device Sync to test confirmation!`
          : `Injected active mock peer "${label}".`,
      );
    }
  }

  async function benchmarkFastUnpair() {
    busy = true;
    const inj = await samApi.debugInjectMockPeer('[DEBUG] SpeedTest-Peer', true, false);
    if (!inj.ok || !inj.data) {
      busy = false;
      appStore.pushToast('error', 'Failed injecting speed-test peer.');
      return;
    }
    const t0 = performance.now();
    const unp = await samApi.syncUnpairDevice(inj.data.session_id);
    const elapsed = Math.round((performance.now() - t0) * 10) / 10;
    busy = false;
    unpairTimingMs = elapsed;
    await appStore.refreshSyncBadgeCount();
    appStore.pushToast(
      unp.ok && elapsed < 500 ? 'success' : 'warn',
      `Fast Unpair completed in ${elapsed} ms (was ~30,000 ms).`,
    );
  }

  async function clearMockPeers() {
    const res = await samApi.debugClearMockPeers();
    await appStore.refreshSyncBadgeCount();
    if (res.ok) appStore.pushToast('info', `Cleared ${res.data ?? 0} debug mock peer(s).`);
  }

  async function injectMock2fa() {
    const res = await samApi.debugInjectMockChallenge(targetAccount?.account_id);
    if (res.ok) {
      await appStore.refreshChallengeQueue();
      appStore.pushToast('info', 'Injected 7-method 2FA Challenge Modal preview.');
    }
  }

  async function previewConfirmModal() {
    const ok = await appStore.requestConfirm({
      title: 'Debug Confirmation Modal Preview',
      message: 'This verifies native in-app confirmation across Desktop and Mobile bottom sheets.',
      detail: 'No real data will be modified by clicking Confirm.',
      confirmLabel: 'Confirm Preview',
      tone: 'warn',
    });
    appStore.pushToast('info', ok ? 'Confirm Modal returned: ACCEPTED' : 'Confirm Modal returned: CANCELLED');
  }

  function runViewportAudit() {
    const vw = window.innerWidth;
    const vh = window.innerHeight;
    const overflow = document.documentElement.scrollWidth > vw + 2;
    let clipped = 0;
    for (const el of document.querySelectorAll('section, article, button, input, select')) {
      const r = el.getBoundingClientRect();
      if (r.width > 0 && r.height > 0 && r.right > vw + 4) clipped += 1;
    }
    layoutAudit = { vw, vh, overflow, clipped, domNodes: document.querySelectorAll('*').length };
  }

  async function runDiagnostics() {
    busy = true;
    const out: Array<{ name: string; pass: boolean; ms: number; detail: string }> = [];
    const probe = async (name: string, fn: () => Promise<{ ok: boolean; detail: string }>) => {
      const t0 = performance.now();
      try {
        const r = await fn();
        out.push({ name, pass: r.ok, ms: Math.round((performance.now() - t0) * 10) / 10, detail: r.detail });
      } catch (e) {
        out.push({ name, pass: false, ms: Math.round((performance.now() - t0) * 10) / 10, detail: String(e) });
      }
    };

    await probe('Vault Status', async () => {
      const r = await samApi.vaultStatus();
      return { ok: Boolean(r.ok), detail: `unlocked=${r.data?.unlocked}, accounts=${r.data?.account_count}` };
    });
    await probe('25-Tool Catalog', async () => {
      const r = await samApi.toolsListCatalog();
      return { ok: Boolean(r.ok && r.data?.length === 25), detail: `count=${r.data?.length ?? 0}` };
    });
    await probe('Multi-Device Sync', async () => {
      const r = await samApi.syncGetState();
      return { ok: Boolean(r.ok), detail: `p2p=${r.data?.p2p_ready}, lan=${r.data?.listener_running}, peers=${r.data?.peers.length}` };
    });
    await probe('Proxy Pool', async () => {
      const r = await samApi.proxyListAll();
      return { ok: Boolean(r.ok), detail: `proxies=${r.data?.length ?? 0}` };
    });
    await probe('Android Slots', async () => {
      const r = await samApi.mobileListAndroidSlots();
      return { ok: Boolean(r.ok && (r.data?.length ?? 0) >= 2), detail: `slots=${r.data?.length ?? 0}` };
    });
    await probe('Config Registry', async () => {
      const r = await samApi.systemGetConfigEntries();
      return { ok: Boolean(r.ok && (r.data?.length ?? 0) > 10), detail: `keys=${r.data?.length ?? 0}` };
    });
    await probe('Zero-Leak Audit Scan', async () => {
      const r = await samApi.systemGetRecentAuditLogs();
      const leaks = (r.data ?? []).filter((e) => /WARNING:-DO-NOT-SHARE|\.ROBLOSECURITY=/i.test(e.message));
      return { ok: Boolean(r.ok && leaks.length === 0), detail: `logs=${r.data?.length ?? 0}, leaks=${leaks.length}` };
    });

    runViewportAudit();
    diagResults = out;
    busy = false;
  }

  const recentIpc = $derived.by(() => {
    void telemetryTick;
    return ipcTelemetrySamples.slice(0, 14);
  });
</script>

<section class="debug-lab">
  <header class="lab-banner">
    <div class="banner-left">
      <span class="hazard-pill">DEBUG LAB MODE</span>
      <h1>Interactive Diagnostic &amp; State Lab</h1>
      <p>Distinct debug-only sandbox for testing Live ↔ Die account transitions, 2-way Unpair confirmation, 7-method 2FA modals, and 5-OS performance telemetry.</p>
    </div>
    <div class="banner-actions">
      <button type="button" class="lab-btn cyan" onclick={takeSnapshot}>
        Snapshot Vault ({appStore.accounts.length})
      </button>
      <button type="button" class="lab-btn amber" disabled={!appStore.debugHasSnapshot} onclick={restoreSnapshot}>
        Restore Snapshot ({appStore.debugSnapshotCount})
      </button>
      <button type="button" class="lab-btn danger" onclick={() => appStore.triggerDebugModeReload(false)}>
        Exit Debug Mode &amp; Reload
      </button>
    </div>
  </header>

  <div class="lab-grid">
    <!-- BENCH 1: LIVE <-> DIE SIMULATOR -->
    <article class="bench span-2">
      <div class="bench-head">
        <h2>1. Account Live ↔ Die State Simulator</h2>
        <select class="lab-select" bind:value={selectedAccId} aria-label="Debug target account">
          {#each appStore.accounts as acc (acc.account_id)}
            <option value={acc.account_id}>@{acc.username} ({acc.login_source} • {acc.status})</option>
          {/each}
        </select>
      </div>

      {#if targetAccount && liveMatrix}
        <div class="matrix-grid">
          <div class="metric"><span>Operational</span><strong class:ok={liveMatrix.live} class:bad={!liveMatrix.live}>{liveMatrix.live ? 'LIVE (TRUE)' : 'DIE (FALSE)'}</strong></div>
          <div class="metric"><span>Status Dot</span><strong>{liveMatrix.dot}</strong></div>
          <div class="metric"><span>Open Browser</span><strong>{liveMatrix.openBrowserRoute}</strong></div>
          <div class="metric"><span>Copy Pass / User:Pass</span><strong>{liveMatrix.copyPassword}</strong></div>
          <div class="metric"><span>Copy Full</span><strong>{liveMatrix.copyFull}</strong></div>
          <div class="metric"><span>Tools / Join</span><strong>{liveMatrix.liveTools} • {liveMatrix.joinGame}</strong></div>
        </div>

        <div class="btn-group">
          <button type="button" class="lab-btn green" disabled={busy} onclick={() => forceStatus('valid', true)}>Force Valid (Live)</button>
          <button type="button" class="lab-btn danger" disabled={busy} onclick={() => forceStatus('invalid_credentials')}>Force 401 Die</button>
          <button type="button" class="lab-btn amber" disabled={busy} onclick={() => forceStatus('captcha_required')}>Force CAPTCHA</button>
          <button type="button" class="lab-btn amber" disabled={busy} onclick={() => forceStatus('security_check')}>Force Security Check</button>
          <button type="button" class="lab-btn danger" disabled={busy} onclick={() => forceStatus('banned_temporary')}>Force Temp Ban</button>
          <button type="button" class="lab-btn danger" disabled={busy} onclick={() => forceStatus('banned_permanent')}>Force Perm Ban</button>
          <button type="button" class="lab-btn ghost" disabled={busy} onclick={() => forceStatus('rate_limited')}>Force 429</button>
          <button type="button" class="lab-btn ghost" disabled={busy} onclick={() => forceStatus('error')}>Force Error</button>
        </div>

        <div class="btn-group">
          <button type="button" class="lab-btn ghost" onclick={() => forceAging(0)}>Cookie Age: 0d</button>
          <button type="button" class="lab-btn ghost" onclick={() => forceAging(22)}>Cookie Age: 22d (Warn)</button>
          <button type="button" class="lab-btn ghost" onclick={() => forceAging(33)}>Cookie Age: 33d (Crit)</button>
          <button type="button" class="lab-btn ghost" onclick={() => forceLoginSource('user_pass')}>Source: user_pass</button>
          <button type="button" class="lab-btn ghost" onclick={() => forceLoginSource('cookie')}>Source: cookie</button>
          <button type="button" class="lab-btn cyan" disabled={busy} onclick={runRoundTrip}>
            Run Live ↔ Die Round-Trip Self-Test
          </button>
        </div>

        {#if roundTripReport}
          <div class="report-box">
            <div class="rep-title">
              Round-Trip Verification (@{roundTripReport.username}):
              <strong class:ok={roundTripReport.all_passed} class:bad={!roundTripReport.all_passed}>
                {roundTripReport.all_passed ? 'ALL 5/5 PASSED' : 'FAILED'}
              </strong>
            </div>
            {#each roundTripReport.assertions as a}
              <div class="rep-row">
                <span class:ok={a.passed} class:bad={!a.passed}>{a.passed ? 'PASS' : 'FAIL'}</span>
                <span>{a.label}</span>
                <code>{a.detail}</code>
              </div>
            {/each}
          </div>
        {/if}
      {:else}
        <p class="muted">Unlock vault with at least 1 account to test Live ↔ Die transitions.</p>
      {/if}
    </article>

    <!-- BENCH 2: FAST 2-WAY UNPAIR SIMULATOR -->
    <article class="bench">
      <h2>2. Fast Unpair &amp; Disconnect Protocol Lab</h2>
      <p class="muted">Simulate active peers, remote disconnects (`DisconnectedByPeer`), and benchmark instant &lt;50ms unpair latency on 1 device.</p>
      <div class="btn-col">
        <button type="button" class="lab-btn cyan" onclick={() => injectMockPeer(false)}>Inject Active Mock Peer</button>
        <button type="button" class="lab-btn amber" onclick={() => injectMockPeer(true)}>Simulate Remote Peer Disconnect</button>
        <button type="button" class="lab-btn green" disabled={busy} onclick={benchmarkFastUnpair}>
          Benchmark Fast Unpair Latency {unpairTimingMs !== null ? `(${unpairTimingMs} ms)` : ''}
        </button>
        <div class="btn-group">
          <button type="button" class="lab-btn ghost" onclick={() => (appStore.activeTab = 'remote')}>Open Device Sync</button>
          <button type="button" class="lab-btn danger" onclick={clearMockPeers}>Clear Mock Peers</button>
        </div>
      </div>
    </article>

    <!-- BENCH 3: 7-METHOD 2FA & MODAL STRESS TESTER -->
    <article class="bench">
      <h2>3. 7-Method 2FA &amp; Modal Stress Tester</h2>
      <p class="muted">Trigger native modals &amp; interactive queues to verify Desktop and Mobile bottom-sheet ergonomics.</p>
      <div class="btn-col">
        <button type="button" class="lab-btn cyan" onclick={injectMock2fa}>Inject 7-Method 2FA Challenge Modal</button>
        <button type="button" class="lab-btn amber" onclick={previewConfirmModal}>Preview ConfirmActionModal</button>
        <button
          type="button"
          class="lab-btn ghost"
          onclick={() => {
            appStore.pushToast('info', '[Debug] Info toast');
            appStore.pushToast('success', '[Debug] Success toast');
            appStore.pushToast('warn', '[Debug] Warning toast');
            appStore.pushToast('error', '[Debug] Error toast');
          }}
        >
          Trigger 4-Tone Toast Burst
        </button>
      </div>
    </article>

    <!-- BENCH 4: FULL NON-DESTRUCTIVE DIAGNOSTICS -->
    <article class="bench span-2">
      <div class="bench-head">
        <h2>4. Full Non-Destructive Diagnostics &amp; Layout Auditor</h2>
        <div class="btn-group">
          <button type="button" class="lab-btn cyan" disabled={busy} onclick={runDiagnostics}>
            {busy ? 'Running Probes…' : 'Run All Diagnostics'}
          </button>
          <button type="button" class="lab-btn ghost" onclick={runViewportAudit}>Audit Viewport Only</button>
        </div>
      </div>

      {#if layoutAudit}
        <div class="matrix-grid">
          <div class="metric"><span>OS / Shell</span><strong>{deviceProfile.osPlatform} ({deviceProfile.isMobileShell ? 'Mobile' : deviceProfile.desktopOs})</strong></div>
          <div class="metric"><span>Viewport</span><strong>{layoutAudit.vw}×{layoutAudit.vh} ({deviceProfile.sizeClass})</strong></div>
          <div class="metric"><span>Overflow / Clipped</span><strong class:ok={!layoutAudit.overflow && layoutAudit.clipped === 0} class:bad={layoutAudit.overflow || layoutAudit.clipped > 0}>{layoutAudit.overflow ? 'OVERFLOW' : '0 overflow'} • {layoutAudit.clipped} clipped</strong></div>
          <div class="metric"><span>DOM / Keyboard</span><strong>{layoutAudit.domNodes} nodes • KB={deviceProfile.keyboardOpen ? 'OPEN' : 'CLOSED'}</strong></div>
        </div>
      {/if}

      {#if diagResults.length > 0}
        <div class="report-box">
          {#each diagResults as d}
            <div class="rep-row">
              <span class:ok={d.pass} class:bad={!d.pass}>{d.pass ? 'PASS' : 'FAIL'}</span>
              <span>{d.name} ({d.ms} ms)</span>
              <code>{d.detail}</code>
            </div>
          {/each}
        </div>
      {/if}
    </article>

    <!-- BENCH 5: LIVE IPC & EVENT TELEMETRY -->
    <article class="bench span-2">
      <h2>5. Live IPC Latency &amp; Tauri Event Stream</h2>
      <div class="stream-grid">
        <div class="stream-box">
          <strong>Recent IPC Calls</strong>
          {#if recentIpc.length === 0}
            <p class="muted">Trigger any action to capture IPC latencies.</p>
          {:else}
            {#each recentIpc as s}
              <div class="stream-line">
                <span class:ok={s.ok} class:bad={!s.ok}>{s.ok ? 'OK' : 'ERR'}</span>
                <code>{s.cmd}</code>
                <span class="ms">{s.ms} ms</span>
              </div>
            {/each}
          {/if}
        </div>
        <div class="stream-box">
          <strong>Recent Tauri Events</strong>
          {#if appStore.debugEvents.length === 0}
            <p class="muted">No live events captured yet.</p>
          {:else}
            {#each appStore.debugEvents.slice(0, 14) as ev}
              <div class="stream-line">
                <span class="ts">{ev.at}</span>
                <code>{ev.event}</code>
                <span class="detail-txt">{ev.detail}</span>
              </div>
            {/each}
          {/if}
        </div>
      </div>
    </article>
  </div>
</section>

<style>
  .debug-lab {
    height: 100%;
    padding: 18px 22px 28px;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
    background: radial-gradient(circle at top right, rgba(255, 159, 10, 0.12), transparent 45%),
      radial-gradient(circle at bottom left, rgba(56, 189, 248, 0.1), transparent 45%);
  }

  .lab-banner {
    background: linear-gradient(135deg, rgba(255, 159, 10, 0.16), rgba(20, 22, 32, 0.94));
    border: 1.5px solid rgba(255, 159, 10, 0.55);
    border-radius: 16px;
    padding: 16px 18px;
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 14px;
    flex-wrap: wrap;
  }

  .hazard-pill {
    display: inline-block;
    font-size: 10.5px;
    font-weight: 800;
    letter-spacing: 0.08em;
    padding: 3px 10px;
    border-radius: 999px;
    background: #ff9f0a;
    color: #050608;
    margin-bottom: 6px;
  }

  h1 { margin: 0 0 4px; font-size: 18px; }
  h2 { margin: 0; font-size: 14.5px; color: #ffd166; }
  p { margin: 0; font-size: 12.5px; color: var(--sam-muted); line-height: 1.45; }
  .muted { font-size: 12px; color: var(--sam-muted); }

  .banner-actions, .btn-group { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .btn-col { display: flex; flex-direction: column; gap: 8px; }

  .lab-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  .span-2 { grid-column: span 2; }

  .bench {
    background: var(--sam-surface);
    border: 1px solid rgba(56, 189, 248, 0.28);
    border-radius: 14px;
    padding: 14px 16px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .bench-head { display: flex; justify-content: space-between; align-items: center; gap: 10px; flex-wrap: wrap; }

  .lab-select {
    height: 36px;
    padding: 0 10px;
    border-radius: 9px;
    border: 1px solid rgba(56, 189, 248, 0.4);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 12.5px;
    max-width: 100%;
  }

  .matrix-grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(150px, 1fr));
    gap: 8px;
  }

  .metric {
    padding: 8px 10px;
    border-radius: 10px;
    background: rgba(255, 255, 255, 0.035);
    border: 1px solid var(--sam-border);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .metric span { font-size: 10.5px; color: var(--sam-dim); text-transform: uppercase; letter-spacing: 0.04em; }
  .metric strong { font-size: 12.5px; }

  .ok { color: var(--sam-green); }
  .bad { color: var(--sam-red); }

  .lab-btn {
    min-height: 34px;
    padding: 6px 12px;
    border-radius: 9px;
    border: 1px solid var(--sam-border-strong);
    font-size: 12px;
    font-weight: 700;
    cursor: pointer;
  }
  .lab-btn.cyan { background: rgba(56, 189, 248, 0.2); border-color: rgba(56, 189, 248, 0.5); color: #7dd3fc; }
  .lab-btn.amber { background: rgba(255, 159, 10, 0.2); border-color: rgba(255, 159, 10, 0.5); color: #ffd166; }
  .lab-btn.green { background: rgba(48, 209, 88, 0.2); border-color: rgba(48, 209, 88, 0.5); color: var(--sam-green); }
  .lab-btn.danger { background: rgba(255, 69, 58, 0.2); border-color: rgba(255, 69, 58, 0.5); color: var(--sam-red); }
  .lab-btn.ghost { background: rgba(255, 255, 255, 0.05); color: var(--sam-ink); }
  .lab-btn:disabled { opacity: 0.45; cursor: not-allowed; }

  .report-box, .stream-box {
    background: var(--sam-bg);
    border: 1px solid var(--sam-border);
    border-radius: 10px;
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 11.5px;
  }
  .rep-title { font-size: 12.5px; margin-bottom: 2px; }
  .rep-row, .stream-line {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 10px;
    align-items: baseline;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
  }
  .rep-row code, .stream-line code { color: #7dd3fc; word-break: break-all; }
  .ms { color: #ffd166; margin-left: auto; }
  .ts { color: var(--sam-dim); }
  .detail-txt { color: var(--sam-muted); word-break: break-word; }

  .stream-grid { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 10px; }

  @media (max-width: 860px) {
    .debug-lab { padding: 12px 12px 24px; }
    .lab-grid, .stream-grid { grid-template-columns: 1fr; }
    .span-2 { grid-column: auto; }
    .lab-select { width: 100%; }
  }
</style>
