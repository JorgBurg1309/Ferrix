package app.ferrix

import androidx.compose.ui.test.assertCountEquals
import androidx.compose.ui.test.junit4.createAndroidComposeRule
import androidx.compose.ui.test.longClick
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onFirst
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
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
    fun newTabFromTheBottomBar() {
        rule.onNodeWithTag("newTabButton").performClick()
        rule.waitForIdle()
        assertEquals(Screen.Browser, b.screen)
        assertEquals(4, normal().size)
        assertTrue(b.current!!.isNewTab)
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
