/**
 * Centralized 100% English UI dictionary for Strata Account Manager (SAM).
 *
 * @version 1.0.5
 * Changelog:
 * - 1.0.5 (2026-12-16): Add Desktop Hotbar Extensions label.
 * - 1.0.4 (2026-12-15): Add Hotbar navigation labels, Quick Join Top 20, 1-field Link Join, Sponsor, Update Popup, and Third-Party Media Copyright notice copy.
 * - 1.0.3 (2026-12-15): Update built-in tool count to 26 and add Verify Account + Open Multi-Browser (2+) strings.
 * - 1.0.2 (2026-12-14): Update Tools Studio subtitle count to 25 built-in account tools.
 * - 1.0.1 (2026-12-13): Add Sign In & Import tab labels, Start with Windows, and DPAPI security copy.
 * - 1.0.0 (2026-12-13): Initial English dictionary covering all 6 workspaces, warning modals, notch, and disclaimers.
 */

export const EN = {
  brand: {
    name: 'Strata Account Manager',
    shortName: 'SAM',
    tagline: 'Portable, ultra-lightweight 5-OS multi-account and multi-instance manager.',
    disclaimer:
      'Strata Account Manager (SAM) is an independent open-source project and is not affiliated with, endorsed by, or sponsored by Roblox Corporation.',
    mediaCopyrightNotice:
      'SAM does not bundle, store in its repository, or redistribute any third-party experience names, game icons, thumbnails, or user avatar images. All titles and thumbnails are fetched live on the client device from official public Roblox APIs and stored only in an ephemeral, auto-evicted local cache solely to help you identify your own accounts and quickly access popular experiences. All intellectual property belongs to Roblox Corporation and the respective experience creators.',
  },
  nav: {
    accounts: 'Vault',
    signin: 'Sign In',
    servers: 'Quick Join',
    tools: 'Tools',
    extensions: 'Extensions',
    proxies: 'Proxies',
    remote: 'Sync',
    settings: 'Settings',
    console: 'Console',
  },
  topbar: {
    searchPlaceholder: 'Search accounts, tools, or commands… (Ctrl+K)',
    multiInstance: 'Multi-Instance',
    notchButton: 'Status Notch',
    regionUnknown: 'Region: Checking…',
    regionVn: 'VN — Warning',
    regionSafe: 'Protected',
  },
  vault: {
    unlockTitle: 'Unlock Encrypted Vault',
    unlockSubtitle:
      'Protected with Argon2id (64 MiB) + AES-256-GCM or Windows DPAPI hardware/profile sealing. Portable zero-install storage.',
    passwordPlaceholder: 'Enter master password…',
    unlockButton: 'Unlock Vault',
    createButton: 'Create Encrypted Vault',
  },
  accounts: {
    allGroups: 'All Accounts',
    addOrImport: 'Add / Import',
    quickLogin: 'Quick Login',
    openBrowser: 'Open Browser',
    verifyAccount: 'Verify Account',
    openMultiBrowser: 'Open Multi-Browser (2+)',
    copyPassword: 'Copy Password',
    copyCredentials: 'Copy User:Pass',
    copyUsername: 'Copy Username',
    checkLive: 'Check Live',
    checkRobux: 'Check Robux',
    deleteSelected: 'Delete Selected',
    emptyTitle: 'No accounts in this workspace yet',
    emptyBody:
      'Add accounts using user:pass, user:pass:totp, raw cookie lines, or 1-click migrate from legacy AccountData.json / JSON bundles.',
    quickLaunchTitle: 'Quick Launch Dock',
    placeIdPlaceholder: 'Place ID (e.g. 2753915549)',
    jobIdPlaceholder: 'Job ID or VIP Server link (optional)',
    joinGame: 'Join Game',
    shuffleLowest: 'Shuffle Lowest',
    tileWindows: 'Tile Grid',
  },
  servers: {
    title: 'Quick Join, Top 20 Playing & Server Explorer',
    topPlayingTab: 'Top 20 Playing',
    joinLinkTab: 'Join by Link',
    publicTab: 'Public Servers',
    vipTab: 'VIP Servers',
    playerFinderTab: 'Player Finder',
    universeTab: 'Universe Sub-Places',
    outfitTab: 'Outfit Viewer & Missing Assets',
    loadRegionPing: 'Load Region & Ping',
    joinSmallServer: 'Join Smallest Open Server',
    linkInputPlaceholder: 'Paste any VIP Server or Experience Invite link (roblox.com/share?code=..., roblox.com/games/..., ro.blox.com/...)',
  },
  tools: {
    title: 'Account Tools & Batch Studio',
    subtitle: '26 single-responsibility automation tools routed exclusively through ProxyRouter and unified 2FA challenge handling.',
    runSelected: 'Run on Selected',
    cancelBatch: 'Stop Batch',
    passwordOnlyBadge: 'Password Login Only',
    cookieBadge: 'Cookie / Session',
    anyBadge: 'Any Account',
  },
  proxies: {
    title: 'Proxy Pool & Routing Engine',
    importButton: 'Import Proxies',
    multiCheckButton: 'Multi-Check Online',
    createPoolButton: 'Create Pool',
    assignSelected: 'Assign to Selected Accounts',
    filterAll: 'All',
    filterOnline: 'Online',
    filterNonVn: 'Non-VN Only',
  },
  remote: {
    title: 'Mobile Companion & Local Loopback API',
    qrTitle: 'Pair Mobile Companion (End-to-End Encrypted)',
    qrSubtitle: 'Generates a one-time X25519 + 6-digit PIN QR offer over LAN or private VPN.',
    generateQr: 'Generate One-Time QR Offer',
    loopbackTitle: 'Local Loopback HTTP API (127.0.0.1)',
    loopbackSubtitle: 'Disabled by default. Requires constant-time Bearer token and rejects cross-origin browser requests.',
  },
  settings: {
    title: 'Client Channels, FastFlags, Watcher & Theme Studio',
    channelsHeading: 'Installed Client Channels & Launchers',
    fastFlagsHeading: 'Atomic FastFlags Patcher (ClientAppSettings.json)',
    watcherHeading: 'Log Watcher & Error 773 Mitigation',
    themeHeading: 'Theme Studio & Legacy INI Import',
    cookies773Label: 'Lock RobloxCookies.dat (Error 773 Fix)',
  },
  console: {
    title: 'Live Redacted Audit Console',
    subtitle: 'All credentials, .ROBLOSECURITY tokens, and proxy passwords are scrubbed before logging.',
    refresh: 'Refresh Logs',
  },
  modals: {
    vnTitle: 'Vietnam Network Region Detected',
    vnDefaultBody:
      'Your current connection IP is located in Vietnam (VN). Direct connections to roblox.com from this region currently experience routing errors, login blocks, or security warnings. Please enable a VPN or assign a non-Vietnam proxy before signing in to ensure login succeeds.',
    vnConfigureProxy: 'Configure / Assign Proxy',
    vnRecheck: 'Re-check Connection',
    vnContinueOnce: 'Continue Anyway (Once)',
    toolWarnDefaultTitle: 'Password Required',
    toolWarnAcknowledge: 'Understood',
    challengeTitle: 'Interactive Verification Required',
    challengeSubmit: 'Submit Verification',
    cancel: 'Cancel',
    close: 'Close',
  },
  notch: {
    sessionsLabel: 'Active Clients',
    tileButton: 'Tile Grid',
    checkRegionButton: 'Check IP',
    closeNotch: 'Hide',
  },
} as const;
