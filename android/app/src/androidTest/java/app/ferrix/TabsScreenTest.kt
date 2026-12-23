// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.filter
import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.assertContentDescriptionEquals
import androidx.compose.ui.test.assertTextContains
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.captureToImage
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.graphics.asAndroidBitmap
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTouchInput
import androidx.compose.ui.test.swipeLeft
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test

/** The tab screen (design A2/A3): grid, stacks, select mode, segments. No network needed. */
class TabsScreenTest {
    @get:Rule
    val rule = createAndroidComposeRule<MainActivity>()

    private val b get() = rule.activity.browser

    /** Three normal tabs (two in group "Research"), the tab screen open. */
    @Before
    fun threeTabs() {
        rule.runOnUiThread {
            // No paired devices (an end-to-end sync run may have left one): the PC segment is empty.
            b.app.sync.devices.forEach { b.core.syncRemove(it.id) }
            b.app.sync.refresh()
            b.newTab()
            b.tabs.filter { it !== b.current }.forEach { b.close(it) }
            b.tabs.forEach { it.group = "" }
            val first = b.current!!
            val second = b.newTab()
            b.newTab()
            b.setGroup(listOf(first, second), "Research")
            b.screen = Screen.Tabs
        }
        rule.waitForIdle()
    }

    private fun normal() = b.tabs.filter { !it.private }

    @Test
    fun groupsShowAsAStackThatOpens() {
        rule.onAllNodesWithTag("groupStack").assertCountEquals(1)
        rule.onAllNodesWithTag("tabCard").assertCountEquals(1)
        rule.onNodeWithTag("groupStack").performClick()
        rule.waitForIdle()
        rule.onAllNodesWithTag("tabCard").assertCountEquals(2)
        rule.onNodeWithTag("groupBack").performClick()
        rule.waitForIdle()
        rule.onAllNodesWithTag("groupStack").assertCountEquals(1)
    }

    @Test
    fun ungroupFromTheGroupMenu() {
        rule.onNodeWithTag("groupStack").performClick()
        rule.onNodeWithTag("groupMenu").performClick()
        rule.onNodeWithTag("ungroup").performClick()
        rule.waitForIdle()
        assertTrue(normal().all { it.group.isEmpty() })
        rule.onAllNodesWithTag("tabCard").assertCountEquals(3)
    }

    @Test
    fun swipingACardClosesIt() {
        rule.onAllNodesWithTag("tabCard").onFirst().performTouchInput { swipeLeft() }
        rule.waitForIdle()
        assertEquals(2, normal().size)
    }

    @Test
    fun selectAllCloseThenUndo() {
        rule.onNodeWithTag("selectButton").performClick()
        rule.onNodeWithTag("selectAll").performClick()
        rule.onNodeWithText("3 selected").assertExists()
        rule.onNodeWithTag("closeSelected").performClick()
        rule.waitForIdle()
        // All gone (a blank new tab took their place), select mode over.
        assertTrue(normal().none { it.group == "Research" })
        rule.onNodeWithTag("selectAll").assertDoesNotExist()
        rule.onNodeWithText("Undo").performClick()
        rule.waitForIdle()
        assertEquals(3, normal().size)
        assertEquals(2, normal().count { it.group == "Research" })
    }

    @Test
    fun longPressSelectsAndGroups() {
        rule.onAllNodesWithTag("tabCard").onFirst().performTouchInput { longClick() }
        rule.onNodeWithText("1 selected").assertExists()
        rule.onNodeWithTag("groupSelected").performClick()
        rule.onNodeWithText("New group").performClick()
        rule.onNodeWithTag("groupName").performTextInput("Work")
        rule.onNodeWithTag("groupApply").performClick()
        rule.waitForIdle()
        assertEquals(1, normal().count { it.group == "Work" })
        rule.onNodeWithTag("exitSelect").assertDoesNotExist()
        rule.onAllNodesWithTag("groupStack").assertCountEquals(2)
    }

    @Test
    fun exitSelectModeWithX() {
        rule.onNodeWithTag("selectButton").performClick()
        rule.onNodeWithTag("exitSelect").performClick()
        rule.onNodeWithTag("newTabButton").assertExists()
    }

