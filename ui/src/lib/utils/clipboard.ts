/**
 * Safe WebView2 clipboard helper and unified account session-health dot classifier.
 *
 * @version 1.0.1
 * Changelog:
 * - 1.0.1 (2026-12-14): Add isAccountOperational() helper mirroring core AccountRecord::is_authenticated_live().
 * - 1.0.0 (2026-12-14): Add resilient clipboard write helper and strict RED/AMBER/GREEN account status dot classification.
 */

import type { AccountViewDto } from '../api/tauri-client';

/** Copies text safely in Tauri WebView2 with DOM fallback when Navigator clipboard loses focus. */
export async function copyTextToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    if (navigator.clipboard && typeof navigator.clipboard.writeText === 'function') {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fall through to legacy textarea selection copy.
  }

  try {
    const area = document.createElement('textarea');
    area.value = text;
    area.style.position = 'fixed';
    area.style.opacity = '0';
    area.style.pointerEvents = 'none';
    document.body.appendChild(area);
    area.focus();
    area.select();
    const ok = document.execCommand('copy');
    document.body.removeChild(area);
    return ok;
  } catch {
    return false;
  }
}

function extractAgingKind(stage: AccountViewDto['cookie_aging_stage']): string {
  if (typeof stage === 'string') return stage.toLowerCase();
  if (stage && typeof stage === 'object') {
    const raw = stage as Record<string, unknown>;
    if (typeof raw.stage === 'string') return raw.stage.toLowerCase();
    const keys = Object.keys(raw);
    if (keys.length > 0) return keys[0].toLowerCase();
  }
  return 'fresh';
}

/**
 * Classifies account indicator dot color:
 * - RED whenever no cookie is stored OR status is not `valid` (pending, invalid, banned, error, captcha, security_check).
 * - GREEN strictly when `has_cookie && status === 'valid'` and cookie is fresh.
 * - AMBER when valid but aging (`notice` / `warning`), RED when `critical`.
 */
export function accountDotClass(acc: AccountViewDto): 'dot-green' | 'dot-amber' | 'dot-red' {
  if (!acc.has_cookie || acc.status !== 'valid') {
    return 'dot-red';
  }
  const kind = extractAgingKind(acc.cookie_aging_stage);
  if (kind === 'critical') return 'dot-red';
  if (kind === 'warning' || kind === 'notice') return 'dot-amber';
  return 'dot-green';
}

/** Returns true ONLY when the account is verified `valid` AND holds a live `.ROBLOSECURITY` cookie. */
export function isAccountOperational(acc: AccountViewDto): boolean {
  return acc.has_cookie && acc.status === 'valid';
}

/** Human-readable English tooltip describing why the account dot is green, amber, or red. */
export function accountDotTooltip(acc: AccountViewDto): string {
  if (!acc.has_cookie) {
    return `No session cookie saved (${acc.status})`;
  }
  if (acc.status !== 'valid') {
    return acc.status_detail || `Account not verified (${acc.status})`;
  }
  const kind = extractAgingKind(acc.cookie_aging_stage);
  return `Verified live session (cookie: ${kind})`;
}
