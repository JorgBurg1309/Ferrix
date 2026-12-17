package app.ferrix

import android.graphics.Bitmap
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performTextInput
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
        val dir = File(rule.activity.getExternalFilesDir(null), "screenshots").apply { mkdirs() }
        File(dir, "$prefix$name.png").outputStream().use { bmp.compress(Bitmap.CompressFormat.PNG, 100, it) }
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
}