    @Test
    fun privateAndPcSegments() {
        rule.onNodeWithTag("privateTabsToggle").performClick()
        rule.onAllNodesWithTag("tabCard").assertCountEquals(0)
        rule.onNodeWithText("Private tabs keep no history", substring = true).assertExists()
        rule.onNodeWithTag("segmentPc").performClick()
        rule.onNodeWithTag("pcEmpty").assertExists()
        rule.onNodeWithTag("pcSettings").performClick()
        rule.waitForIdle()
        assertEquals(Screen.Settings, b.screen)
    }

    @Test
    fun tabsSegmentIsAnIconNamedForTalkBack() {
        rule.onNodeWithText("Tabs").assertDoesNotExist()
        rule.onNodeWithTag("segmentTabs").assertContentDescriptionEquals("Tabs")
    }

    @Test
    fun newTabFromTheBottomBar() {
        rule.onNodeWithTag("newTabButton").performClick()
        rule.waitForIdle()
        assertEquals(Screen.Browser, b.screen)
        assertEquals(4, normal().size)
        assertTrue(b.current!!.isNewTab)
        assertPageVisible()
    }

    /** The page is drawn, not an empty (grey) window: after the zoom-in, many colours on screen. */
    private fun assertPageVisible() {
        rule.mainClock.advanceTimeBy(1000)
        rule.waitForIdle()
        val shot = rule.onRoot().captureToImage().asAndroidBitmap()
        val colours = (1..9).flatMap { x -> (1..9).map { y -> shot.getPixel(shot.width * x / 10, shot.height * y / 10) } }.toSet()
        assertTrue("the page is visible (${colours.size} colours on screen)", colours.size > 3)
        // And Back works from it.
        rule.runOnUiThread { b.screen = Screen.Tabs }
        rule.waitForIdle()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        assertEquals(Screen.Browser, b.screen)
    }

    private fun shell(cmd: String) {
        androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation.executeShellCommand(cmd).close()
        Thread.sleep(300)
    }

    /** New tab 20 times in quick succession, each time from the tab screen. */
    private fun newTabsQuickly() {
        repeat(20) {
            rule.runOnUiThread { b.screen = Screen.Tabs }
            rule.mainClock.advanceTimeByFrame()
            rule.onNodeWithTag("newTabButton").performClick()
            rule.mainClock.advanceTimeBy(40)
        }
    }

    @Test
    fun manyQuickNewTabsLeaveThePageVisible() {
        newTabsQuickly()
        assertPageVisible()
    }

    @Test
    fun newTabWithAnimationsRemovedIsVisible() {
        shell("settings put global animator_duration_scale 0")
        try {
            assertTrue(b.reduceMotion)
            newTabsQuickly()
            assertPageVisible()
        } finally {
            shell("settings put global animator_duration_scale 1")
        }
    }

    @Test
    fun rotatingDuringTheZoomLeavesThePageVisible() {
        rule.onNodeWithTag("newTabButton").performClick()
        rule.mainClock.advanceTimeBy(60)
        val ui = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation().uiAutomation
        ui.setRotation(android.app.UiAutomation.ROTATION_FREEZE_90)
        try {
            rule.mainClock.advanceTimeBy(60)
            ui.setRotation(android.app.UiAutomation.ROTATION_FREEZE_0)
            assertPageVisible()
        } finally {
            ui.setRotation(android.app.UiAutomation.ROTATION_UNFREEZE)
        }
    }

    /** Display size, density and font scale as a folded phone at "Largest" display size. */
    private fun display(size: String, density: Int, font: Float, block: () -> Unit) {
        shell("wm size $size")
        shell("wm density $density")
        shell("settings put system font_scale $font")
        try {
            rule.waitUntil(5000) { rule.activity.resources.configuration.densityDpi == density }
            // A new font scale recreates the activity: back to the tab screen (tabs and groups are restored).
            rule.waitForIdle()
            rule.runOnUiThread { b.screen = Screen.Tabs }
            rule.waitForIdle()
            block()
        } finally {
            shell("wm size reset")
            shell("wm density reset")
            shell("settings put system font_scale 1.0")
        }
    }

