<!--
  Clean Android OS-Native Multi-Instance Setup Guide (100% Google Play Integrity Safe, zero APK repacking).
  Touch targets >= 48dp per Android Material 3 accessibility standards.
  @version 1.0.0
  Changelog:
  - 1.0.0 (2026-12-16): Initial collapsible AndroidMultiGuideCard explaining Global + VNG, OEM Dual Apps, Samsung Secure Folder, and Shelter/Insular Work Profile + Split-Screen.
-->
<script lang="ts">
  let expanded = $state(false);
</script>

<div class="guide-box">
  <button
    type="button"
    class="guide-toggle"
    aria-expanded={expanded}
    onclick={() => (expanded = !expanded)}
  >
    <span>OS-Native Multi-Instance Setup Guide (Play Integrity Safe)</span>
    <span class="chev">{expanded ? '▲' : '▼'}</span>
  </button>

  {#if expanded}
    <div class="guide-body">
      <p class="safety-note">
        <strong>Why SAM never repacks APKs:</strong> Modified or re-signed Roblox APKs fail Google Play
        Integrity checks and risk session blocks. Use official OS-level containers below to keep original
        Google Play signatures intact:
      </p>

      <ol class="steps">
        <li>
          <strong>Global + VNG Side-by-Side (2 Official Clients):</strong>
          Install both <code>com.roblox.client</code> (Global) and <code>com.roblox.client.vnggames</code> (VNG).
          Tap <em>Scan Installed Roblox Apps</em> above and assign each account its preferred slot.
        </li>
        <li>
          <strong>OEM Dual Apps / Parallel Apps (Xiaomi, Samsung, OnePlus, OPPO):</strong>
          Enable Dual Apps / Dual Messenger for Roblox in Android Settings, then turn on
          <strong>Always Ask Profile (System Chooser)</strong> in SAM so Android lets you pick Personal or Dual Profile in one tap.
        </li>
        <li>
          <strong>Samsung Secure Folder:</strong>
          Install a second official Roblox copy inside Knox Secure Folder and launch alongside your main client using Split-Screen or Pop-up View.
        </li>
        <li>
          <strong>Work Profile (Shelter / Insular — Open Source):</strong>
          Create an isolated Android Work Profile (<code>userId 10</code>) with a second Play Store Roblox install, then enable
          <strong>System Chooser</strong> + <strong>Split-Screen Launch</strong> above to run both windows side-by-side.
        </li>
      </ol>

      <p class="tip">
        <strong>Quick Sign-In Tip:</strong> Because Roblox Android does not accept desktop AuthTickets via
        <code>roblox://</code>, sign each Android slot in once using SAM's built-in
        <strong>Quick Login Outbound Approval</strong> (~3 seconds). Afterwards, tapping Join in SAM jumps that
        slot directly into your Place, Job ID, VIP Server, or Invite Link.
      </p>
    </div>
  {/if}
</div>

<style>
  .guide-box {
    border-radius: 12px;
    border: 1px solid var(--sam-border);
    background: rgba(255, 255, 255, 0.03);
    overflow: hidden;
  }

  .guide-toggle {
    width: 100%;
    min-height: 48px;
    padding: 10px 12px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    background: transparent;
    border: none;
    color: var(--sam-ink);
    font-size: 13px;
    font-weight: 600;
    text-align: left;
    cursor: pointer;
  }

  .chev {
    font-size: 11px;
    color: var(--sam-muted);
    flex-shrink: 0;
  }

  .guide-body {
    padding: 0 12px 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    font-size: 12.5px;
    line-height: 1.5;
    color: var(--sam-muted);
  }

  .safety-note {
    margin: 0;
    padding: 9px 10px;
    border-radius: 10px;
    background: rgba(48, 209, 88, 0.1);
    border: 1px solid rgba(48, 209, 88, 0.28);
    color: var(--sam-ink);
  }

  .steps {
    margin: 0;
    padding-left: 18px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .steps strong { color: var(--sam-ink); }
  .tip { margin: 0; font-size: 12px; color: var(--sam-dim); }
  code {
    font-family: ui-monospace, SFMono-Regular, Menlo, monospace;
    font-size: 11.5px;
    color: var(--sam-blue);
  }
</style>
