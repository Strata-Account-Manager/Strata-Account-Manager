<!--
  Real cached Roblox headshot avatar component with Strata Liquid Glass status halo ring
  and crisp deterministic monogram fallback when offline or before user_id resolution.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-15): Initial AccountAvatar component rendering ephemeral client-cached 150x150 headshots with status halo rings.
-->
<script lang="ts">
  import type { AccountRimTone } from '../utils/account-status-rim';

  let {
    username,
    displayName = null,
    avatarUri = null,
    rim = 'neutral',
    size = 44,
    isLive = false,
  }: {
    username: string;
    displayName?: string | null;
    avatarUri?: string | null;
    rim?: AccountRimTone;
    size?: number;
    isLive?: boolean;
  } = $props();

  let imageBroken = $state(false);

  $effect(() => {
    void avatarUri;
    imageBroken = false;
  });

  const initials = $derived.by(() => {
    const src = (displayName || username || 'S').replace(/^@/, '').trim();
    const parts = src.split(/[\s._-]+/).filter(Boolean);
    if (parts.length >= 2) return `${parts[0][0]}${parts[1][0]}`.toUpperCase();
    return src.slice(0, 2).toUpperCase() || 'SA';
  });

  const hue = $derived.by(() => {
    let h = 210;
    for (let i = 0; i < username.length; i += 1) {
      h = (h * 31 + username.charCodeAt(i)) % 360;
    }
    return h;
  });
</script>

<div
  class="avatar-ring"
  class:halo-live={rim === 'neutral' && isLive}
  class:halo-amber={rim === 'amber'}
  class:halo-crimson={rim === 'crimson'}
  style:width="{size}px"
  style:height="{size}px"
>
  <div class="avatar-inner">
    {#if avatarUri && !imageBroken}
      <img
        src={avatarUri}
        alt="@{username}"
        loading="lazy"
        decoding="async"
        onerror={() => (imageBroken = true)}
      />
    {:else}
      <span
        class="monogram"
        style:background="linear-gradient(145deg, hsl({hue}, 58%, 34%), hsl({(hue + 38) % 360}, 62%, 22%))"
      >
        {initials}
      </span>
    {/if}
  </div>
  <span
    class="presence-dot"
    class:dot-live={rim === 'neutral' && isLive}
    class:dot-amber={rim === 'amber'}
    class:dot-crimson={rim === 'crimson'}
    aria-hidden="true"
  ></span>
</div>

<style>
  .avatar-ring {
    position: relative;
    border-radius: 14px;
    padding: 2px;
    flex-shrink: 0;
    background: linear-gradient(150deg, rgba(255, 255, 255, 0.22), rgba(255, 255, 255, 0.05));
    box-shadow: 0 4px 12px rgba(0, 0, 0, 0.24);
  }

  .avatar-ring.halo-live {
    background: linear-gradient(150deg, rgba(52, 211, 153, 0.65), rgba(56, 189, 248, 0.28));
  }

  .avatar-ring.halo-amber {
    background: linear-gradient(150deg, rgba(251, 191, 36, 0.9), rgba(245, 158, 11, 0.34));
    box-shadow: 0 0 14px -2px rgba(245, 158, 11, 0.48);
  }

  .avatar-ring.halo-crimson {
    background: linear-gradient(150deg, rgba(251, 113, 133, 0.92), rgba(244, 63, 94, 0.36));
    box-shadow: 0 0 14px -2px rgba(244, 63, 94, 0.52);
  }

  .avatar-inner {
    width: 100%;
    height: 100%;
    border-radius: 12px;
    overflow: hidden;
    background: var(--well, rgba(7, 9, 14, 0.65));
    display: flex;
    align-items: center;
    justify-content: center;
  }

  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }

  .monogram {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: 13px;
    font-weight: 700;
    letter-spacing: -0.02em;
    color: #f8fafc;
    user-select: none;
  }

  .presence-dot {
    position: absolute;
    right: -2px;
    bottom: -2px;
    width: 11px;
    height: 11px;
    border-radius: 50%;
    background: var(--ink-3, #646d82);
    border: 2px solid var(--surface-solid, #141821);
  }
  .presence-dot.dot-live { background: var(--live, #34d399); }
  .presence-dot.dot-amber { background: var(--amber, #fbbf24); }
  .presence-dot.dot-crimson { background: var(--crimson, #fb7185); }
</style>
