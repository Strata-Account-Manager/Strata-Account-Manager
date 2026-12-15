/**
 * Dynamic local-time and device-name greeting formatter for Strata Account Manager (SAM).
 *
 * Uses strictly the user's current local clock and configured `device_name` (detected per-OS on
 * first boot and editable live in Sync / Settings). Never hardcodes personal names.
 *
 * @version 1.0.0
 * Changelog:
 * - 1.0.0 (2026-12-15): Initial dynamic local-time + device_name greeting utility.
 */

export function formatLocalTimeGreeting(deviceName?: string | null, now = new Date()): string {
  const hour = now.getHours();
  const salutation =
    hour < 12 ? 'Good morning' : hour < 18 ? 'Good afternoon' : 'Good evening';
  const cleaned = (deviceName ?? '').trim();
  return cleaned.length > 0 ? `${salutation}, ${cleaned}` : salutation;
}
