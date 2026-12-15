// @version 1.0.2
// Changelog:
// - 1.0.2 (2026-12-15): Guard parseArgs with try/catch, apply fitsSystemWindows for Android 15 edge-to-edge cutout clearance, and report cookie capture only when token is fresh.
// - 1.0.1 (2026-12-14): Use React-safe native HTMLInputElement value setter + _valueTracker sync + SPA retry interval so clicking Log In never clears prefilled credentials.
// - 1.0.0 (2026-12-14): Initial native Android WebView modal sheet with CookieManager .ROBLOSECURITY capture, automatic dismissal, and immediate WebView memory cleanup.

package io.github.strataaccountmanager.mobilebrowser

import android.annotation.SuppressLint
import android.app.Activity
import android.app.Dialog
import android.graphics.Color
import android.os.Handler
import android.os.Looper
import android.view.Gravity
import android.view.ViewGroup
import android.webkit.CookieManager
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONObject

@InvokeArg
class OpenBrowserArgs {
    var url: String = "https://www.roblox.com/login"
    var accountTitle: String = "SAM Browser"
    var existingCookie: String? = null
    var prefillUsername: String? = null
    var prefillPassword: String? = null
    var captureAndClose: Boolean = true
}

@TauriPlugin
class SamMobileBrowserPlugin(private val activity: Activity) : Plugin(activity) {
    @SuppressLint("SetJavaScriptEnabled")
    @Command
    fun openBrowser(invoke: Invoke) {
        val args = try {
            invoke.parseArgs(OpenBrowserArgs::class.java)
        } catch (ex: Exception) {
            invoke.reject("Invalid mobile browser arguments: ${ex.message ?: "parse error"}")
            return
        }
        activity.runOnUiThread {
            val cookieManager = CookieManager.getInstance()
            cookieManager.setAcceptCookie(true)
            cookieManager.removeAllCookies {
                val existing = args.existingCookie?.trim()
                if (!existing.isNullOrEmpty()) {
                    cookieManager.setCookie(
                        "https://www.roblox.com",
                        ".ROBLOSECURITY=$existing; Domain=.roblox.com; Path=/; Secure; HttpOnly"
                    )
                    cookieManager.flush()
                }
                presentBrowserDialog(args, invoke, cookieManager)
            }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun presentBrowserDialog(
        args: OpenBrowserArgs,
        invoke: Invoke,
        cookieManager: CookieManager
    ) {
        val dialog = Dialog(activity, android.R.style.Theme_Black_NoTitleBar_Fullscreen)
        val root = LinearLayout(activity).apply {
            orientation = LinearLayout.VERTICAL
            fitsSystemWindows = true
            setBackgroundColor(Color.parseColor("#0B0E14"))
            layoutParams = ViewGroup.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.MATCH_PARENT
            )
        }

        val header = LinearLayout(activity).apply {
            orientation = LinearLayout.HORIZONTAL
            gravity = Gravity.CENTER_VERTICAL
            setPadding(32, 24, 24, 24)
            setBackgroundColor(Color.parseColor("#111622"))
        }

        val titleView = TextView(activity).apply {
            text = args.accountTitle
            setTextColor(Color.WHITE)
            textSize = 15f
            layoutParams = LinearLayout.LayoutParams(0, ViewGroup.LayoutParams.WRAP_CONTENT, 1f)
        }

        val closeBtn = Button(activity).apply {
            text = "Close"
            setTextColor(Color.WHITE)
            setBackgroundColor(Color.parseColor("#242B3D"))
        }

        header.addView(titleView)
        header.addView(closeBtn)

        val webView = WebView(activity).apply {
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                0,
                1f
            )
            settings.javaScriptEnabled = true
            settings.domStorageEnabled = true
            settings.databaseEnabled = true
        }
        cookieManager.setAcceptThirdPartyCookies(webView, true)

        val handler = Handler(Looper.getMainLooper())
        var completed = false

        fun extractRoblosecurity(): String? {
            val raw = cookieManager.getCookie("https://www.roblox.com") ?: return null
            for (part in raw.split(";")) {
                val trimmed = part.trim()
                if (trimmed.startsWith(".ROBLOSECURITY=")) {
                    val value = trimmed.removePrefix(".ROBLOSECURITY=").trim()
                    if (value.length > 20) return value
                }
            }
            return null
        }

        lateinit var pollRunnable: Runnable

        fun finishAndRelease(captured: Boolean, token: String?) {
            if (completed) return
            completed = true
            handler.removeCallbacks(pollRunnable)
            cookieManager.removeAllCookies(null)
            cookieManager.flush()
            webView.stopLoading()
            webView.clearHistory()
            webView.clearCache(true)
            webView.loadUrl("about:blank")
            (webView.parent as? ViewGroup)?.removeView(webView)
            webView.destroy()
            if (dialog.isShowing) dialog.dismiss()

            val ret = JSObject()
            ret.put("captured", captured)
            ret.put("closed", true)
            if (token != null) ret.put("cookie", token)
            invoke.resolve(ret)
        }

        pollRunnable = Runnable {
            if (completed) return@Runnable
            val found = extractRoblosecurity()
            val isFresh = found != null && (args.existingCookie.isNullOrEmpty() || found != args.existingCookie)
            if (args.captureAndClose && isFresh) {
                finishAndRelease(true, found)
            } else {
                handler.postDelayed(pollRunnable, 800L)
            }
        }

        closeBtn.setOnClickListener {
            val found = extractRoblosecurity()
            val fresh = found != null && (args.existingCookie.isNullOrEmpty() || found != args.existingCookie)
            finishAndRelease(fresh, if (fresh) found else null)
        }
        dialog.setOnCancelListener {
            val found = extractRoblosecurity()
            val fresh = found != null && (args.existingCookie.isNullOrEmpty() || found != args.existingCookie)
            finishAndRelease(fresh, if (fresh) found else null)
        }

        webView.webViewClient = object : WebViewClient() {
            override fun onPageFinished(view: WebView?, url: String?) {
                super.onPageFinished(view, url)
                val found = extractRoblosecurity()
                val isFresh = found != null && (args.existingCookie.isNullOrEmpty() || found != args.existingCookie)
                if (args.captureAndClose && isFresh) {
                    finishAndRelease(true, found)
                    return
                }
                if (url?.lowercase()?.contains("/login") == true) {
                    val u = args.prefillUsername.orEmpty()
                    val p = args.prefillPassword.orEmpty()
                    if (u.isNotEmpty() || p.isNotEmpty()) {
                        val uLit = JSONObject.quote(u)
                        val pLit = JSONObject.quote(p)
                        val js = """
                            (function(){
                              var u = $uLit, p = $pLit, filled = false;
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
                        """.trimIndent()
                        view?.evaluateJavascript(js, null)
                    }
                }
            }
        }

        root.addView(header)
        root.addView(webView)
        dialog.setContentView(root)
        dialog.show()
        webView.loadUrl(args.url)
        handler.postDelayed(pollRunnable, 800L)
    }
}
