<!--
  Shared Creator Experience Picker for Publish Experience, Create Gamepass, and Universe Places.
  Auto-fetches all Public and Private experiences owned by the target account across all 5 OSes.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-15): Initial ExperiencePicker with auto-load, Public/Private status pills, optional manual ID toggle, and 1-click Logged-In Creator Hub button.
-->
<script lang="ts">
  import { samApi, type CreatorExperienceDto } from '../api/tauri-client';
  import { appStore } from '../stores/app-state.svelte';

  interface Props {
    accountId: string;
    accountUsername: string;
    selectedUniverseId: string;
    preferPrivate?: boolean;
    onSelectExperience?: (exp: CreatorExperienceDto | null) => void;
  }

  let {
    accountId,
    accountUsername,
    selectedUniverseId = $bindable(''),
    preferPrivate = false,
    onSelectExperience,
  }: Props = $props();

  let loading = $state(false);
  let errorMsg = $state('');
  let experiences = $state<CreatorExperienceDto[]>([]);
  let manualMode = $state(false);
  let loadedForAccount = $state<string | null>(null);

  let selectedExp = $derived(
    experiences.find((e) => String(e.universe_id) === selectedUniverseId.trim()) ?? null,
  );

  $effect(() => {
    if (accountId && accountId !== loadedForAccount) {
      loadedForAccount = accountId;
      void fetchExperiences();
    }
  });

  export async function fetchExperiences() {
    if (!accountId || loading) return;
    loading = true;
    errorMsg = '';
    const res = await samApi.toolsListAccountExperiences(accountId);
    loading = false;
    if (!res.ok || !res.data) {
      errorMsg = res.error?.message ?? 'Could not load experiences for this account.';
      experiences = [];
      return;
    }
    experiences = res.data;
    if (experiences.length > 0 && !selectedUniverseId.trim()) {
      const preferred = preferPrivate
        ? experiences.find((e) => !e.is_public) ?? experiences[0]
        : experiences.find((e) => e.is_public) ?? experiences[0];
      pickExperience(preferred);
    } else {
      onSelectExperience?.(selectedExp);
    }
  }

  function pickExperience(exp: CreatorExperienceDto) {
    selectedUniverseId = String(exp.universe_id);
    onSelectExperience?.(exp);
  }

  function openCreatorHub(exp: CreatorExperienceDto | null) {
    const url = exp
      ? `https://create.roblox.com/dashboard/creations/experiences/${exp.universe_id}/overview`
      : 'https://create.roblox.com/dashboard/creations';
    void appStore.openAccountBrowser(accountId, accountUsername, url);
  }
</script>