    @Test
    fun twoColumnsOnAPhoneAtLargestDisplaySize() = display("1080x2400", 560, 1.3f) {
        assertTrue(rule.activity.resources.configuration.screenWidthDp < 330)
        val stack = rule.onNodeWithTag("groupStack").fetchSemanticsNode().boundsInRoot
        val card = rule.onAllNodesWithTag("tabCard").onFirst().fetchSemanticsNode().boundsInRoot
        assertEquals("the stack and the card share a row", stack.top, card.top, 2f)
        assertTrue("two columns", card.left > stack.right)
    }

    @Test
    fun twoColumnsAtDefaultDisplaySize() {
        val stack = rule.onNodeWithTag("groupStack").fetchSemanticsNode().boundsInRoot
        val card = rule.onAllNodesWithTag("tabCard").onFirst().fetchSemanticsNode().boundsInRoot
        assertEquals(stack.top, card.top, 2f)
    }

    @Test
    fun wideTabStripShowsGroups() = display("1800x2000", 420, 1f) {
        rule.runOnUiThread { b.select(b.tabs.last { !it.private && it.group.isEmpty() }); b.screen = Screen.Browser }
        rule.waitForIdle()
        // One track (tinted, outlined) holds the group's chip and its two tabs, as on Windows.
        rule.onAllNodesWithTag("groupTrack").assertCountEquals(1)
        rule.onAllNodesWithTag("groupPill").assertCountEquals(1)
        rule.onNodeWithTag("groupPill").assertTextContains("Research")
        rule.onAllNodesWithTag("tabPill", useUnmergedTree = true).filter(hasAnyAncestor(hasTestTag("groupTrack"))).assertCountEquals(2)
        rule.onAllNodesWithTag("tabPill").assertCountEquals(3)
        // Tapping the label folds the group (its tabs leave the strip), and again opens it.
        rule.onNodeWithTag("groupPill").performClick()
        rule.waitForIdle()
        rule.onAllNodesWithTag("tabPill").assertCountEquals(1)
        rule.onNodeWithTag("groupPill").performClick()
        rule.waitForIdle()
        rule.onAllNodesWithTag("tabPill").assertCountEquals(3)
        // Changes made elsewhere (the tab screen) show at once.
        rule.runOnUiThread { b.renameGroup("Research", "Reading") }
        rule.waitForIdle()
        rule.onNodeWithTag("groupPill").assertTextContains("Reading")
        rule.runOnUiThread { b.setGroup(b.tabs.filter { it.group == "Reading" }, "") }
        rule.waitForIdle()
        rule.onAllNodesWithTag("groupPill").assertCountEquals(0)
    }

    @Test
    fun settingsArePages() {
        rule.runOnUiThread { b.openSettings() }
        rule.onAllNodesWithTag("beadSwitch").assertCountEquals(0)
        for ((page, inside) in listOf("General" to "Search engine", "Appearance" to "Theme", "Privacy" to "Bead", "Devices" to "Scan the code", "About" to "Updates")) {
            rule.onNodeWithTag("settings$page").performClick()
            rule.waitForIdle()
            rule.onNodeWithText(inside).assertExists()
            // Back goes to the list first, then to the page.
            rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
            rule.waitForIdle()
            rule.onNodeWithTag("settingsGeneral").assertExists()
        }
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        assertEquals(Screen.Browser, b.screen)
    }

    /** Long-press the group's stack and move it over the last card: the group goes after it. */
    @Test
    fun aGroupCanBeDragged() {
        val order = { b.tabs.joinToString("") { if (it.group.isEmpty()) "-" else "R" } }
        assertEquals("RR-", order())
        val from = rule.onNodeWithTag("groupStack").fetchSemanticsNode().boundsInRoot.center
        val to = rule.onAllNodesWithTag("tabCard").onFirst().fetchSemanticsNode().boundsInRoot.center
        rule.onNodeWithTag("groupStack").performTouchInput {
            down(center)
            advanceEventTime(900)
            for (i in 1..10) moveBy((to - from) / 10f)
            up()
        }
        rule.waitForIdle()
        assertEquals("-RR", order())
        rule.runOnUiThread { b.moveGroup("Research", listOf(b.tabs.first())) }
        assertEquals("RR-", order())
        // Still a long press without a move: select.
        rule.onNodeWithTag("groupStack").performTouchInput { longClick() }
        rule.onNodeWithTag("exitSelect").assertExists()
    }

