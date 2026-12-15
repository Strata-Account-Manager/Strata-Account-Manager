/**
 * Cross-platform automatic form draft persistence for Strata Account Manager (SAM).
 *
 * Persists user-entered non-secret values across every input, textarea, and select in the app
 * on Windows, macOS, Linux, Android, and iOS until explicitly edited or cleared by the user.
 * Strictly enforces zero-leak hygiene: passwords, .ROBLOSECURITY cookies, TOTP secrets,
 * proxy credentials, pairing JSONs, and one-time PINs are NEVER written to localStorage.
 *
 * @version 1.0.2
 * Changelog:
 * - 1.0.2 (2026-12-15): Never persist !debugmode commands or proxy/account credential lines into localStorage drafts.
 * - 1.0.1 (2026-12-14): Check `.disabled` on `HTMLSelectElement` separately from `.readOnly` on text inputs/textareas.
 * - 1.0.0 (2026-12-14): Initial cross-OS auto-draft persistence engine with MutationObserver restore and strict secret redaction filter.
 */

const STORAGE_PREFIX = 'sam.draft.v1:';
const RESTORED_ATTR = 'data-sam-draft-restored';

const SENSITIVE_HINT_RE =
  /password|passwd|cookie|roblosecurity|totp|2fa|secret|master|bearer|token|pin|pairing\s*code|user:pass|credentials|recovery|private\s*key/i;

const SECRET_VALUE_RE =
  /_\|WARNING:-DO-NOT-SHARE-THIS|ROBLOSECURITY|:\/\/[^/\s:@]+:[^/\s@]+@|"host_public_key_b64"|"one_time_pin"|^\s*!debugmode\b/i;

type DraftField = HTMLInputElement | HTMLTextAreaElement | HTMLSelectElement;

function isSupportedField(el: EventTarget | null): el is DraftField {
  if (!(el instanceof HTMLElement)) return false;
  if (el instanceof HTMLSelectElement) {
    return !el.disabled;
  }
  if (el instanceof HTMLTextAreaElement) {
    return !el.readOnly && !el.disabled;
  }
  if (el instanceof HTMLInputElement) {
    if (el.readOnly || el.disabled) return false;
    const t = el.type.toLowerCase();
    return t === 'text' || t === 'search' || t === 'number' || t === 'url' || t === 'email' || t === 'tel';
  }
  return false;
}

function isSensitiveField(el: DraftField): boolean {
  if (el.dataset.noPersist === 'true') return true;
  if (el instanceof HTMLInputElement && el.type.toLowerCase() === 'password') return true;
  if (el.closest('[data-no-persist="true"]')) return true;

  const hints = [
    el.id,
    el.name,
    el.getAttribute('placeholder') ?? '',
    el.getAttribute('aria-label') ?? '',
    el.getAttribute('autocomplete') ?? '',
  ].join(' ');
  if (SENSITIVE_HINT_RE.test(hints)) return true;

  const val = el.value ?? '';
  if (val && SECRET_VALUE_RE.test(val)) return true;
  return false;
}

function resolveFieldKey(el: DraftField, getActiveScope: () => string): string | null {
  if (el.dataset.persistKey) {
    return `${STORAGE_PREFIX}key:${el.dataset.persistKey}`;
  }
  const scope = getActiveScope() || 'global';
  const descriptor = (
    el.id ||
    el.name ||
    el.getAttribute('aria-label') ||
    el.getAttribute('placeholder') ||
    ''
  )
    .trim()
    .toLowerCase()
    .replace(/\s+/g, ' ')
    .slice(0, 72);

  if (!descriptor) return null;
  const tag = el.tagName.toLowerCase();
  const type = el instanceof HTMLInputElement ? el.type.toLowerCase() : tag;
  return `${STORAGE_PREFIX}${scope}::${type}::${descriptor}`;
}

function readStorage(key: string): string | null {
  try {
    return window.localStorage.getItem(key);
  } catch {
    return null;
  }
}

function writeStorage(key: string, value: string): void {
  try {
    if (value.length === 0) {
      window.localStorage.removeItem(key);
    } else if (value.length <= 16_384) {
      window.localStorage.setItem(key, value);
    }
  } catch {
    // Ignore storage quota or private-mode restrictions gracefully.
  }
}

function restoreFieldValue(el: DraftField, getActiveScope: () => string): void {
  if (el.getAttribute(RESTORED_ATTR) === '1') return;
  if (isSensitiveField(el)) return;
  const key = resolveFieldKey(el, getActiveScope);
  if (!key) return;

  el.setAttribute(RESTORED_ATTR, '1');
  const saved = readStorage(key);
  if (saved === null || SECRET_VALUE_RE.test(saved)) return;

  // Never overwrite server-hydrated non-empty values (such as persisted device name or edit modal fields).
  if (el instanceof HTMLSelectElement) {
    const hasOption = Array.from(el.options).some((opt) => opt.value === saved);
    if (!hasOption || el.value === saved) return;
    // Skip dynamic backend-owned selects (e.g., per-peer sync mode backed by device_sync.json).
    if (el.getAttribute('aria-label')?.toLowerCase().startsWith('sync direction')) return;
    el.value = saved;
    el.dispatchEvent(new Event('change', { bubbles: true }));
    return;
  }

  if (el.value.trim().length > 0 && el.value !== el.defaultValue) return;
  if (el.value === saved) return;

  el.value = saved;
  el.dispatchEvent(new Event('input', { bubbles: true }));
  el.dispatchEvent(new Event('change', { bubbles: true }));
}

/**
 * Attaches global cross-OS form draft persistence across all mounted and dynamically rendered inputs.
 * Returns a cleanup function that detaches listeners and observers.
 */
export function attachGlobalFormDraftPersistence(getActiveScope: () => string): () => void {
  if (typeof window === 'undefined' || typeof document === 'undefined') {
    return () => {};
  }

  const handlePersist = (event: Event) => {
    const target = event.target;
    if (!isSupportedField(target)) return;
    if (target instanceof HTMLSelectElement && target.getAttribute('aria-label')?.toLowerCase().startsWith('sync direction')) {
      return;
    }
    const key = resolveFieldKey(target, getActiveScope);
    if (!key) return;
    if (isSensitiveField(target)) {
      try {
        window.localStorage.removeItem(key);
      } catch {
        // Ignore storage errors.
      }
      return;
    }
    writeStorage(key, target.value);
  };

  let restoreTimer: ReturnType<typeof setTimeout> | null = null;
  const scanAndRestore = () => {
    const nodes = document.querySelectorAll('input, textarea, select');
    for (const node of nodes) {
      if (isSupportedField(node)) {
        restoreFieldValue(node, getActiveScope);
      }
    }
  };

  const scheduleRestore = () => {
    if (restoreTimer) clearTimeout(restoreTimer);
    restoreTimer = setTimeout(scanAndRestore, 60);
  };

  document.addEventListener('input', handlePersist, true);
  document.addEventListener('change', handlePersist, true);

  const observer = new MutationObserver(() => {
    scheduleRestore();
  });
  observer.observe(document.body, { childList: true, subtree: true });

  scheduleRestore();

  return () => {
    if (restoreTimer) clearTimeout(restoreTimer);
    observer.disconnect();
    document.removeEventListener('input', handlePersist, true);
    document.removeEventListener('change', handlePersist, true);
  };
}