<div class="exp-picker">
  <div class="exp-head">
    <strong>Account Experiences (@{accountUsername})</strong>
    <div class="exp-actions">
      <button type="button" class="mini-btn" disabled={loading} onclick={() => void fetchExperiences()}>
        {loading ? 'Loading…' : 'Refresh'}
      </button>
      <button type="button" class="mini-btn" onclick={() => (manualMode = !manualMode)}>
        {manualMode ? 'Hide Manual ID' : 'Manual ID'}
      </button>
    </div>
  </div>

  {#if loading && experiences.length === 0}
    <div class="exp-note">Loading experiences owned by @{accountUsername}…</div>
  {:else if errorMsg}
    <div class="exp-warn">{errorMsg}</div>
  {:else if experiences.length === 0}
    <div class="exp-warn">
      No experiences were returned for @{accountUsername}. Open Creator Hub to create one or enter a Universe ID manually.
      <button type="button" class="mini-btn accent" onclick={() => openCreatorHub(null)}>
        Open Creator Hub (Logged In)
      </button>
    </div>
  {:else}
    <div class="exp-list" role="radiogroup" aria-label="Account experiences">
      {#each experiences as exp (exp.universe_id)}
        {@const active = String(exp.universe_id) === selectedUniverseId.trim()}
        <button
          type="button"
          class="exp-card"
          class:active
          role="radio"
          aria-checked={active}
          onclick={() => pickExperience(exp)}
        >
          <div class="exp-row-top">
            <span class="exp-name">{exp.name}</span>
            <span class="vis-pill" class:pub={exp.is_public} class:priv={!exp.is_public}>
              {exp.is_public ? 'PUBLIC' : 'PRIVATE'}
            </span>
          </div>
          <div class="exp-meta mono">
            Universe {exp.universe_id}
            {#if exp.root_place_id}
              • Place {exp.root_place_id}
            {/if}
          </div>
        </button>
      {/each}
    </div>
  {/if}

  {#if selectedExp && !selectedExp.is_public}
    <div class="exp-guidance">
      <span>
        <strong>Private Experience:</strong> Roblox requires a Content Maturity questionnaire on Creator Hub before new experiences can become Public.
      </span>
      <button type="button" class="mini-btn accent" onclick={() => openCreatorHub(selectedExp)}>
        Open Creator Hub (Logged In)
      </button>
    </div>
  {/if}

  {#if manualMode || experiences.length === 0}
    <input
      class="manual-input"
      bind:value={selectedUniverseId}
      placeholder="Universe ID or Place ID (manual override)"
      oninput={() => onSelectExperience?.(selectedExp)}
    />
  {/if}
</div>

<style>
  .exp-picker {
    grid-column: 1 / -1;
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 12px;
    border-radius: 12px;
    background: rgba(255, 255, 255, 0.03);
    border: 1px solid var(--sam-border);
  }
  .exp-head {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: 12.5px;
  }
  .exp-actions { display: flex; gap: 6px; flex-wrap: wrap; }
  .mini-btn {
    height: 28px;
    padding: 0 10px;
    border-radius: 8px;
    border: 1px solid var(--sam-border-strong);
    background: rgba(255, 255, 255, 0.06);
    color: var(--sam-ink);
    font-size: 11.5px;
    font-weight: 600;
    cursor: pointer;
  }
  .mini-btn.accent {
    background: rgba(127, 178, 255, 0.16);
    border-color: rgba(127, 178, 255, 0.45);
    color: var(--sam-blue);
  }
  .mini-btn:disabled { opacity: 0.45; cursor: not-allowed; }

  .exp-list {
    display: flex;
    flex-direction: column;
    gap: 6px;
    max-height: 185px;
    overflow-y: auto;
    overscroll-behavior: contain;
    -webkit-overflow-scrolling: touch;
  }
  .exp-card {
    width: 100%;
    text-align: left;
    padding: 9px 11px;
    border-radius: 10px;
    border: 1px solid var(--sam-border);
    background: var(--sam-bg);
    color: var(--sam-ink);
    display: flex;
    flex-direction: column;
    gap: 3px;
    cursor: pointer;
  }
  .exp-card.active {
    border-color: var(--sam-blue);
    background: rgba(127, 178, 255, 0.12);
  }
  .exp-row-top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
  .exp-name {
    font-size: 13px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .exp-meta { font-size: 11px; color: var(--sam-muted); }
  .mono { font-family: ui-monospace, SFMono-Regular, Menlo, monospace; }

  .vis-pill {
    font-size: 10px;
    font-weight: 700;
    padding: 2px 7px;
    border-radius: 999px;
    flex-shrink: 0;
  }
  .vis-pill.pub { background: rgba(48, 209, 88, 0.16); color: var(--sam-green); }
  .vis-pill.priv { background: rgba(255, 159, 10, 0.16); color: var(--sam-amber); }

  .exp-note { font-size: 12px; color: var(--sam-muted); padding: 6px 2px; }
  .exp-warn, .exp-guidance {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 10px;
    border-radius: 9px;
    background: rgba(255, 159, 10, 0.1);
    border: 1px solid rgba(255, 159, 10, 0.35);
    color: var(--sam-amber);
    font-size: 11.5px;
    line-height: 1.4;
  }
  .manual-input {
    height: 36px;
    padding: 0 11px;
    border-radius: 9px;
    border: 1px solid var(--sam-border-strong);
    background: var(--sam-bg);
    color: var(--sam-ink);
    font-size: 12.5px;
  }
</style>
