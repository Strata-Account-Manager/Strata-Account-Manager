/**
 * Shared catalog of account tool actions, SINGLE/MULTI capacity metadata, and 4 cascading submenu
 * groups covering all 26 built-in SAM account tools plus Export and Proxy assignment.
 *
 * @version 1.0.0
 * Changelog:
 * - 1.0.0 (2026-12-16): Initial clean-room catalog shared by DesktopAccountContextMenu and MobileAccountActionSheet.
 */

export type ToolCapacity = 'single' | 'multi' | 'multi_live_2plus';

export interface AccountMenuItemSpec {
  id: string;
  label: string;
  capacity: ToolCapacity;
  kind: 'tool' | 'copy' | 'assign_proxy';
  copyKind?: 'username' | 'password' | 'credentials' | 'full';
  autoRun?: boolean;
  passwordGuard?: boolean;
  badge?: string;
}

export interface AccountMenuSubmenuSpec {
  id: 'copy_export' | 'session_health' | 'account_security' | 'avatar_creator';
  label: string;
  items: AccountMenuItemSpec[];
}

/**
 * Computes an explanatory disabled reason tooltip when an action cannot run on the active selection.
 */
export function getActionDisabledReason(
  capacity: ToolCapacity,
  selectedCount: number,
  liveCount: number,
): string | null {
  if (capacity === 'single' && selectedCount > 1) {
    return `Single-account action — select only 1 account (${selectedCount} currently selected).`;
  }
  if (capacity === 'multi_live_2plus' && liveCount < 2) {
    return `Requires at least 2 live authenticated accounts (${liveCount} live in selection).`;
  }
  return null;
}

/**
 * 4 grouped submenus covering all 26 built-in SAM tools (25 inside submenus + open_multi_browser in Tier 1)
 * plus direct Proxy assignment.
 */
export const ACCOUNT_TOOL_SUBMENUS: AccountMenuSubmenuSpec[] = [
  {
    id: 'copy_export',
    label: 'Copy & Export',
    items: [
      { id: 'copy_username', label: 'Copy Username', capacity: 'multi', kind: 'copy', copyKind: 'username' },
      {
        id: 'copy_password',
        label: 'Copy Password',
        capacity: 'multi',
        kind: 'copy',
        copyKind: 'password',
        passwordGuard: true,
        badge: 'Pass',
      },
      {
        id: 'copy_credentials',
        label: 'Copy User:Pass',
        capacity: 'multi',
        kind: 'copy',
        copyKind: 'credentials',
        passwordGuard: true,
        badge: 'Pass',
      },
      {
        id: 'copy_full_credentials',
        label: 'Copy Full Credentials',
        capacity: 'multi',
        kind: 'copy',
        copyKind: 'full',
        passwordGuard: true,
        badge: 'Pass',
      },
      { id: 'get_cookies', label: 'Get Cookies (user:cookie / cookie)', capacity: 'multi', kind: 'tool' },
      {
        id: 'formatted_text_export',
        label: 'Export Selected Accounts…',
        capacity: 'multi',
        kind: 'tool',
        badge: '6 Fmts',
      },
    ],
  },
  {
    id: 'session_health',
    label: 'Session & Health',
    items: [
      { id: 'check_live', label: 'Check Live', capacity: 'multi', kind: 'tool', autoRun: true },
      { id: 'check_robux', label: 'Check Robux', capacity: 'multi', kind: 'tool', autoRun: true },
      { id: 'signout_other_sessions', label: 'Sign Out Other Sessions', capacity: 'multi', kind: 'tool', autoRun: true },
      { id: 'assign_proxy', label: 'Assign Proxy…', capacity: 'multi', kind: 'assign_proxy' },
    ],
  },
  {
    id: 'account_security',
    label: 'Account & Security',
    items: [
      { id: 'change_password', label: 'Change Password', capacity: 'multi', kind: 'tool', passwordGuard: true },
      { id: 'change_display_name', label: 'Change Display Name', capacity: 'multi', kind: 'tool' },
      { id: 'change_birthday', label: 'Change Birthday', capacity: 'single', kind: 'tool' },
      { id: 'read_mail', label: 'Read Mail', capacity: 'multi', kind: 'tool', autoRun: true },
      { id: 'add_or_change_mail', label: 'Add / Change Mail', capacity: 'multi', kind: 'tool' },
      { id: 'two_factor_config', label: 'Two-Factor & Passkey Manager', capacity: 'single', kind: 'tool' },
      { id: 'privacy_and_social', label: 'Privacy & Social', capacity: 'multi', kind: 'tool' },
    ],
  },
  {
    id: 'avatar_creator',
    label: 'Avatar & Creator',
    items: [
      { id: 'avatar_inspector', label: 'Avatar Inspector', capacity: 'single', kind: 'tool', autoRun: true },
      { id: 'auto_avatar_bundle', label: 'Auto Avatar Bundle', capacity: 'multi', kind: 'tool' },
      { id: 'outfit_viewer_and_equip', label: 'Outfit Viewer & Equip', capacity: 'single', kind: 'tool' },
      { id: 'user_games_listing', label: 'List Account Experiences', capacity: 'single', kind: 'tool', autoRun: true },
      { id: 'universe_places', label: 'Universe Places', capacity: 'single', kind: 'tool' },
      { id: 'publish_game', label: 'Publish Experience (Public)', capacity: 'single', kind: 'tool' },
      { id: 'create_gamepass', label: 'Create Gamepass', capacity: 'single', kind: 'tool' },
      { id: 'buy_gamepass', label: 'Buy Gamepass', capacity: 'multi', kind: 'tool' },
      { id: 'buy_paid_game', label: 'Buy Paid Game', capacity: 'multi', kind: 'tool' },
    ],
  },
];
