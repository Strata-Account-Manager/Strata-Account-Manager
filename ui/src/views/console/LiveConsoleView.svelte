<!--
  Live Redacted Audit Console streaming English runtime logs.
  @version 1.0.4
  Changelog:
  - 1.0.4 (2026-12-16): Align mobile breakpoint to 860px matching deviceProfile.isMobileShell.
  - 1.0.3 (2026-12-15): Replace hardcoded dark log panel hex with theme-aware background variable for Clean Light compatibility.
  - 1.0.2 (2026-12-14): Make LiveConsoleView wrap log lines and scroll smoothly on compact mobile screens below 820px.
  - 1.0.1 (2026-12-14): Fix AuditEntry.category field, normalize uppercase level CSS class, and auto-refresh on mount.
  - 1.0.0 (2026-12-13): Initial LiveConsoleView displaying secret-scrubbed audit entries.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { EN } from '../../lib/i18n/en';
  import { appStore } from '../../lib/stores/app-state.svelte';

  onMount(() => {
    void appStore.refreshLogs();
  });
</script>

<section class="view">
  <header class="head">
    <div>
      <h1>{EN.console.title}</h1>
      <p>{EN.console.subtitle}</p>
    </div>
    <button type="button" class="btn" onclick={() => appStore.refreshLogs()}>{EN.console.refresh}</button>
  </header>

  <div class="log-panel">
    {#if appStore.auditLogs.length === 0}
      <p class="empty">No audit events recorded yet in this session.</p>
    {:else}
      {#each appStore.auditLogs as entry}
        <div class="log-line {entry.level.toLowerCase()}">
          <span class="ts">{entry.timestamp_utc}</span>
          <span class="lvl">{entry.level.toUpperCase()}</span>
          <span class="comp">[{entry.category}]</span>
          <span class="msg">{entry.message}</span>
        </div>
      {/each}
    {/if}
  </div>
</section>

<style>
  .view {
    height: 100%;
    padding: 22px 26px;
    display: flex;
    flex-direction: column;
    gap: 14px;
    overflow: hidden;
  }

  .head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
  }
  .head h1 { margin: 0 0 4px; font-size: 20px; }
  .head p { margin: 0; color: var(--sam-muted); font-size: 13px; }

  .btn {
    height: 34px;
    padding: 0 14px;
    border-radius: var(--sam-radius-sm);
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 12.5px;
    font-weight: 600;
    cursor: pointer;
  }

  .log-panel {
    flex: 1;
    background: var(--sam-bg);
    border: 1px solid var(--sam-border-strong);
    border-radius: var(--sam-radius-md);
    padding: 14px;
    overflow-y: auto;
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 12px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .empty { color: var(--sam-dim); margin: 0; }

  .log-line {
    display: flex;
    gap: 10px;
    line-height: 1.45;
  }
  .ts { color: var(--sam-dim); white-space: nowrap; }
  .lvl { font-weight: 700; min-width: 44px; }
  .log-line.info .lvl { color: var(--sam-blue); }
  .log-line.warn .lvl { color: var(--sam-amber); }
  .log-line.error .lvl { color: var(--sam-red); }
  .comp { color: var(--sam-purple); }
  .msg { color: var(--sam-ink); word-break: break-word; }

  @media (max-width: 860px) {
    .view { padding: 14px 12px 24px; }
    .head { flex-direction: column; gap: 8px; }
    .log-panel { overflow: visible; padding: 10px; font-size: 11px; }
    .log-line { flex-wrap: wrap; gap: 4px 8px; }
  }
</style>
