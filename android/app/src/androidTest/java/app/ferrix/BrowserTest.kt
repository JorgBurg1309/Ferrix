// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.ui.test.assert
import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.hasContentDescription
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performImeAction
import androidx.compose.ui.test.performTextInput
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** Runs on an emulator or phone with internet access (example.com, duckduckgo.com). */
class BrowserTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val browser get() = rule.activity.browser
    private val tab get() = browser.current!!

    /** Each test starts with one new tab. */
    @Before
    fun oneTab() {
        rule.runOnUiThread {
            browser.newTab()
            browser.tabs.filter { it !== browser.current }.forEach { browser.close(it) }
        }
        rule.waitForIdle()
    }

    private fun waitFor(what: String, timeoutMs: Long = 20_000, check: () -> Boolean) {
        try {
            rule.waitUntil(timeoutMs) { check() }
        } catch (e: Throwable) {
            throw AssertionError("timed out waiting for $what", e)
        }
    }

    private fun open(url: String) {
        rule.runOnUiThread { browser.load(tab, url) }
        waitFor("$url to load") { tab.progress == 100 && tab.title.isNotEmpty() && tab.url.startsWith(url) }
    }

    @Test
    fun opensAPage() {
        open("https://example.com/")
        assertEquals("Example Domain", tab.title)
        rule.onNodeWithTag("addressBar").assert(hasContentDescription("Address bar"))
        rule.onNode(hasText("example.com")).assertExists()
    }

    @Test
    fun searchesFromTheAddressBar() {
        rule.onNodeWithTag("addressBar").performClick()
        rule.onNodeWithTag("addressField").performTextInput("ferrix browser")
        rule.onAllNodesWithTag("suggestion").onFirst().assertExists()
        rule.onNodeWithTag("addressField").performImeAction()
        waitFor("the search page") { tab.url.startsWith("https://duckduckgo.com/") }
        assertTrue(tab.url, tab.url.contains("q=ferrix"))
    }

    @Test
    fun opensSwitchesAndClosesTabs() {
        val first = tab
        rule.onNodeWithTag("tabsButton").performClick()
        rule.onNodeWithTag("newTabButton").performClick()
        rule.waitForIdle()
        assertEquals(2, browser.tabs.size)
        val second = tab
        rule.runOnUiThread { browser.switchBy(-1) }
        assertTrue(tab === first)
        rule.onNodeWithTag("tabsButton").performClick()
        rule.onAllNodesWithTag("tabCard").assertCountEquals(2)
        rule.onAllNodes(hasContentDescription("Close tab")).onFirst().performClick()
        rule.waitForIdle()
        assertEquals(listOf(second), browser.tabs.toList())
    }

    @Test
    fun beadBlocksAKnownAdScript() {
        waitFor("Bead's filter lists") { browser.core.beadReady() }
        rule.runOnUiThread { browser.setBead(true) }
        val page = "https://example.com/"
        val ad = "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js"
        // Through the WebView: the page asks for the ad script, Bead answers instead of the network.
        rule.runOnUiThread {
            val wv = browser.webView(tab)
            tab.url = page
            wv.loadDataWithBaseURL(page, "<title>Ad test</title><script src='$ad'></script>", "text/html", "utf-8", page)
        }
        waitFor("the ad request to be blocked") { tab.blocked > 0 }
        // And the decision itself, through ferrix-core.
        browser.core.setPage(999u, page)
        assertTrue(browser.core.shouldBlock(false, 999u, ad, requestKind(ad, false, null)))
        assertFalse(browser.core.shouldBlock(false, 999u, "https://example.com/style.css", "stylesheet"))
    }

    @Test
    fun bookmarksAPage() {
        open("https://example.com/")
        browser.core.removeBookmark(tab.url)
        rule.onNodeWithTag("menuButton").performClick()
        rule.onNodeWithTag("bookmarkButton").performClick()
        assertTrue(browser.core.isBookmarked(tab.url))
        rule.runOnUiThread { browser.screen = Screen.Bookmarks }
        rule.onNodeWithTag("bookmarkList").assertExists()
        rule.onNodeWithText("Example Domain").assertExists()
        browser.core.removeBookmark(tab.url)
    }

    @Test
    fun privateTabsLeaveNoHistory() {
        browser.core.removeHistory("https://example.org/")
        rule.runOnUiThread { browser.newTab(private = true) }
        assertTrue(tab.private)
        rule.onNode(hasTestTag("addressBar")).assertExists()
        rule.runOnUiThread { browser.load(tab, "https://example.org/") }
        waitFor("the private page") { tab.progress == 100 && tab.title.isNotEmpty() }
        assertTrue(browser.core.history("example.org", 10u).isEmpty())
        rule.runOnUiThread { browser.close(tab) }
        assertTrue(browser.tabs.none { it.private })
    }

    @Test
    fun darkThemeReachesPages() {
        rule.runOnUiThread { browser.prefs.theme = "dark" }
        try {
            val page = "https://example.com/dark"
            rule.runOnUiThread {
                tab.url = page
                browser.webView(tab).loadDataWithBaseURL(page, "<script>document.title = matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light'</script>", "text/html", "utf-8", page)
            }
            waitFor("the page to see dark mode") { tab.title == "dark" }
        } finally {
            rule.runOnUiThread { browser.prefs.theme = "system" }
        }
    }

    @Test
    fun quickNewTabButton() {
        rule.onNodeWithTag("quickNewTab").performClick()
        rule.waitForIdle()
        assertEquals(2, browser.tabs.size)
        assertTrue(tab.isNewTab)
    }

    @Test
    fun addressBarOnTop() {
        rule.runOnUiThread { browser.prefs.barTop = true }
        try {
            open("https://example.com/")
            rule.onNodeWithTag("addressBar").performClick()
            rule.onNodeWithTag("addressField").assertExists()
        } finally {
            rule.runOnUiThread { browser.editing = false; browser.prefs.barTop = false }
        }
    }

    /** Only in builds with Servo (-Pferrix.servo=true). */
    @Test
    fun servoShowsAPage() {
        org.junit.Assume.assumeTrue(uniffi.ferrix_android.servoAvailable())
        open("https://example.com/")
        rule.runOnUiThread { tab.title = ""; browser.setServo(tab, true) }
        waitFor("Servo to load the page", 60_000) { tab.servoOpen && tab.title == "Example Domain" && tab.progress == 100 }
        rule.runOnUiThread { browser.load(tab, "https://example.org/") }
        waitFor("the second page", 60_000) { tab.url == "https://example.org/" && tab.canGoBack && tab.progress == 100 }
        rule.runOnUiThread { browser.goBack(tab) }
        waitFor("going back", 60_000) { tab.url == "https://example.com/" }
        // Back to the system WebView at the same address.
        rule.runOnUiThread { tab.title = ""; browser.setServo(tab, false) }
        waitFor("the WebView") { tab.title == "Example Domain" }
    }
}
