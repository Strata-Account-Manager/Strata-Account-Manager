/**
 * Reactive device & viewport classifier adapting SAM's dedicated Mobile UI across every iOS & Android form factor
 * (iPhone SE 375px, standard 390-430px phones, Android 360-412px, Foldables/Landscape, and iPad/Android Tablets).
 *
 * @version 1.0.2
 * Changelog:
 * - 1.0.2 (2026-12-15): Fix Android landscape false-positive keyboardOpen detection by comparing visualViewport.height against window.innerHeight on both iOS and Android.
 * - 1.0.1 (2026-12-14): Add Android soft-keyboard detection (`keyboardOpen`) and Desktop OS classifier (`windows` / `macos` / `linux`) for OS-tailored UI layouts.
 * - 1.0.0 (2026-12-14): Initial reactive DeviceProfile store using Svelte 5 Runes and VisualViewport tracking.
 */

import { appStore } from '../lib/stores/app-state.svelte';

export type MobileSizeClass = 'compact' | 'standard' | 'phablet' | 'tablet';
export type DesktopOsClass = 'windows' | 'macos' | 'linux';

class DeviceProfileStore {
  width = $state(typeof window !== 'undefined' ? window.innerWidth : 1280);
  height = $state(typeof window !== 'undefined' ? window.innerHeight : 800);
  viewportHeight = $state(typeof window !== 'undefined' ? (window.visualViewport?.height ?? window.innerHeight) : 800);
  private layoutHeight = typeof window !== 'undefined' ? window.innerHeight : 800;

  private initialized = false;

  osPlatform = $derived.by(() => {
    const raw = (appStore.runtimeSummary?.os_platform ?? '').toLowerCase();
    if (raw === 'ios' || raw === 'android') return raw as 'ios' | 'android';
    if (typeof navigator !== 'undefined') {
      const ua = navigator.userAgent.toLowerCase();
      if (/iphone|ipad|ipod/.test(ua)) return 'ios' as const;
      if (/android/.test(ua)) return 'android' as const;
    }
    return 'desktop' as const;
  });

  desktopOs = $derived.by<DesktopOsClass>(() => {
    const raw = (appStore.runtimeSummary?.os_platform ?? '').toLowerCase();
    if (raw === 'macos' || raw === 'darwin') return 'macos';
    if (raw === 'linux') return 'linux';
    if (raw === 'windows') return 'windows';
    if (typeof navigator !== 'undefined') {
      const ua = navigator.userAgent.toLowerCase();
      if (ua.includes('mac os') || ua.includes('macintosh')) return 'macos';
      if (ua.includes('linux')) return 'linux';
    }
    return 'windows';
  });

  isNativeMobile = $derived(this.osPlatform === 'ios' || this.osPlatform === 'android');

  /** True on iOS/Android when the on-screen soft keyboard shrinks visualViewport without false triggers in landscape. */
  keyboardOpen = $derived(
    this.isNativeMobile &&
      this.layoutHeight > 0 &&
      this.viewportHeight < this.layoutHeight - 140,
  );

  /** Activates the dedicated Mobile Shell on native iOS/Android devices and narrow viewports <= 860px. */
  isMobileShell = $derived(this.isNativeMobile || this.width <= 860);

  orientation = $derived<'portrait' | 'landscape'>(
    this.width > this.height ? 'landscape' : 'portrait',
  );

  /**
   * Form-factor classification:
   * - `compact`  (<= 375px): iPhone SE/mini, 360px Android
   * - `standard` (376-435px): iPhone 13/14/15/16/Pro/Pro Max, Pixel, Galaxy S/A
   * - `phablet`  (436-767px): Foldables & landscape phones
   * - `tablet`   (>= 768px): iPad Mini/Air/Pro & Android Tablets
   */
  sizeClass = $derived.by<MobileSizeClass>(() => {
    if (this.width <= 375) return 'compact';
    if (this.width <= 435) return 'standard';
    if (this.width < 768) return 'phablet';
    return 'tablet';
  });

  /** Optimal card column count for the current mobile resolution & orientation. */
  cardColumns = $derived(
    this.sizeClass === 'tablet' || (this.sizeClass === 'phablet' && this.orientation === 'landscape')
      ? 2
      : 1,
  );

  keyringLabel = $derived(
    this.osPlatform === 'ios'
      ? 'iOS Keychain'
      : this.osPlatform === 'android'
        ? 'Android Keystore'
        : 'Device Keyring',
  );

  keyringDescription = $derived(
    this.osPlatform === 'ios'
      ? 'Generates a random 256-bit key sealed by this iPhone/iPad’s iOS Keychain.'
      : this.osPlatform === 'android'
        ? 'Generates a random 256-bit key sealed by this device’s Android Keystore.'
        : 'Generates a random 256-bit key sealed by the local OS keyring.',
  );

  attach(): void {
    if (this.initialized || typeof window === 'undefined') return;
    this.initialized = true;
    const sync = () => {
      const innerH = window.innerHeight;
      const vvH = window.visualViewport?.height ?? innerH;
      this.width = window.visualViewport?.width ?? window.innerWidth;
      this.height = vvH;
      this.viewportHeight = vvH;
      this.layoutHeight = innerH;
    };
    sync();
    window.addEventListener('resize', sync, { passive: true });
    window.addEventListener('orientationchange', sync, { passive: true });
    window.visualViewport?.addEventListener('resize', sync, { passive: true });
  }
}

export const deviceProfile = new DeviceProfileStore();