    @Test
    fun fullscreenVideoHidesTheSystemBars() {
        val visible = {
            androidx.core.view.ViewCompat.getRootWindowInsets(rule.activity.window.decorView)!!
                .isVisible(androidx.core.view.WindowInsetsCompat.Type.statusBars())
        }
        rule.runOnUiThread { b.screen = Screen.Browser }
        rule.waitUntil(5_000) { visible() }
        rule.runOnUiThread { b.customView = android.view.View(rule.activity) }
        rule.waitUntil(5_000) { !visible() }
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitUntil(5_000) { visible() }
    }

    /** Against the newest release: its app downloads and its checksum fits (needs the network). */
    @Test
    fun updateDownloadsAndChecksOut() {
        val u = b.updater
        rule.runOnUiThread { b.openSettings(SettingsPage.About); u.check("0.0.1") }
        rule.waitUntil(30_000) { u.found != null }
        rule.onNodeWithTag("updateStatus", useUnmergedTree = true).assertTextContains("is ready to download", substring = true)
        val file = u.download(u.found!!)
        assertTrue(file.length() > 1_000_000)
        val wrong = u.found!!.copy(url = u.found!!.sums)
        assertTrue(runCatching { u.download(wrong) }.exceptionOrNull()!!.message!!.contains("damaged"))
        rule.runOnUiThread { u.check("99.0.0") }
        rule.waitUntil(30_000) { !u.busy }
        assertEquals("You have the newest version", u.text)
    }

