<!--
  Flex-centered Strata Liquid Glass toast notification stack.
  Never drifts off-center on desktop and stays cleanly elevated above MobileTabBar on iOS/Android.
  @version 1.0.2
  Changelog:
  - 1.0.2 (2026-12-15): Upgrade to flex-centered Strata Liquid Glass toast pills elevated above iOS floating capsule and Android Material 3 tab bars.
  - 1.0.1 (2026-12-15): Lift toast stack cleanly above MobileTabBar on mobile viewports (<820px) and use theme-aware surface variable.
  - 1.0.0 (2026-12-13): Initial ToastStack component.
-->
<script lang="ts">
  import { appStore } from '../stores/app-state.svelte';
</script>

<div class="toast-anchor" aria-live="polite">
  <div class="toast-stack">
    {#each appStore.toasts as toast (toast.id)}
      <div class="toast glass-dock {toast.tone}">
        <span class="dot" aria-hidden="true"></span>
        <span>{toast.message}</span>
      </div>
    {/each}
  </div>
</div>

<style>
  .toast-anchor {
    position: fixed;
    left: 0;
    right: 0;
    bottom: 84px;
    display: flex;
    justify-content: center;
    padding: 0 16px;
    z-index: 130;
    pointer-events: none;
  }

  .toast-stack {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 8px;
    max-width: min(440px, 100%);
  }

  .toast {
    pointer-events: auto;
    padding: 10px 16px;
    border-radius: 14px;
    color: var(--ink-1);
    font-size: 13px;
    font-weight: 500;
    display: inline-flex;
    align-items: center;
    gap: 9px;
    max-width: 100%;
    animation: sam-fade-up 180ms cubic-bezier(0.22, 1, 0.36, 1) both;
  }

  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--accent);
    flex-shrink: 0;
  }

  .toast.success { border-color: var(--live-rim); }
  .toast.success .dot { background: var(--live); }
  .toast.warn { border-color: var(--amber-rim-mid); }
  .toast.warn .dot { background: var(--amber); }
  .toast.error { border-color: var(--crimson-rim-mid); }
  .toast.error .dot { background: var(--crimson); }

  @media (max-width: 860px) {
    .toast-anchor {
      bottom: calc(96px + env(safe-area-inset-bottom, 0px));
    }
  }
</style>
