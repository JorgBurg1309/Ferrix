// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Rule
import org.junit.Test

/**
 * End to end with Ferrix for Windows: run only with `-e pair <QR text>` while the PC shows its
 * pairing code (RB_SYNC_LOCAL=1, the emulator reaches it at 10.0.2.2). The PC opens example.com
 * and confirms the code; this side pairs, adds a bookmark, sends a tab, and waits for the PC's tabs.
 */
class SyncE2ETest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val sync get() = rule.activity.browser.app.sync
    private val core get() = rule.activity.browser.core

    private fun waitFor(what: String, seconds: Long, check: () -> Boolean) {
        try {
            rule.waitUntil(seconds * 1000) { check() }
        } catch (e: Throwable) {
            throw AssertionError("timed out waiting for $what (pairing error: '${sync.pairingError}', devices: ${sync.devices})", e)
        }
    }

    /** Only with `-e update <name in the cache folder>`, a newer build with the same key: Android asks
     *  to confirm, and this process ends when it installs. */
    @Test
    fun installsAnUpdate() {
        val apk = InstrumentationRegistry.getArguments().getString("update")
        assumeTrue(apk != null)
        rule.activity.browser.updater.start(java.io.File(rule.activity.cacheDir, apk!!))
        Thread.sleep(60_000)
    }

    @Test
    fun pairsWithThePcAndSyncs() {
        val uri = InstrumentationRegistry.getArguments().getString("pair")
        assumeTrue(uri != null)
        rule.runOnUiThread { sync.pair(uri!!) }
        waitFor("the pairing code", 30) { sync.pairing != null }
        rule.runOnUiThread { sync.confirm(true) }
        waitFor("the PC in the device list", 90) { sync.devices.isNotEmpty() }
        val pc = sync.devices.first()
        assertTrue(pc.kind == "windows")
        core.addBookmark("From the phone", "https://phone-bookmark.test/")
        core.syncSendTab(pc.id, "https://example.org/", "Sent from the phone")
        // The PC's open tabs (it opened example.com) arrive here.
        waitFor("the PC's open tabs", 60) {
            core.syncNow()
            Thread.sleep(1000)
            rule.runOnUiThread { sync.refresh() }
            sync.remoteTabs.any { d -> d.tabs.any { it.url.startsWith("https://example.com") } }
        }
    }
}
