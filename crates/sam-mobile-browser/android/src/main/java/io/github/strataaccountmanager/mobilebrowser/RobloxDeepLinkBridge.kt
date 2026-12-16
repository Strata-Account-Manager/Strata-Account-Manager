// @version 1.0.0
// Changelog:
// - 1.0.0 (2026-12-16): Initial Android native Roblox deep-link dispatcher (Intent.ACTION_VIEW, setPackage, Intent.createChooser, FLAG_ACTIVITY_LAUNCH_ADJACENT, HTTPS fallback) and installed package / Work Profile scanner.

package io.github.strataaccountmanager.mobilebrowser

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.pm.ResolveInfo
import android.net.Uri
import android.os.Build
import android.os.UserManager
import app.tauri.annotation.InvokeArg
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import org.json.JSONArray
import org.json.JSONObject

@InvokeArg
class LaunchDeepLinkArgs {
    var uri: String = ""
    var fallbackHttpsUri: String? = null
    var androidPackage: String? = null
    var useChooser: Boolean = false
    var launchAdjacent: Boolean = false
    var chooserTitle: String? = null
}

internal object RobloxDeepLinkBridge {
    private val KNOWN_OFFICIAL_PACKAGES = listOf(
        "com.roblox.client" to "Roblox Global",
        "com.roblox.client.vnggames" to "Roblox VNG",
    )

    fun listInstalledPackages(activity: Activity, invoke: Invoke) {
        try {
            val pm = activity.packageManager
            val probe = Intent(Intent.ACTION_VIEW, Uri.parse("roblox://experiences/start?placeId=1818"))
            val resolved: List<ResolveInfo> = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                pm.queryIntentActivities(
                    probe,
                    PackageManager.ResolveInfoFlags.of(PackageManager.MATCH_DEFAULT_ONLY.toLong()),
                )
            } else {
                @Suppress("DEPRECATION")
                pm.queryIntentActivities(probe, PackageManager.MATCH_DEFAULT_ONLY)
            }

            val found = LinkedHashMap<String, String>()
            for (info in resolved) {
                val pkg = info.activityInfo?.packageName?.trim().orEmpty()
                if (pkg.isEmpty() || pkg == activity.packageName) continue
                val label = info.loadLabel(pm)?.toString()?.trim().takeUnless { it.isNullOrEmpty() } ?: pkg
                found[pkg] = label
            }

            for ((pkg, defaultLabel) in KNOWN_OFFICIAL_PACKAGES) {
                if (found.containsKey(pkg)) continue
                if (pm.getLaunchIntentForPackage(pkg) != null) {
                    val appLabel = try {
                        val appInfo = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                            pm.getApplicationInfo(pkg, PackageManager.ApplicationInfoFlags.of(0))
                        } else {
                            @Suppress("DEPRECATION")
                            pm.getApplicationInfo(pkg, 0)
                        }
                        pm.getApplicationLabel(appInfo)?.toString()?.trim()
                    } catch (_: Exception) {
                        null
                    }
                    found[pkg] = appLabel.takeUnless { it.isNullOrEmpty() } ?: defaultLabel
                }
            }

            val userProfilesCount = try {
                val um = activity.getSystemService(Context.USER_SERVICE) as? UserManager
                um?.userProfiles?.size ?: 1
            } catch (_: Exception) {
                1
            }

            val pkgArray = JSONArray()
            for ((pkg, label) in found) {
                val item = JSONObject()
                item.put("packageName", pkg)
                item.put("label", label)
                pkgArray.put(item)
            }

