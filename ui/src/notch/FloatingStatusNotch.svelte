<!--
  Lightweight borderless top-edge Floating Status Notch for instant desktop monitoring and 1-click tiling.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-13): Initial FloatingStatusNotch component.
-->
<script lang="ts">
  import { onMount } from 'svelte';
  import { EN } from '../lib/i18n/en';
  import { samApi } from '../lib/api/tauri-client';

  let expanded = $state(false);
  let activeSessions = $state(0);
  let regionLabel = $state('Checking…');

  async function refresh() {
    const [sessions, region] = await Promise.all([
      samApi.launcherListRunningSessions(),
      samApi.authCheckVietnamGuard('browser_interactive_login'),
    ]);
    if (sessions.ok && sessions.data) activeSessions = sessions.data.length;
    if (region.ok && region.data) {
      regionLabel =
        region.data.verdict === 'vietnam_warning' ? 'VN Warning' : `${region.data.observation.country_code} Safe`;
    }
  }

  async function tileGrid() {
    await samApi.launcherArrangeWindows([{ x: 0, y: 0, width: 1920, height: 1040 }]);
  }

  async function hideNotch() {
    await samApi.systemToggleFloatingNotch(false);
  }

  onMount(() => {
    void refresh();
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="notch-shell"
  class:expanded
  onmouseenter={() => (expanded = true)}
  onmouseleave={() => (expanded = false)}
>
  <div class="pill-head">
    <span class="live-dot"></span>
    <span class="title">SAM • {activeSessions} {EN.notch.sessionsLabel}</span>
    <span class="region">{regionLabel}</span>
  </div>

  {#if expanded}
    <div class="notch-actions">
      <button type="button" onclick={tileGrid}>{EN.notch.tileButton}</button>
      <button type="button" onclick={refresh}>{EN.notch.checkRegionButton}</button>
      <button type="button" class="muted" onclick={hideNotch}>{EN.notch.closeNotch}</button>
    </div>
  {/if}
</div>

<style>
  .notch-shell {
    width: 100%;
    height: 100%;
    padding: 8px 14px;
    background: rgba(5, 6, 8, 0.94);
    border: 1px solid rgba(255, 255, 255, 0.14);
    border-radius: 20px;
    color: #f5f5f7;
    font-family: "Inter", "Segoe UI", system-ui, sans-serif;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 12px;
    transition: all 0.18s ease;
  }

  .pill-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: 12px;
    font-weight: 600;
  }

  .live-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: #30d158;
  }

  .region {
    color: #7fb2ff;
    font-size: 11px;
  }

  .notch-actions {
    display: flex;
    gap: 8px;
  }

  button {
    flex: 1;
    height: 30px;
    border-radius: 10px;
    border: 1px solid rgba(255, 255, 255, 0.12);
    background: rgba(255, 255, 255, 0.08);
    color: #f5f5f7;
    font-size: 12px;
    font-weight: 600;
    cursor: pointer;
  }

  button:hover {
    background: rgba(127, 178, 255, 0.22);
  }

  button.muted {
    color: rgba(245, 245, 247, 0.65);
  }
</style>
