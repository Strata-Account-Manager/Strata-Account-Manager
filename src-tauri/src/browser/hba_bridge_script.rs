//! Pre-seeded WebCrypto + IndexedDB (`hbaDB`) initialization script for isolated 5-OS WebViews.
//!
//! Seeds a Rust-owned ECDSA P-256 keypair into the browser before Roblox's login or page scripts
//! execute so that:
//! - Fresh sign-ins bind the newly issued `.ROBLOSECURITY` cookie directly to SAM's vault keypair.
//! - Existing HBA-bound live sessions open already signed in and emit matching `x-bound-auth-token` signatures.
//!
//! @version 1.0.2
//! Changelog:
//! - 1.0.2 (2026-12-15): Add prepare_account_hba_assets helper shared by single and multi-browser launch commands.
//! - 1.0.1 (2026-12-15): Restrict HBA bootstrap execution strictly to roblox.com origins so about:blank cookie seeding never initializes an invalid IndexedDB origin.
//! - 1.0.0 (2026-12-15): Initial HbaBridgeScript builder supporting FreshLogin (wipe stale hbaDB + hook generateKey) and ExistingSession (seed hbaDB + hook generateKey).

use sam_core::account::AccountRecord;
use sam_core::security::{HbaJwkExport, HbaKeyPair, SecretString};

/// Prepares `(hba_private_key_pkcs8, document_start_seed_script)` for either browsing a live
/// account (`is_live = true`) or signing in / re-binding a fresh HBA keypair (`is_live = false`).
pub fn prepare_account_hba_assets(
    rec: Option<&AccountRecord>,
    is_live: bool,
) -> (Option<SecretString>, Option<String>) {
    if is_live {
        match rec
            .and_then(|r| r.hba_private_key_pkcs8.as_ref())
            .and_then(|k| HbaKeyPair::from_pkcs8_base64(k).ok())
        {
            Some(kp) => (
                Some(kp.to_pkcs8_base64()),
                build_hba_seed_script(&kp, HbaSeedMode::ExistingSession),
            ),
            None => (None, None),
        }
    } else {
        match HbaKeyPair::generate() {
            Ok(kp) => (
                Some(kp.to_pkcs8_base64()),
                build_hba_seed_script(&kp, HbaSeedMode::FreshLogin),
            ),
            Err(_) => (None, None),
        }
    }
}

/// Controls how [`build_hba_seed_script`] prepares `IndexedDB` (`hbaDB`) before Roblox scripts run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HbaSeedMode {
    /// Clears any stale `hbaDB` from previous profile runs and intercepts `generateKey` with SAM's fresh keypair.
    FreshLogin,
    /// Seeds SAM's existing vault keypair directly into `hbaDB` and intercepts `generateKey` so browsing matches SAM's HBA key.
    ExistingSession,
}

/// Generates an ephemeral `document_start` JavaScript bootstrap that imports `keypair`'s JWK
/// strictly in RAM (never logged or written to DOM/localStorage) as a non-extractable WebCrypto
/// `CryptoKeyPair` and exposes it to Roblox's HBA `hbaDB` / `crypto.subtle.generateKey` flow.
pub fn build_hba_seed_script(keypair: &HbaKeyPair, mode: HbaSeedMode) -> Option<String> {
    let jwk: HbaJwkExport = keypair.export_jwk().ok()?;
    let x_lit = serde_json::to_string(&jwk.x).ok()?;
    let y_lit = serde_json::to_string(&jwk.y).ok()?;
    let d_lit = serde_json::to_string(jwk.d.expose_secret()).ok()?;
    let wipe_first = matches!(mode, HbaSeedMode::FreshLogin);

    Some(format!(
        r#"(function(){{
  var host = (window.location && window.location.hostname ? window.location.hostname : "").toLowerCase();
  if (host !== "roblox.com" && !host.endsWith(".roblox.com")) return;
  if (window.__samHbaHooked) return;
  window.__samHbaHooked = true;
  if (!window.crypto || !window.crypto.subtle) return;
  var subtle = window.crypto.subtle;
  var origGen = subtle.generateKey.bind(subtle);
  var origImport = subtle.importKey.bind(subtle);
  var x = {x_lit}, y = {y_lit}, d = {d_lit};
  var pairPromise = null;
  function getSeededPair(){{
    if (pairPromise) return pairPromise;
    var privJwk = {{ kty: "EC", crv: "P-256", x: x, y: y, d: d, ext: false, key_ops: ["sign"] }};
    var pubJwk  = {{ kty: "EC", crv: "P-256", x: x, y: y, ext: true, key_ops: ["verify"] }};
    var alg = {{ name: "ECDSA", namedCurve: "P-256" }};
    pairPromise = Promise.all([
      origImport("jwk", privJwk, alg, false, ["sign"]),
      origImport("jwk", pubJwk, alg, true, ["verify"])
    ]).then(function(keys){{
      return {{ privateKey: keys[0], publicKey: keys[1] }};
    }});
    return pairPromise;
  }}
  function seedIndexedDb(){{
    if (!window.indexedDB) return;
    getSeededPair().then(function(pair){{
      var openAndWrite = function(){{
        try {{
          var req = window.indexedDB.open("hbaDB", 1);
          req.onupgradeneeded = function(ev){{
            var db = ev.target.result;
            if (!db.objectStoreNames.contains("hbaObjectStore")) {{
              db.createObjectStore("hbaObjectStore");
            }}
          }};
          req.onsuccess = function(){{
            try {{
              var db = req.result;
              if (db.objectStoreNames.contains("hbaObjectStore")) {{
                var tx = db.transaction("hbaObjectStore", "readwrite");
                tx.objectStore("hbaObjectStore").put(pair, "hba_keys");
                tx.oncomplete = function(){{ db.close(); }};
              }} else {{
                db.close();
              }}
            }} catch (_) {{}}
          }};
        }} catch (_) {{}}
      }};
      if ({wipe_first}) {{
        try {{
          var del = window.indexedDB.deleteDatabase("hbaDB");
          del.onsuccess = openAndWrite;
          del.onerror = openAndWrite;
          del.onblocked = openAndWrite;
        }} catch (_) {{ openAndWrite(); }}
      }} else {{
        openAndWrite();
      }}
    }}).catch(function(){{}});
  }}
  subtle.generateKey = function(algorithm, extractable, keyUsages){{
    try {{
      var name = typeof algorithm === "string" ? algorithm : (algorithm && algorithm.name);
      var curve = algorithm && algorithm.namedCurve;
      if (name && name.toUpperCase() === "ECDSA" && curve === "P-256") {{
        return getSeededPair();
      }}
    }} catch (_) {{}}
    return origGen(algorithm, extractable, keyUsages);
  }};
  seedIndexedDb();
}})();"#
    ))
}
