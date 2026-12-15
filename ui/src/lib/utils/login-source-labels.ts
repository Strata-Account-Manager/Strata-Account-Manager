/**
 * Shared human-readable formatting helpers for Roblox authentication methods, session binding
 * badges, live-account detection, and status-agnostic vault tools across all 5 OSes.
 *
 * @version 1.0.0
 * Changelog:
 * - 1.0.0 (2026-12-15): Initial shared helpers for 6 Roblox login methods, HBA/Session badges, live status checks, and status-agnostic tools.
 */

import type { AccountLoginSource, AccountViewDto } from '../api/tauri-client';

/** Human-readable English label for all 6 Roblox authentication methods. */
export function formatLoginSource(source: AccountLoginSource | string): string {
  switch (source) {
    case 'user_pass':
      return 'Password';
    case 'email_one_time_code':
      return 'Email OTP';
    case 'passkey':
      return 'Passkey';
    case 'quick_login':
      return 'Quick Login';
    case 'cookie':
      return 'Cookie';
    case 'browser_interactive':
      return 'Browser';
    default:
      return 'Browser';
  }
}

/** Returns true when an account has a live verified `.ROBLOSECURITY` session ready for browsing/tools. */
export function isAccountLive(acc: Pick<AccountViewDto, 'has_cookie' | 'status'>): boolean {
  return acc.has_cookie && acc.status === 'valid';
}

/**
 * Returns the distinct session-binding security badge independent of login method.
 * Only raw cookie imports without an HBA keypair are labeled `Raw Cookie`.
 */
export function sessionBindingBadge(
  acc: Pick<AccountViewDto, 'has_cookie' | 'has_hba_key' | 'login_source'>,
): { label: string; tone: 'ok' | 'warn' | 'muted' } | null {
  if (!acc.has_cookie) return null;
  if (acc.has_hba_key) return { label: 'HBA Bound', tone: 'ok' };
  if (acc.login_source === 'cookie') return { label: 'Raw Cookie', tone: 'warn' };
  return { label: 'Standard Session', tone: 'muted' };
}

/** Tools that operate on vault metadata or recover sessions without requiring a live valid cookie. */
export function isStatusAgnosticTool(toolId: string): boolean {
  return (
    toolId === 'check_live' ||
    toolId === 'get_cookies' ||
    toolId === 'copy_username' ||
    toolId === 'copy_password' ||
    toolId === 'copy_credentials' ||
    toolId === 'copy_full_credentials' ||
    toolId === 'formatted_text_export'
  );
}