            val ret = JSObject()
            ret.put("packages", pkgArray)
            ret.put("hasMultipleUserProfiles", userProfilesCount > 1)
            ret.put("userProfileCount", userProfilesCount)
            invoke.resolve(ret)
        } catch (err: Exception) {
            invoke.reject("Failed scanning installed Android Roblox packages: ${err.message}")
        }
    }

    fun launchDeepLink(activity: Activity, invoke: Invoke) {
        val args = try {
            invoke.parseArgs(LaunchDeepLinkArgs::class.java)
        } catch (err: Exception) {
            invoke.reject("Invalid Android deep-link arguments: ${err.message}")
            return
        }

        val rawUri = args.uri.trim()
        if (rawUri.isEmpty()) {
            invoke.reject("Deep-link URI must not be empty")
            return
        }

        activity.runOnUiThread {
            val targetPkg = args.androidPackage?.trim().orEmpty()
            val forceChooser = args.useChooser || targetPkg.equals("__CHOOSER__", ignoreCase = true)

            fun buildIntent(pinPackage: String?): Intent {
                return Intent(Intent.ACTION_VIEW, Uri.parse(rawUri)).apply {
                    addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    if (args.launchAdjacent && Build.VERSION.SDK_INT >= Build.VERSION_CODES.N) {
                        addFlags(Intent.FLAG_ACTIVITY_LAUNCH_ADJACENT or Intent.FLAG_ACTIVITY_MULTIPLE_TASK)
                    }
                    if (!pinPackage.isNullOrEmpty()) {
                        setPackage(pinPackage)
                    }
                }
            }

            // 1. System Chooser mode (1-tap Personal vs Work Profile / OEM Dual Apps).
            if (forceChooser) {
                try {
                    val base = buildIntent(null)
                    val title = args.chooserTitle?.trim().takeUnless { it.isNullOrEmpty() }
                        ?: "Launch Roblox Instance"
                    activity.startActivity(Intent.createChooser(base, title))
                    invoke.resolve(resultObj(true, false, "android_intent_chooser", null, null))
                    return@runOnUiThread
                } catch (_: ActivityNotFoundException) {
                    // Fall through to HTTPS fallback.
                } catch (err: Exception) {
                    invoke.resolve(resultObj(false, false, "failed", null, err.message))
                    return@runOnUiThread
                }
            }

            // 2. Direct package-pinned launch (Global, VNG, or custom OS-cloned package).
            if (!forceChooser && targetPkg.isNotEmpty()) {
                try {
                    val pinned = buildIntent(targetPkg)
                    activity.startActivity(pinned)
                    invoke.resolve(resultObj(true, false, "android_intent_package", targetPkg, null))
                    return@runOnUiThread
                } catch (_: ActivityNotFoundException) {
                    // Retry without package pin below.
                } catch (err: Exception) {
                    invoke.resolve(resultObj(false, false, "failed", targetPkg, err.message))
                    return@runOnUiThread
                }
            }

            // 3. Unpinned `roblox://` intent fallback.
            try {
                val generic = buildIntent(null)
                activity.startActivity(generic)
                val usedFallback = targetPkg.isNotEmpty() && !forceChooser
                invoke.resolve(
                    resultObj(
                        true,
                        usedFallback,
                        "android_intent_default",
                        null,
                        if (usedFallback) "Selected package '$targetPkg' was unavailable; opened default Roblox handler." else null,
                    ),
                )
                return@runOnUiThread
            } catch (_: ActivityNotFoundException) {
                // Fall through to HTTPS browser fallback.
            } catch (err: Exception) {
                invoke.resolve(resultObj(false, false, "failed", null, err.message))
                return@runOnUiThread
            }

            // 4. Final HTTPS fallback (opens in system browser instead of crashing WebView).
            val httpsFallback = args.fallbackHttpsUri?.trim().orEmpty()
            if (httpsFallback.startsWith("https://", ignoreCase = true)) {
                try {
                    val browserIntent = Intent(Intent.ACTION_VIEW, Uri.parse(httpsFallback)).apply {
                        addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
                    }
                    activity.startActivity(browserIntent)
                    invoke.resolve(
                        resultObj(
                            true,
                            true,
                            "android_https_fallback",
                            null,
                            "No installed Roblox client responded to roblox://; opened HTTPS fallback.",
                        ),
                    )
                    return@runOnUiThread
                } catch (err: Exception) {
                    invoke.resolve(resultObj(false, true, "failed", null, err.message))
                    return@runOnUiThread
                }
            }

            invoke.resolve(
                resultObj(
                    false,
                    false,
                    "failed",
                    null,
                    "Roblox app is not installed on this Android device.",
                ),
            )
        }
    }

    private fun resultObj(
        launched: Boolean,
        usedFallback: Boolean,
        method: String,
        resolvedPackage: String?,
        errorDetail: String?,
    ): JSObject {
        val ret = JSObject()
        ret.put("launched", launched)
        ret.put("usedFallback", usedFallback)
        ret.put("method", method)
        if (resolvedPackage != null) ret.put("resolvedPackage", resolvedPackage)
        if (errorDetail != null) ret.put("errorDetail", errorDetail)
        return ret
    }
}
