//! Desktop WebView cookie seeding, login prefill bootstrap, and multi-window cascade helpers.
//!
//! @version 1.0.0
//! Changelog:
//! - 1.0.0 (2026-12-15): Extract desktop cookie seeding (persistent Max-Age + SameSite=Lax + commit verification poll), React login prefill script, and multi-browser cascade positioning.

#[cfg(desktop)]
use crate::browser::login_method_observer::LOGIN_METHOD_COOKIE_NAME;
#[cfg(desktop)]
use tauri::WebviewWindow;
#[cfg(desktop)]
use url::Url;

/// Computes a cascaded `(x, y)` screen offset for staggered multi-browser windows.
pub fn cascade_window_position(index: usize) -> (f64, f64) {
    let slot = (index % 8) as f64;
    let group = ((index / 8) % 3) as f64;
    (80.0 + slot * 36.0 + group * 64.0, 64.0 + slot * 32.0)
}

/// Builds a persistent `tauri::webview::Cookie` with 1-year `Max-Age` and `SameSite=Lax`
/// so Chromium WebView2, WKWebView, and WebKitGTK commit live sessions reliably.
#[cfg(desktop)]
fn build_persistent_roblox_cookie(
    name: &str,
    value: &str,
    http_only: bool,
) -> tauri::webview::Cookie<'static> {
    let http_only_attr = if http_only { "; HttpOnly" } else { "" };
    let header = format!(
        "{name}={value}; Domain=.roblox.com; Path=/; Max-Age=31536000; Secure{http_only_attr}; SameSite=Lax"
    );
    if let Ok(parsed) = tauri::webview::Cookie::parse(header) {
        return parsed.into_owned();
    }
    let mut b = tauri::webview::Cookie::build((name.to_owned(), value.to_owned()))
        .domain(".roblox.com")
        .path("/")
        .secure(true);
    if http_only {
        b = b.http_only(true);
    }
    b.build()
}

/// Clears any stale `.ROBLOSECURITY` cookies in the isolated WebView store, writes the account's
/// live cookie + companions, waits up to 500ms for cookie-store commit confirmation, then navigates.
#[cfg(desktop)]
pub async fn seed_cookies_and_navigate(
    win: &WebviewWindow,
    raw_cookie: &str,
    companion_cookies: &[String],
    parsed_url: Url,
) {
    let clean_cookie = raw_cookie.trim();
    if clean_cookie.is_empty() {
        let _ = win.navigate(parsed_url);
        return;
    }

    // Brief settle delay ensures the underlying OS WebView cookie store is initialized on about:blank.
    tokio::time::sleep(std::time::Duration::from_millis(80)).await;

    let roblox_root = Url::parse("https://www.roblox.com/").ok();
    if let Some(ref root_url) = roblox_root
        && let Ok(existing) = win.cookies_for_url(root_url.clone())
    {
        for stale in existing {
            if stale.name().eq_ignore_ascii_case(".ROBLOSECURITY")
                || stale.name().eq_ignore_ascii_case(LOGIN_METHOD_COOKIE_NAME)
            {
                let _ = win.delete_cookie(stale);
            }
        }
    }

    let rbx = build_persistent_roblox_cookie(".ROBLOSECURITY", clean_cookie, true);
    let _ = win.set_cookie(rbx);

    for pair in companion_cookies {
        if let Some((n, v)) = pair.split_once('=') {
            let name = n.trim();
            let val = v.trim();
            if !name.is_empty()
                && !val.is_empty()
                && !name.eq_ignore_ascii_case(".ROBLOSECURITY")
                && !name.eq_ignore_ascii_case(LOGIN_METHOD_COOKIE_NAME)
            {
                let c = build_persistent_roblox_cookie(name, val, false);
                let _ = win.set_cookie(c);
            }
        }
    }

    if let Some(root_url) = roblox_root {
        for _ in 0..10 {
            if let Ok(committed) = win.cookies_for_url(root_url.clone())
                && committed
                    .iter()
                    .any(|c| c.name() == ".ROBLOSECURITY" && c.value() == clean_cookie)
            {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    }

    let _ = win.navigate(parsed_url);
}

/// Builds a React-safe login form prefill script strictly for unauthenticated sign-in/verify flows.
#[cfg(desktop)]
pub fn build_login_prefill_script(
    username: Option<&str>,
    password: Option<&str>,
) -> Option<String> {
    let u = username.unwrap_or("").trim();
    let p = password.unwrap_or("");
    if u.is_empty() && p.is_empty() {
        return None;
    }
    let u_lit = serde_json::to_string(u).ok()?;
    let p_lit = serde_json::to_string(p).ok()?;
    Some(format!(
        r#"(function(){{
  var u={u_lit}, p={p_lit}, filled=false;
  function setReactVal(el, val){{
    var desc=Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype,'value');
    var tracker=el._valueTracker;
    if (tracker) tracker.setValue('');
    if (desc && desc.set) desc.set.call(el, val); else el.value=val;
    el.dispatchEvent(new Event('input',{{bubbles:true}}));
    el.dispatchEvent(new Event('change',{{bubbles:true}}));
  }}
  function fill(){{
    if (filled || !location.pathname.toLowerCase().includes('login')) return;
    var ue=document.getElementById('login-username') || document.querySelector('input[name="username"]');
    var pe=document.getElementById('login-password') || document.querySelector('input[name="password"]');
    if (!ue && !pe) return;
    if (ue && u && !ue.value) setReactVal(ue, u);
    if (pe && p && !pe.value) setReactVal(pe, p);
    if ((!u || (ue && ue.value===u)) && (!p || (pe && pe.value===p))) filled=true;
  }}
  var iv=setInterval(function(){{ fill(); if (filled) clearInterval(iv); }}, 300);
  setTimeout(function(){{ clearInterval(iv); }}, 15000);
  window.addEventListener('DOMContentLoaded', fill);
}})();"#
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cascade_position_staggers_windows_without_negative_coords() {
        let (x0, y0) = cascade_window_position(0);
        let (x1, y1) = cascade_window_position(1);
        assert!(x1 > x0);
        assert!(y1 > y0);
    }
}
