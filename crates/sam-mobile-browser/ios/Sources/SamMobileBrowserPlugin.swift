// @version 1.0.4
// Changelog:
// - 1.0.4 (2026-12-15): Inject document_start HBA P-256 seed script via WKUserScript, seed existing companion cookies, and return captured companion cookies alongside .ROBLOSECURITY.
// - 1.0.3 (2026-12-15): Avoid reporting unchanged existingCookie as freshly captured when closing a live session manually.
// - 1.0.2 (2026-12-14): Use React-safe native HTMLInputElement value setter + _valueTracker sync + SPA retry interval so clicking Log In never clears prefilled credentials.
// - 1.0.1 (2026-12-14): Mark @_cdecl initPlugin public for modern Xcode release linking, return strongly typed Encodable MobileBrowserResult, and use allowsContentJavaScript for iOS 15+.
// - 1.0.0 (2026-12-14): Initial native iOS WKWebView modal sheet with nonPersistent cookie store, automatic .ROBLOSECURITY capture, dismissal, and RAM release.

import SwiftRs
import Tauri
import UIKit
import WebKit

private struct OpenBrowserArgs: Decodable {
    let url: String
    let accountTitle: String
    let existingCookie: String?
    let companionCookies: [String]?
    let hbaSeedScript: String?
    let prefillUsername: String?
    let prefillPassword: String?
    let captureAndClose: Bool
}

private struct MobileBrowserResult: Encodable {
    let captured: Bool
    let cookie: String?
    let companionCookies: [String]
    let closed: Bool
}

private final class SamLoginWebViewController: UIViewController, WKNavigationDelegate, WKHTTPCookieStoreObserver {
    private let args: OpenBrowserArgs
    private let onComplete: (Bool, String?, [String]) -> Void
    private var webView: WKWebView?
    private var dataStore: WKWebsiteDataStore?
    private var finished = false

    init(args: OpenBrowserArgs, onComplete: @escaping (Bool, String?, [String]) -> Void) {
        self.args = args
        self.onComplete = onComplete
        super.init(nibName: nil, bundle: nil)
    }