    @Test
    fun licensesScreen() {
        rule.runOnUiThread { b.openSettings(SettingsPage.About) }
        rule.onNodeWithTag("licenses").performScrollTo().performClick()
        rule.waitUntil(10_000) { rule.onAllNodesWithTag("licenseRow").fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithText("ABSOLUTELY NO WARRANTY", substring = true).assertExists()
        rule.onNodeWithTag("licenseSearch").performTextInput("automerge")
        rule.waitForIdle()
        rule.onAllNodesWithTag("licenseRow").assertCountEquals(1)
        rule.onNodeWithTag("licenseRow").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Permission is hereby granted", substring = true).assertExists()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onAllNodesWithTag("licenseRow").assertCountEquals(1)
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        assertEquals(Screen.Settings, b.screen)
    }

    @Test
    fun pairingScannerIsUprightWithASquareFrame() {
        val inst = androidx.test.platform.app.InstrumentationRegistry.getInstrumentation()
        inst.uiAutomation.grantRuntimePermission(rule.activity.packageName, android.Manifest.permission.CAMERA)
        rule.runOnUiThread { b.openSettings(SettingsPage.Devices) }
        rule.onNodeWithTag("syncScan").performScrollTo().performClick()
        var scanner: QrScanActivity? = null
        val deadline = System.currentTimeMillis() + 10_000
        while (scanner == null && System.currentTimeMillis() < deadline) {
            inst.runOnMainSync {
                scanner = androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry.getInstance()
                    .getActivitiesInStage(androidx.test.runner.lifecycle.Stage.RESUMED).filterIsInstance<QrScanActivity>().firstOrNull()
            }
            Thread.sleep(200)
        }
        val s = scanner ?: throw AssertionError("the scanner did not open")
        Thread.sleep(1500)
        inst.runOnMainSync {
            val root = s.window.decorView
            assertTrue("upright: ${root.width}x${root.height}", root.height > root.width)
            val view = s.findViewById<com.journeyapps.barcodescanner.DecoratedBarcodeView>(R.id.zxing_barcode_scanner)
            val frame = view.barcodeView.framingRectSize
            assertTrue("square frame: $frame", frame != null && frame.width == frame.height)
            val status = view.statusView
            val pos = IntArray(2).also { status.getLocationOnScreen(it) }
            val nav = androidx.core.view.ViewCompat.getRootWindowInsets(root)!!.getInsets(androidx.core.view.WindowInsetsCompat.Type.systemBars()).bottom
            assertTrue("instructions shown: ${status.text}", status.text.startsWith("Scan the code in Ferrix on your PC"))
            assertTrue("instructions above the navigation bar", pos[1] + status.height <= root.height - nav)
            assertTrue("QR markings, no laser line", view.viewFinder is QrViewfinderView && !com.journeyapps.barcodescanner.ViewfinderView::class.java.getDeclaredField("laserVisibility").apply { isAccessible = true }.getBoolean(view.viewFinder))
        }
        inst.uiAutomation.takeScreenshot()?.let { shot ->
            val dir = java.io.File(rule.activity.getExternalFilesDir(null), "screenshots/scanner").apply { mkdirs() }
            java.io.FileOutputStream(java.io.File(dir, "pairing-scanner.png")).use { shot.compress(android.graphics.Bitmap.CompressFormat.PNG, 100, it) }
        }
        inst.runOnMainSync { s.finish() }
    }

    @Test
    fun ferrixLicenseComesFirstInFull() {
        rule.runOnUiThread { b.openSettings(SettingsPage.About) }
        rule.onNodeWithTag("aboutText").performScrollTo().assertTextContains("ABSOLUTELY NO WARRANTY", substring = true)
        rule.onNodeWithTag("reportProblem").assertExists()
        rule.onNodeWithTag("licenses").performClick()
        rule.waitUntil(10_000) { rule.onAllNodesWithTag("ferrixLicense").fetchSemanticsNodes().isNotEmpty() }
        rule.onNodeWithTag("ferrixLicense").performClick()
        rule.waitForIdle()
        rule.onNodeWithText("Version 3, 29 June 2007", substring = true).assertExists()
        rule.runOnUiThread { rule.activity.onBackPressedDispatcher.onBackPressed() }
        rule.waitForIdle()
        rule.onNodeWithTag("ferrixLicense").assertExists()
    }

    @Test
    fun reportAProblemOpensTheIssueForms() {
        rule.runOnUiThread { b.openSettings(SettingsPage.About) }
        rule.onNodeWithTag("reportProblem").performScrollTo().performClick()
        rule.waitForIdle()
        assertEquals(Screen.Browser, b.screen)
        assertEquals(REPORT_URL, b.current!!.url)
    }

    @Test
    fun licensesListEveryKindOfComponent() {
        val libs = org.json.JSONObject(rule.activity.assets.open("licenses.json").bufferedReader().readText()).getJSONArray("libraries")
        val names = (0 until libs.length()).map { libs.getJSONObject(it).getString("name") }
        for (n in listOf("Activity", "automerge", "snow", "servo", "EasyList and EasyPrivacy", "libc++ (Android NDK)")) {
            assertTrue("$n is listed", n in names)
        }
        assertTrue((0 until libs.length()).all { libs.getJSONObject(it).getJSONArray("ids").length() > 0 })
    }

    @Test
    fun draggingACardOntoAStackGroupsIt() {
        val stack = rule.onNodeWithTag("groupStack").fetchSemanticsNode().boundsInRoot.center
        rule.onAllNodesWithTag("tabCard").onFirst().performTouchInput {
            down(center)
            advanceEventTime(viewConfiguration.longPressTimeoutMillis + 200)
            // The stack's centre in the card's own coordinates.
            val target = stack - boundsInRootOffset()
            moveTo(center + (target - center) * 0.5f)
            moveTo(target)
            up()
        }
        rule.waitForIdle()
        assertEquals(3, normal().count { it.group == "Research" })
    }

    /** The card's top-left in root coordinates, to turn a root point into the card's own. */
    private fun androidx.compose.ui.test.TouchInjectionScope.boundsInRootOffset() =
        rule.onAllNodesWithTag("tabCard").onFirst().fetchSemanticsNode().boundsInRoot.topLeft
}
