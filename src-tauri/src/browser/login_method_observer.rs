//! Non-secret browser login-method observer script and resolution helper for all 5 OSes.
//!
//! Runs at `document_start` strictly on `*.roblox.com` origins to detect whether an operator
//! authenticated via Passkey/WebAuthn, Email One-Time Code, Quick Login, or Password without
//! touching or reading any credentials, cookies, or tokens.
//!
//! @version 1.0.1
//! Changelog:
//! - 1.0.1 (2026-12-15): Unwrap Option returned by AccountLoginSource::parse_loose cleanly.
//! - 1.0.0 (2026-12-15): Initial login method observer script and resolution logic across Desktop and Mobile WebViews.

use sam_core::account::AccountLoginSource;

/// Non-secret cookie key set on `.roblox.com` so desktop WebView watchers can read the observed method.
pub const LOGIN_METHOD_COOKIE_NAME: &str = "SAM_LOGIN_METHOD";

/// Generates a lightweight `document_start` script that observes Roblox authentication endpoints
/// and WebAuthn calls, recording only the method slug on `window.__samDetectedLoginSource` and
/// a short-lived non-secret `.roblox.com` marker cookie.
pub fn build_login_method_observer_script() -> String {
    format!(
        r#"(function(){{
  var host = (window.location && window.location.hostname ? window.location.hostname : "").toLowerCase();
  if (host !== "roblox.com" && !host.endsWith(".roblox.com")) return;
  if (window.__samLoginMethodObserverHooked) return;
  window.__samLoginMethodObserverHooked = true;
  function mark(method){{
    if (!method) return;
    window.__samDetectedLoginSource = method;
    try {{
      document.cookie = "{cookie}=" + encodeURIComponent(method) + "; domain=.roblox.com; path=/; max-age=300; Secure; SameSite=Lax";
    }} catch (_) {{}}
  }}
  function classifyUrl(raw){{
    if (!raw || typeof raw !== "string") return null;
    var u = raw.toLowerCase();
    if (u.indexOf("/otp-service/") !== -1 || u.indexOf("emailotpsessiontoken") !== -1) return "email_one_time_code";
    if (u.indexOf("/auth-token-service/") !== -1 || u.indexOf("crossdevicelogin") !== -1) return "quick_login";
    if (u.indexOf("/passkey/") !== -1 || u.indexOf("fido2") !== -1 || u.indexOf("webauthn") !== -1) return "passkey";
    if (u.indexOf("/v2/login") !== -1) return "user_pass";
    return null;
  }}
  try {{
    if (navigator.credentials && typeof navigator.credentials.get === "function") {{
      var origCredGet = navigator.credentials.get.bind(navigator.credentials);
      navigator.credentials.get = function(opts){{
        if (opts && opts.publicKey) mark("passkey");
        return origCredGet(opts);
      }};
    }}
  }} catch (_) {{}}
  try {{
    if (typeof window.fetch === "function") {{
      var origFetch = window.fetch.bind(window);
      window.fetch = function(input, init){{
        try {{
          var url = typeof input === "string" ? input : (input && input.url ? input.url : "");
          var detected = classifyUrl(url);
          if (detected && !(detected === "user_pass" && window.__samDetectedLoginSource === "passkey")) {{
            mark(detected);
          }}
        }} catch (_) {{}}
        return origFetch(input, init);
      }};
    }}
  }} catch (_) {{}}
  try {{
    if (window.XMLHttpRequest && window.XMLHttpRequest.prototype) {{
      var origOpen = window.XMLHttpRequest.prototype.open;
      window.XMLHttpRequest.prototype.open = function(method, url){{
        try {{
          var detected = classifyUrl(typeof url === "string" ? url : "");
          if (detected && !(detected === "user_pass" && window.__samDetectedLoginSource === "passkey")) {{
            mark(detected);
          }}
        }} catch (_) {{}}
        return origOpen.apply(this, arguments);
      }};
    }}
  }} catch (_) {{}}
}})();"#,
        cookie = LOGIN_METHOD_COOKIE_NAME
    )
}

/// Resolves the final [`AccountLoginSource`] for a browser-captured session using:
/// 1) Observed browser method slug (if present),
/// 2) Explicit caller expectation (e.g. dedicated Passkey launch button),
/// 3) Previous account method when refreshing an already-live session, or `BrowserInteractive`.
pub fn resolve_browser_login_source(
    expected: Option<AccountLoginSource>,
    detected_slug: Option<&str>,
    fallback: Option<AccountLoginSource>,
) -> AccountLoginSource {
    if let Some(slug) = detected_slug.map(str::trim).filter(|s| !s.is_empty())
        && let Some(parsed) = AccountLoginSource::parse_loose(slug)
        && parsed != AccountLoginSource::BrowserInteractive
    {
        return parsed;
    }
    if let Some(exp) = expected {
        return exp;
    }
    fallback.unwrap_or(AccountLoginSource::BrowserInteractive)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn observer_prefers_detected_over_expected_and_fallback() {
        assert_eq!(
            resolve_browser_login_source(
                Some(AccountLoginSource::BrowserInteractive),
                Some("passkey"),
                Some(AccountLoginSource::Cookie),
            ),
            AccountLoginSource::Passkey
        );
        assert_eq!(
            resolve_browser_login_source(
                Some(AccountLoginSource::Passkey),
                None,
                Some(AccountLoginSource::Cookie),
            ),
            AccountLoginSource::Passkey
        );
        assert_eq!(
            resolve_browser_login_source(None, None, None),
            AccountLoginSource::BrowserInteractive
        );
    }

    #[test]
    fn observer_script_guards_roblox_host_and_uses_cookie_name() {
        let script = build_login_method_observer_script();
        assert!(script.contains(".roblox.com"));
        assert!(script.contains(LOGIN_METHOD_COOKIE_NAME));
        assert!(script.contains("email_one_time_code"));
    }
}
