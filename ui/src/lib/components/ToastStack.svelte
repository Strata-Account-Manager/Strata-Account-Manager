<!--
  Floating glass toast notification stack.
  @version 1.0.1
  Changelog:
  - 1.0.1 (2026-12-15): Lift toast stack cleanly above MobileTabBar on mobile viewports (<820px) and use theme-aware surface variable.
  - 1.0.0 (2026-12-13): Initial ToastStack component.
-->
<script lang="ts">
  import { appStore } from '../stores/app-state.svelte';
</script>

<div class="toast-stack" aria-live="polite">
  {#each appStore.toasts as toast (toast.id)}
    <div class="toast {toast.tone}">
      {toast.message}
    </div>
  {/each}
</div>

<style>
  .toast-stack {
    position: fixed;
    right: 18px;
    bottom: 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 90;
    pointer-events: none;
  }

  .toast {
    pointer-events: auto;
    max-width: 380px;
    padding: 11px 15px;
    border-radius: var(--sam-radius-sm);
    background: var(--sam-surface-elevated);
    border: 1px solid var(--sam-border-strong);
    backdrop-filter: blur(18px);
    color: var(--sam-ink);
    font-size: 13px;
    box-shadow: 0 12px 32px rgba(0, 0, 0, 0.45);
  }

  .toast.success { border-color: rgba(48, 209, 88, 0.5); color: var(--sam-green); }
  .toast.warn { border-color: rgba(255, 159, 10, 0.55); color: var(--sam-amber); }
  .toast.error { border-color: rgba(255, 69, 58, 0.55); color: var(--sam-red); }

  @media (max-width: 820px) {
    .toast-stack {
      left: 12px;
      right: 12px;
      bottom: calc(82px + env(safe-area-inset-bottom, 0px));
    }
    .toast {
      max-width: 100%;
    }
  }
</style>
