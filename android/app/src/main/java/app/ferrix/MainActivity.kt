// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.app.SearchManager
import android.app.UiModeManager
import android.content.Intent
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.webkit.CookieManager
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.runtime.LaunchedEffect
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen

class MainActivity : ComponentActivity() {
    lateinit var browser: Browser

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        browser = Browser(this)
        handle(intent)
        setContent {
            val dark = when (browser.prefs.theme) {
                "light" -> false
                "dark" -> true
                else -> isSystemInDarkTheme()
            } || browser.current?.private == true
            // The new tab scene is dark in both themes: light status bar icons over it (unless the address bar is on top).
            val sceneOnTop = !browser.prefs.barTop && !isWide()
            val darkTop = dark || (sceneOnTop && browser.current?.isNewTab == true && browser.screen == Screen.Browser && !browser.editing)
            // Edge to edge, with status and navigation bar icons that suit the theme.
            LaunchedEffect(dark, darkTop) {
                fun style(d: Boolean) = if (d) SystemBarStyle.dark(Color.TRANSPARENT) else SystemBarStyle.light(Color.TRANSPARENT, Color.TRANSPARENT)
                enableEdgeToEdge(style(darkTop), style(dark))
            }
            // Web pages follow the app's night mode (prefers-color-scheme); keep it in step with the setting.
            LaunchedEffect(browser.prefs.theme) {
                if (Build.VERSION.SDK_INT >= 31) getSystemService(UiModeManager::class.java).setApplicationNightMode(
                    when (browser.prefs.theme) {
                        "light" -> UiModeManager.MODE_NIGHT_NO
                        "dark" -> UiModeManager.MODE_NIGHT_YES
                        else -> UiModeManager.MODE_NIGHT_AUTO
                    }
                )
            }
            BrowserScreen(browser)
        }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        handle(intent)
    }

    /** Links from other apps, web searches and shared text each open in a new tab. */
    private fun handle(intent: Intent?) {
        val input = when (intent?.action) {
            Intent.ACTION_VIEW -> intent.dataString
            Intent.ACTION_WEB_SEARCH -> intent.getStringExtra(SearchManager.QUERY)
            Intent.ACTION_SEND -> intent.getStringExtra(Intent.EXTRA_TEXT)
            else -> null
        }
        if (!input.isNullOrBlank()) browser.newTab(input)
    }

    override fun onResume() {
        super.onResume()
        // Catch up with the other devices whenever Ferrix comes to the front.
        browser.app.sync.refresh()
        browser.core.syncNow()
    }

    override fun onPause() {
        super.onPause()
        browser.save()
        browser.core.flush()
        CookieManager.getInstance().flush()
    }

    override fun onDestroy() {
        if (isFinishing) browser.destroy()
        super.onDestroy()
    }
}