    required init?(coder: NSCoder) {
        return nil
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        view.backgroundColor = UIColor(red: 0.04, green: 0.05, blue: 0.08, alpha: 1.0)
        title = args.accountTitle
        navigationItem.leftBarButtonItem = UIBarButtonItem(
            barButtonSystemItem: .close,
            target: self,
            action: #selector(handleManualClose)
        )

        let store = WKWebsiteDataStore.nonPersistent()
        self.dataStore = store
        let config = WKWebViewConfiguration()
        config.websiteDataStore = store
        config.defaultWebpagePreferences.allowsContentJavaScript = true

        if let hbaScript = args.hbaSeedScript, !hbaScript.isEmpty {
            let hbaUserScript = WKUserScript(source: hbaScript, injectionTime: .atDocumentStart, forMainFrameOnly: false)
            config.userContentController.addUserScript(hbaUserScript)
        }

        if let script = buildPrefillScript() {
            let userScript = WKUserScript(source: script, injectionTime: .atDocumentEnd, forMainFrameOnly: true)
            config.userContentController.addUserScript(userScript)
        }

        let wv = WKWebView(frame: .zero, configuration: config)
        wv.translatesAutoresizingMaskIntoConstraints = false
        wv.navigationDelegate = self
        wv.customUserAgent = "Mozilla/5.0 (iPhone; CPU iPhone OS 17_5 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.5 Mobile/15E148 Safari/604.1"
        view.addSubview(wv)
        NSLayoutConstraint.activate([
            wv.topAnchor.constraint(equalTo: view.safeAreaLayoutGuide.topAnchor),
            wv.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            wv.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            wv.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        self.webView = wv

        store.httpCookieStore.add(self)

        let loadTarget = { [weak self] in
            guard let self = self, let targetUrl = URL(string: self.args.url) else { return }
            self.webView?.load(URLRequest(url: targetUrl))
        }

        if let existing = args.existingCookie, !existing.isEmpty,
           let cookie = HTTPCookie(properties: [
               .domain: ".roblox.com",
               .path: "/",
               .name: ".ROBLOSECURITY",
               .value: existing,
               .secure: "TRUE",
               .expires: Date().addingTimeInterval(365 * 24 * 3600),
           ]) {
            let group = DispatchGroup()
            group.enter()
            store.httpCookieStore.setCookie(cookie) { group.leave() }
            for raw in args.companionCookies ?? [] {
                let parts = raw.split(separator: "=", maxSplits: 1).map(String.init)
                if parts.count == 2,
                   let c = HTTPCookie(properties: [
                       .domain: ".roblox.com",
                       .path: "/",
                       .name: parts[0].trimmingCharacters(in: .whitespaces),
                       .value: parts[1].trimmingCharacters(in: .whitespaces),
                       .secure: "TRUE",
                       .expires: Date().addingTimeInterval(365 * 24 * 3600),
                   ]) {
                    group.enter()
                    store.httpCookieStore.setCookie(c) { group.leave() }
                }
            }
            group.notify(queue: .main) { loadTarget() }
        } else {
            loadTarget()
        }
    }

    private func buildPrefillScript() -> String? {
        let u = args.prefillUsername ?? ""
        let p = args.prefillPassword ?? ""
        if u.isEmpty && p.isEmpty { return nil }
        guard let uJson = try? JSONSerialization.data(withJSONObject: [u]),
              let pJson = try? JSONSerialization.data(withJSONObject: [p]),
              let uStr = String(data: uJson, encoding: .utf8),
              let pStr = String(data: pJson, encoding: .utf8) else { return nil }
        return """
        (function(){
          var u = (\(uStr))[0], p = (\(pStr))[0], filled = false;
          function setReactVal(el, val){
            var desc = Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value');
            var tracker = el._valueTracker;
            if (tracker) tracker.setValue('');
            if (desc && desc.set) desc.set.call(el, val); else el.value = val;
            el.dispatchEvent(new Event('input', { bubbles: true }));
            el.dispatchEvent(new Event('change', { bubbles: true }));
          }
          function fill(){
            if (filled || !location.pathname.toLowerCase().includes('login')) return;
            var ue = document.getElementById('login-username') || document.querySelector('input[name="username"]');
            var pe = document.getElementById('login-password') || document.querySelector('input[name="password"]');
            if (!ue && !pe) return;
            if (ue && u && !ue.value) setReactVal(ue, u);
            if (pe && p && !pe.value) setReactVal(pe, p);
            if ((!u || (ue && ue.value === u)) && (!p || (pe && pe.value === p))) filled = true;
          }
          var iv = setInterval(function(){ fill(); if (filled) clearInterval(iv); }, 300);
          setTimeout(function(){ clearInterval(iv); }, 15000);
          fill();
        })();
        """
    }

    func cookiesDidChange(in cookieStore: WKHTTPCookieStore) {
        inspectCookies(in: cookieStore, forceComplete: false)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        if let store = dataStore?.httpCookieStore {
            inspectCookies(in: store, forceComplete: false)
        }
    }

    @objc private func handleManualClose() {
        if let store = dataStore?.httpCookieStore {
            inspectCookies(in: store, forceComplete: true)
        } else {
            finishAndRelease(captured: false, cookie: nil, companions: [])
        }
    }

    private func inspectCookies(in cookieStore: WKHTTPCookieStore, forceComplete: Bool) {
        guard !finished else { return }
        cookieStore.getAllCookies { [weak self] cookies in
            guard let self = self, !self.finished else { return }
            let token = cookies.first(where: {
                $0.name == ".ROBLOSECURITY" && $0.domain.lowercased().contains("roblox.com") && $0.value.count > 20
            })?.value
            let companions = cookies.compactMap { c -> String? in
                guard c.domain.lowercased().contains("roblox.com"), c.name != ".ROBLOSECURITY", !c.value.isEmpty else { return nil }
                return "\(c.name)=\(c.value)"
            }

            let isFresh = token != nil && (self.args.existingCookie == nil || token != self.args.existingCookie)
            if self.args.captureAndClose && isFresh {
                DispatchQueue.main.async {
                    self.finishAndRelease(captured: true, cookie: token, companions: companions)
                }
            } else if forceComplete {
                DispatchQueue.main.async {
                    self.finishAndRelease(captured: isFresh, cookie: isFresh ? token : nil, companions: isFresh ? companions : [])
                }
            }
        }
    }

    private func finishAndRelease(captured: Bool, cookie: String?, companions: [String]) {
        guard !finished else { return }
        finished = true
        if let store = dataStore {
            store.httpCookieStore.remove(self)
            let allTypes = WKWebsiteDataStore.allWebsiteDataTypes()
            store.removeData(ofTypes: allTypes, modifiedSince: .distantPast) {}
        }
        webView?.stopLoading()
        webView?.navigationDelegate = nil
        webView?.removeFromSuperview()
        webView = nil
        dataStore = nil
        dismiss(animated: true) { [onComplete] in
            onComplete(captured, cookie, companions)
        }
    }
}

class SamMobileBrowserPlugin: Plugin {
    @objc public func openBrowser(_ invoke: Invoke) {
        do {
            let args = try invoke.parseArgs(OpenBrowserArgs.self)
            DispatchQueue.main.async {
                guard let rootVc = self.topViewController() else {
                    invoke.reject("No active iOS view controller available")
                    return
                }
                let browserVc = SamLoginWebViewController(args: args) { captured, cookie, companions in
                    invoke.resolve(MobileBrowserResult(captured: captured, cookie: cookie, companionCookies: companions, closed: true))
                }
                let nav = UINavigationController(rootViewController: browserVc)
                nav.modalPresentationStyle = .fullScreen
                nav.overrideUserInterfaceStyle = .dark
                rootVc.present(nav, animated: true)
            }
        } catch {
            invoke.reject("Invalid mobile browser arguments: \(error.localizedDescription)")
        }
    }

    private func topViewController() -> UIViewController? {
        let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
        let keyWindow = scenes.flatMap { $0.windows }.first(where: { $0.isKeyWindow })
        var top = keyWindow?.rootViewController
        while let presented = top?.presentedViewController {
            top = presented
        }
        return top
    }
}

@_cdecl("init_plugin_sam_mobile_browser")
public func initPlugin() -> Plugin {
    return SamMobileBrowserPlugin()
}
