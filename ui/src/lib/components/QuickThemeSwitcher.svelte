<!--
  Top-bar Quick Theme Switcher button & glass popover switching between all 3 Strata Liquid Glass themes.
  @version 1.0.2
  Changelog:
  - 1.0.2 (2026-12-16): Align compact-auto media breakpoint to 1360px-1639px matching 9-tab Desktop Hotbar Tier B.
  - 1.0.1 (2026-12-16): Fix dead scoped compact label class by wiring explicit hideLabelBelow1560 prop and internal media query so 1366x768/1440x900 cleanly collapse Theme label to swatch circle.
  - 1.0.0 (2026-12-15): Initial QuickThemeSwitcher switching Strata Obsidian, Frosted Dusk, and Alabaster Light live.
-->
<script lang="ts">
  import { THEME_PRESETS, type ThemePresetId } from '../theme/theme-engine';
  import { appStore } from '../stores/app-state.svelte';

  let {
    compact = false,
    hideLabelBelow1560 = false,
  }: { compact?: boolean; hideLabelBelow1560?: boolean } = $props();
  let open = $state(false);

  const activePreset = $derived(
    THEME_PRESETS.find((p) => p.id === appStore.themePreset) ?? THEME_PRESETS[0],
  );

  function pick(id: ThemePresetId) {
    appStore.setThemePreset(id);
    open = false;
  }

  function onWindowClick() {
    if (open) open = false;
  }
</script>

<svelte:window onclick={onWindowClick} />

<div class="switcher-wrap" onclick={(e) => e.stopPropagation()} role="presentation">
  <button
    type="button"
    class="theme-btn"
    class:compact
    class:compact-auto={hideLabelBelow1560}
    class:open
    onclick={() => (open = !open)}
    aria-label="Switch Theme"
    aria-expanded={open}
    title="Quick Theme Switcher ({activePreset.shortLabel})"
  >
    <span class="swatch" style:background={activePreset.swatch}></span>
    {#if !compact}
      <span class="label">{activePreset.shortLabel}</span>
    {/if}
  </button>

  {#if open}
    <div class="theme-popover glass-modal" role="menu" aria-label="Theme Presets">
      <div class="pop-head">Strata Liquid Glass</div>
      {#each THEME_PRESETS as preset (preset.id)}
        <button
          type="button"
          class="theme-opt"
          class:active={appStore.themePreset === preset.id}
          role="menuitemradio"
          aria-checked={appStore.themePreset === preset.id}
          onclick={() => pick(preset.id)}
        >
          <span class="opt-left">
            <span class="swatch" style:background={preset.swatch}></span>
            <span class="opt-text">
              <strong>{preset.shortLabel}</strong>
              <small>{preset.subtitle}</small>
            </span>
          </span>
          {#if appStore.themePreset === preset.id}
            <span class="check" aria-hidden="true">✓</span>
          {/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .switcher-wrap {
    position: relative;
    flex-shrink: 0;
  }

  .theme-btn {
    height: 34px;
    padding: 0 11px;
    border-radius: 999px;
    background: var(--surface);
    border: 1px solid var(--rim);
    box-shadow: var(--spec);
    color: var(--ink-1);
    font-size: 12px;
    font-weight: 560;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    cursor: pointer;
    white-space: nowrap;
    transition: all 140ms ease;
  }
  .theme-btn.compact {
    height: 32px;
    width: 32px;
    padding: 0;
    justify-content: center;
  }
  .theme-btn:hover,
  .theme-btn.open {
    background: var(--surface-hover);
    border-color: var(--rim-hover);
  }

  .swatch {
    width: 14px;
    height: 14px;
    border-radius: 50%;
    border: 1px solid rgba(255, 255, 255, 0.35);
    flex-shrink: 0;
    box-shadow: inset 0 1px 2px rgba(255, 255, 255, 0.3);
  }

  .theme-popover {
    position: absolute;
    top: calc(100% + 8px);
    right: 0;
    width: 236px;
    padding: 8px;
    border-radius: 16px;
    z-index: 120;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .pop-head {
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--ink-3);
    padding: 4px 8px 6px;
  }

  .theme-opt {
    width: 100%;
    padding: 8px 10px;
    border-radius: 11px;
    border: 1px solid transparent;
    background: transparent;
    color: var(--ink-1);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    text-align: left;
    cursor: pointer;
    transition: background 140ms ease, border-color 140ms ease;
  }
  .theme-opt:hover {
    background: var(--surface-hover);
  }
  .theme-opt.active {
    background: var(--accent-soft);
    border-color: var(--accent-rim);
    color: var(--accent);
  }

  .opt-left {
    display: flex;
    align-items: center;
    gap: 10px;
    min-width: 0;
  }
  .opt-text {
    display: flex;
    flex-direction: column;
    gap: 1px;
    min-width: 0;
  }
  .opt-text strong {
    font-size: 12.5px;
    font-weight: 600;
    color: var(--ink-1);
  }
  .opt-text small {
    font-size: 11px;
    color: var(--ink-3);
  }
  .check {
    font-size: 13px;
    font-weight: 700;
    color: var(--accent);
  }

  @media (max-width: 1639px) and (min-width: 1360px) {
    .theme-btn.compact-auto {
      width: 34px;
      padding: 0;
      justify-content: center;
    }
    .theme-btn.compact-auto .label {
      display: none;
    }
  }

  @media (max-width: 380px) {
    .theme-btn.compact {
      width: 30px;
      height: 30px;
    }
  }
</style>
