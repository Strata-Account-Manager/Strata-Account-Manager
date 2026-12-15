/**
 * Classifies account health, cookie aging, and login provenance for Strata Liquid Glass
 * optical status rims (`neutral` | `amber` | `crimson`) and status badges.
 *
 * @version 1.0.0
 * Changelog:
 * - 1.0.0 (2026-12-15): Initial optical status rim classifier and login source / HBA badge helpers.
 */

import type { AccountLoginSource, AccountViewDto, CookieAgingStage } from '../api/tauri-client';

export type AccountRimTone = 'neutral' | 'amber' | 'crimson';

export interface CookieAgingSummary {
  level: 'fresh' | 'warning' | 'critical';
  days: number | null;
  label: string;
}

export function describeCookieAging(stage: CookieAgingStage): CookieAgingSummary {
  if (typeof stage === 'string') {
    const low = stage.toLowerCase();
    if (low.includes('critical')) return { level: 'critical', days: 60, label: 'Aging 60d+' };
    if (low.includes('warn')) return { level: 'warning', days: 20, label: 'Aging 20d+' };
    return { level: 'fresh', days: null, label: 'Fresh' };
  }
  if (stage && typeof stage === 'object') {
    if ('critical' in stage || 'Critical' in stage) {
      const inner = (stage.critical ?? stage.Critical) as { age_days?: number } | number | undefined;
      const days = typeof inner === 'number' ? inner : (inner?.age_days ?? 60);
      return { level: 'critical', days, label: `Aging ${days}d` };
    }
    if ('warning' in stage || 'Warning' in stage) {
      const inner = (stage.warning ?? stage.Warning) as { age_days?: number } | number | undefined;
      const days = typeof inner === 'number' ? inner : (inner?.age_days ?? 21);
      return { level: 'warning', days, label: `Aging ${days}d` };
    }
  }
  return { level: 'fresh', days: null, label: 'Fresh' };
}

/**
 * Returns the optical directional luminous rim tone for an account card:
 * - `crimson`: permanent ban / termination, critical error, or cookie aging >= 60 days.
 * - `amber`: captcha/security check, invalid credentials (needs verify), temporary ban, rate limit, or aging > 20 days.
 * - `neutral`: healthy live or idle account.
 */
export function computeAccountStatusRim(account: AccountViewDto): AccountRimTone {
  const aging = describeCookieAging(account.cookie_aging_stage);
  if (
    account.status === 'banned_permanent' ||
    account.status === 'error' ||
    aging.level === 'critical'
  ) {
    return 'crimson';
  }
  if (
    account.status === 'captcha_required' ||
    account.status === 'security_check' ||
    account.status === 'invalid_credentials' ||
    account.status === 'banned_temporary' ||
    account.status === 'rate_limited' ||
    !account.has_cookie ||
    aging.level === 'warning'
  ) {
    return 'amber';
  }
  return 'neutral';
}

export function formatLoginSourceLabel(source: AccountLoginSource): string {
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
      return 'Session';
  }
}

export function formatHbaBadgeLabel(account: AccountViewDto): {
  label: string;
  tone: 'bound' | 'standard' | 'raw';
} {
  if (account.has_hba_key) return { label: 'HBA Bound', tone: 'bound' };
  if (account.login_source === 'cookie') return { label: 'Raw Cookie', tone: 'raw' };
  return { label: 'Standard Session', tone: 'standard' };
}
