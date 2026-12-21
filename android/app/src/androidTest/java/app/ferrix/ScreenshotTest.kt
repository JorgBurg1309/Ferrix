// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.graphics.Bitmap
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Rule
import org.junit.Test
import java.io.File

/**
 * Every screen in light and dark, saved on the device in the app's external files folder
 * (screenshots/<theme>-<screen>.png); pull them with
 * `adb pull /sdcard/Android/data/app.ferrix/files/screenshots`.
 */
class ScreenshotTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val b get() = rule.activity.browser
    // "wide-" when run on a screen resized like an unfolded foldable (adb shell wm size).
    private val prefix = InstrumentationRegistry.getArguments().getString("prefix", "")

    private fun shot(name: String) {
        rule.waitForIdle()
        Thread.sleep(800)
        val bmp = InstrumentationRegistry.getInstrumentation().uiAutomation.takeScreenshot() ?: return
        // The prefix goes on the file name, after any folder ("tabs-v2/font13-light-grid").
        val path = if ('/' in name) name.substringBeforeLast('/') + "/" + prefix + name.substringAfterLast('/') else prefix + name
        val file = File(File(rule.activity.getExternalFilesDir(null), "screenshots"), "$path.png")
        file.parentFile?.mkdirs()
        file.outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
    }

    private fun ui(block: () -> Unit) {
        rule.runOnUiThread(block)
        rule.waitForIdle()
    }

    @Test
    fun everyScreen() {
        for (theme in listOf("light", "dark")) {
            ui {
                b.prefs.theme = theme
                b.newTab()
                b.tabs.filter { it !== b.current }.forEach { b.close(it) }
            }
            shot("$theme-newtab")
            ui { b.load(b.current!!, "https://en.wikipedia.org/wiki/Sunset") }
            rule.waitUntil(30_000) { b.current!!.progress == 100 && b.current!!.title.isNotEmpty() }
            Thread.sleep(2000)
            ui { b.core.addBookmark(b.current!!.title, b.current!!.url) }
            shot("$theme-page")
            ui { b.finding = true }
            shot("$theme-find")
            ui { b.stopFind(); b.editing = true }
            rule.onNodeWithTag("addressField").performTextInput("sun")
            Thread.sleep(1500)
            shot("$theme-suggestions")
            ui { b.editing = false; b.newTab("https://example.com/") }
            rule.waitUntil(30_000) { b.current!!.progress == 100 }
            ui { b.capture(b.current!!); b.screen = Screen.Tabs }
            shot("$theme-tabs")
            ui { b.screen = Screen.Bookmarks }
            shot("$theme-bookmarks")
            ui { b.screen = Screen.History }
            shot("$theme-history")
            ui { b.screen = Screen.Settings }
            shot("$theme-settings")
            ui { b.newTab(private = true) }
            shot("$theme-private-newtab")
            ui { b.load(b.current!!, "https://en.wikipedia.org/wiki/Private_browsing") }
            rule.waitUntil(30_000) { b.current!!.progress == 100 && b.current!!.title.isNotEmpty() }
            Thread.sleep(2000)
            shot("$theme-private-page")
            ui { b.close(b.current!!) }
            if (prefix.isEmpty()) {
                // The address bar on top (setting).
                ui { b.prefs.barTop = true; b.select(b.tabs.first { !it.private && !it.isNewTab }) }
                shot("$theme-page-top")
                ui { b.newTab() }
                shot("$theme-newtab-top")
                ui { b.prefs.barTop = false }
            }
            // Last: the menu sheet is its own window, closed with a real Back key.
            rule.onNodeWithTag("menuButton").performClick()
            shot("$theme-menu")
            InstrumentationRegistry.getInstrumentation().sendKeyDownUpSync(android.view.KeyEvent.KEYCODE_BACK)
            rule.waitForIdle()
        }
        ui { b.prefs.theme = "system" }
    }

    /** The tab screen (design A2/A3) in its states, into screenshots/tabs-v2/<prefix><name>.png. */
    @Test
    fun tabsV2() {
        val pages = listOf(
            "https://en.wikipedia.org/wiki/Sunset" to "Research",
            "https://servo.org/" to "Research",
            "https://example.com/" to "",
            "https://html.duckduckgo.com/html/?q=rust+webview" to "",
            "https://github.com/servo/servo" to "",
            "https://docs.rs/serde" to "",
        )
        ui {
            b.newTab()
            b.tabs.filter { it !== b.current }.forEach { b.close(it) }
        }
        val first = b.current!!
        for ((i, p) in pages.withIndex()) {
            ui { if (i == 0) b.load(first, p.first) else b.newTab(p.first) }
            rule.waitUntil(30_000) { b.current!!.progress == 100 && b.current!!.title.isNotEmpty() }
            Thread.sleep(1500)
            ui {
                val t = b.current!!
                b.capture(t)
                t.group = p.second
            }
        }
        ui { b.select(b.tabs.first { it.url.startsWith("https://example.com") }); b.screen = Screen.Tabs }
        fun tabsShot(name: String) = shot("tabs-v2/$name")
        for (theme in listOf("light", "dark")) {
            ui { b.prefs.theme = theme }
            tabsShot("$theme-grid")
            // Select mode with two tabs selected.
            rule.onNodeWithTag("selectButton").performClick()
            rule.onAllNodesWithTag("tabCard")[0].performClick()
            rule.onAllNodesWithTag("tabCard")[1].performClick()
            tabsShot("$theme-select")
            rule.onNodeWithTag("exitSelect").performClick()
            rule.onNodeWithTag("groupStack").performClick()
            tabsShot("$theme-group")
            rule.onNodeWithTag("groupBack").performClick()
            ui { b.newTab(private = true) }
            ui { b.screen = Screen.Tabs }
            rule.onNodeWithTag("privateTabsToggle").performClick()
            tabsShot("$theme-private")
            ui { b.close(b.current!!); b.screen = Screen.Tabs }
            rule.onNodeWithTag("segmentPc").performClick()
            tabsShot("$theme-pc")
            rule.onNodeWithTag("segmentTabs").performClick()
        }
        ui { b.prefs.theme = "system"; b.screen = Screen.Browser }
    }

    private fun shell(cmd: String) {
        InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(cmd).close()
        Thread.sleep(1500)
        rule.waitForIdle()
    }

    /** The Android fixes (2): screenshots/fixes-2/<name>.png. Needs the internet (real pages). */
    @Test
    fun fixes2() {
        fun fixShot(name: String) = shot("fixes-2/$name")
        val pages = listOf(
            "https://en.wikipedia.org/wiki/Sunset" to "Research",
            "https://servo.org/" to "Research",
            "https://example.com/" to "",
            "https://docs.rs/serde" to "",
        )
        ui {
            b.prefs.theme = "dark"
            b.newTab()
            b.tabs.filter { it !== b.current }.forEach { b.close(it) }
        }
        val first = b.current!!
        for ((i, p) in pages.withIndex()) {
            ui { if (i == 0) b.load(first, p.first) else b.newTab(p.first) }
            rule.waitUntil(30_000) { b.current!!.progress == 100 && b.current!!.title.isNotEmpty() }
            Thread.sleep(1500)
            ui { b.capture(b.current!!); b.current!!.group = p.second }
        }
        try {
            // Folded (a foldable's outer screen), at the default and the largest display size.
            shell("wm size 904x2316")
            shell("wm density 420")
            ui { b.screen = Screen.Tabs }
            fixShot("folded-tabs")
            shell("wm density 540")
            ui { b.screen = Screen.Tabs }
            fixShot("folded-tabs-largest")
            // New tab from the tab screen, after its zoom-in.
            rule.onNodeWithTag("newTabButton").performClick()
            Thread.sleep(1000)
            fixShot("new-tab-after-animation")
            // Unfolded, on a tab of the group: the strip shows the group's label.
            shell("wm size 1800x2000")
            shell("wm density 420")
            ui { b.select(b.tabs.first { it.group == "Research" }) }
            fixShot("unfolded-group-in-strip")
            ui { b.prefs.theme = "light" }
            fixShot("unfolded-group-in-strip-light")
            ui { b.prefs.theme = "dark"; b.screen = Screen.Tabs }
            fixShot("unfolded-tabs")
        } finally {
            shell("wm size reset")
            shell("wm density reset")
        }
        // Settings > Open-source licenses, light and dark.
        for (theme in listOf("light", "dark")) {
            ui { b.prefs.theme = theme; b.screen = Screen.Licenses }
            rule.waitUntil(10_000) { rule.onAllNodesWithTag("licenseRow").fetchSemanticsNodes().isNotEmpty() }
            fixShot("licenses-$theme")
            rule.onNodeWithTag("licenseSearch").performTextReplacement("servo")
            rule.onAllNodesWithTag("licenseRow")[0].performClick()
            fixShot("license-text-$theme")
            ui { rule.activity.onBackPressedDispatcher.onBackPressed() }
        }
        ui { b.prefs.theme = "system"; b.screen = Screen.Browser }
    }
}
