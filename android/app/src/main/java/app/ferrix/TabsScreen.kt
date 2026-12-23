// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.scaleIn
import androidx.compose.animation.scaleOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitLongPressOrCancellation
import androidx.compose.foundation.gestures.drag
import androidx.compose.ui.input.pointer.changedToUp
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.semantics.onClick
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.grid.rememberLazyGridState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.outlined.CheckBox
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Done
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Tab
import androidx.compose.material.icons.outlined.VisibilityOff
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.TransformOrigin
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.boundsInRoot
import androidx.compose.ui.layout.boundsInWindow
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.role
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.zIndex
import kotlinx.coroutines.launch

/** A tab group's colour: dot and label text, the two cards behind the stack and their ring. */
class GroupColor(val dot: Long, val text: Long, val back: Long, val middle: Long, val ring: Long)

// The Ferrix palette (copper, teal, deep teal, ochre, slate, sand); label text is AA on the
// page in both themes (checked by script, see DECISIONS.md).
private val GroupLight = listOf(
    GroupColor(0xFFB24E22, 0xFF9C421B, 0xFFF1D3C2, 0xFFF7E4D8, 0xFFEBC9B5),
    GroupColor(0xFF1A7F86, 0xFF145E64, 0xFFCFE3E1, 0xFFE1EEEC, 0xFFC3DAD7),
    GroupColor(0xFF0D4F57, 0xFF0D4F57, 0xFFC8D7D9, 0xFFDCE6E7, 0xFFB9CBCD),
    GroupColor(0xFFA97A12, 0xFF76560C, 0xFFEDDDB4, 0xFFF5EBD0, 0xFFE2CF9F),
    GroupColor(0xFF4F6577, 0xFF3E5161, 0xFFD3DBE2, 0xFFE3E8EC, 0xFFC5CFD8),
    GroupColor(0xFF9A8466, 0xFF6B5536, 0xFFE4DACB, 0xFFEEE7DC, 0xFFD9CCB9),
)
private val GroupDark = listOf(
    GroupColor(0xFFE8915F, 0xFFE8915F, 0xFF4A3125, 0xFF3A2A21, 0xFF5A3B2C),
    GroupColor(0xFF5CC1C1, 0xFF5CC1C1, 0xFF1F4144, 0xFF1D3436, 0xFF2A5256),
    GroupColor(0xFF8CC3C8, 0xFF8CC3C8, 0xFF1B3A3F, 0xFF172F33, 0xFF27494E),
    GroupColor(0xFFE3C08F, 0xFFE3C08F, 0xFF463A22, 0xFF3A3020, 0xFF57482B),
    GroupColor(0xFFA9BCCC, 0xFFA9BCCC, 0xFF2C3640, 0xFF252D35, 0xFF3A4651),
    GroupColor(0xFFD9C3A0, 0xFFD9C3A0, 0xFF3F382D, 0xFF342E26, 0xFF4E4537),
)
val GroupColorNames = listOf("Copper", "Teal", "Deep teal", "Ochre", "Slate", "Sand")

@Composable
private fun isDark() = MaterialTheme.colorScheme.background.luminance() < 0.5f

@Composable
fun groupColor(index: Int): GroupColor = (if (isDark()) GroupDark else GroupLight)[index.mod(Browser.GROUP_COLORS)]

private enum class Segment { Tabs, Private, Pc }

/** What a grid cell shows: one tab, or a group as a stack. */
private sealed interface Cell {
    val key: String
    data class One(val tab: Tab) : Cell {
        override val key get() = "tab:${tab.id}"
    }
    data class Stack(val name: String, val members: List<Tab>) : Cell {
        override val key get() = "group:$name"
    }
}

/** The open tabs: a grid of cards (groups as stacks), the Tabs / private / PC switch and New tab
 *  at the bottom; long-press or the select icon to select several. */
@Composable
fun TabsScreen(b: Browser, dark: Boolean) {
    val current = b.current ?: return
    var segment by remember { mutableStateOf(if (current.private) Segment.Private else Segment.Tabs) }
    var group by remember { mutableStateOf<String?>(null) }
    var origin by remember { mutableStateOf(TransformOrigin.Center) }
    var query by remember { mutableStateOf<String?>(null) }
    var selecting by remember { mutableStateOf(false) }
    val selected = remember { mutableStateListOf<Long>() }
    var grouping by remember { mutableStateOf<List<Tab>?>(null) }
    val snackbar = remember { SnackbarHostState() }
    val scope = rememberCoroutineScope()
    val haptic = LocalHapticFeedback.current

    val private = segment == Segment.Private
    val kind = b.tabs.filter { it.private == private }
    val shown = kind.filter { t ->
        (group == null || t.group == group) &&
            (query.isNullOrBlank() || t.title.contains(query!!, true) || t.url.contains(query!!, true))
    }
    fun exitSelect() {
        selecting = false
        selected.clear()
    }
    fun startSelect(first: List<Tab>) {
        if (!selecting) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        selecting = true
        first.forEach { if (it.id !in selected) selected += it.id }
    }
    fun toggle(members: List<Tab>) {
        val all = members.all { it.id in selected }
        members.forEach { if (all) selected -= it.id else if (it.id !in selected) selected += it.id }
    }
    fun closeWithUndo(closing: List<Tab>) {
        if (closing.isEmpty()) return
        val places = b.closeMany(closing)
        exitSelect()
        b.screen = Screen.Tabs
        scope.launch {
            val n = places.size
            val r = snackbar.showSnackbar(if (n == 1) "1 tab closed" else "$n tabs closed", "Undo", duration = SnackbarDuration.Short)
            if (r == SnackbarResult.ActionPerformed) b.restore(places)
        }
    }

    BackHandler(selecting || group != null || query != null) {
        when {
            selecting -> exitSelect()
            query != null -> query = null
            else -> group = null
        }
    }
    // Leaving a group that no longer exists (ungrouped, all closed).
    val groupGone = group != null && kind.none { it.group == group }
    LaunchedEffect(groupGone) {
        if (groupGone) group = null
    }

    FerrixTheme(dark, private) {
        val colors = MaterialTheme.colorScheme
        Surface(Modifier.fillMaxSize(), color = colors.background) {
            Box(Modifier.fillMaxSize()) {
                Column(Modifier.fillMaxSize()) {
                    TopBar(
                        b, shown, selecting, selected.size, group, query,
                        onQuery = { query = it },
                        onSelect = { startSelect(emptyList()) },
                        onExitSelect = ::exitSelect,
                        onSelectAll = { shown.forEach { if (it.id !in selected) selected += it.id } },
                        onBack = { group = null },
                    )
                    Box(Modifier.weight(1f).fillMaxWidth()) {
                        if (segment == Segment.Pc) {
                            if (b.app.sync.remoteTabs.any { it.tabs.isNotEmpty() }) RemoteTabs(b) else PcEmpty(b)
                        } else {
                            AnimatedContent(
                                targetState = group,
                                transitionSpec = {
                                    if (b.reduceMotion) {
                                        ContentTransform(fadeIn(tween(0)), fadeOut(tween(0)))
                                    } else if (targetState != null) {
                                        (scaleIn(tween(260), 0.6f, origin) + fadeIn(tween(200))) togetherWith fadeOut(tween(120))
                                    } else {
                                        fadeIn(tween(200)) togetherWith (scaleOut(tween(220), 0.6f, origin) + fadeOut(tween(200)))
                                    }
                                },
                                label = "group",
                            ) { open ->
                                val cells = remember(shown.map { it.id to it.group }, open, query) { cells(shown, stacks = open == null && query.isNullOrBlank()) }
                                Grid(
                                    b, cells, current, selecting, selected, inGroup = open != null,
                                    onOpenStack = { name, o -> origin = o; group = name },
                                    onSelectStart = ::startSelect,
                                    onToggle = ::toggle,
                                    onClose = { closeWithUndo(listOf(it)) },
                                    onGroupTabs = { grouping = it },
                                )
                            }
                            if (shown.isEmpty()) {
                                Text(
                                    when {
                                        !query.isNullOrBlank() -> "No tabs match"
                                        private -> "Private tabs keep no history, and their cookies go when the last one closes"
                                        else -> "No tabs"
                                    },
                                    Modifier.align(Alignment.Center).padding(32.dp),
                                    color = colors.onSurfaceVariant,
                                    textAlign = androidx.compose.ui.text.style.TextAlign.Center,
                                )
                            }
                        }
                    }
                    if (!selecting) {
                        BottomBar(b, segment, onSegment = { segment = it; group = null; query = null }, onNewTab = { from ->
                            b.zoomFrom = from
                            b.newTab(private = private)
                        })
                    }
                }
                if (selecting) {
                    SelectionBar(
                        count = selected.size,
                        modifier = Modifier.align(Alignment.BottomCenter),
                        onGroup = { grouping = b.tabs.filter { it.id in selected } },
                        pc = if (private) null else b.app.sync.pc?.name,
                        onSend = {
                            val pc = b.app.sync.pc ?: return@SelectionBar
                            val sending = b.tabs.filter { it.id in selected && !it.isNewTab }
                            sending.forEach { b.core.syncSendTab(pc.id, it.url, it.title) }
                            exitSelect()
                            scope.launch { snackbar.showSnackbar("Sent to ${pc.name}") }
                        },
                        onBookmark = {
                            b.tabs.filter { it.id in selected && !it.isNewTab }.forEach { b.core.addBookmark(it.title, it.url) }
                            val n = selected.size
                            exitSelect()
                            scope.launch { snackbar.showSnackbar(if (n == 1) "Bookmarked" else "$n tabs bookmarked") }
                        },
                        onClose = { closeWithUndo(b.tabs.filter { it.id in selected }) },
                    )
                }
                SnackbarHost(snackbar, Modifier.align(Alignment.BottomCenter).navigationBarsPadding().padding(bottom = 84.dp).testTag("snackbar"))
            }
        }
        grouping?.let { tabs ->
            GroupChooser(b, tabs) { done ->
                grouping = null
                if (done) exitSelect()
            }
        }
    }
}

private fun cells(tabs: List<Tab>, stacks: Boolean): List<Cell> {
    if (!stacks) return tabs.map { Cell.One(it) }
    return groupRuns(tabs).map { (group, members) -> if (group.isEmpty()) Cell.One(members[0]) else Cell.Stack(group, members) }
}

@Composable
private fun TopBar(
    b: Browser,
    shown: List<Tab>,
    selecting: Boolean,
    count: Int,
    group: String?,
    query: String?,
    onQuery: (String?) -> Unit,
    onSelect: () -> Unit,
    onExitSelect: () -> Unit,
    onSelectAll: () -> Unit,
    onBack: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    val icon = colors.onSurfaceVariant
    Row(
        Modifier.statusBarsPadding().fillMaxWidth().height(52.dp).padding(start = if (selecting || group != null || query != null) 4.dp else 16.dp, end = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when {
            selecting -> {
                IconButton(onClick = onExitSelect, Modifier.testTag("exitSelect")) { Icon(Icons.Outlined.Close, "Cancel selection", tint = icon) }
                Text("$count selected", Modifier.weight(1f).semantics { heading() }, fontSize = 18.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
                TextButton(onClick = onSelectAll, Modifier.testTag("selectAll")) { Text("Select all", fontWeight = FontWeight.SemiBold) }
            }
            query != null -> {
                IconButton(onClick = { onQuery(null) }) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Close search", tint = icon) }
                TextField(
                    query, { onQuery(it) },
                    Modifier.weight(1f).testTag("tabSearch"),
                    placeholder = { Text("Search tabs") },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = androidx.compose.ui.text.input.ImeAction.Search),
                    colors = TextFieldDefaults.colors(
                        focusedContainerColor = Color.Transparent, unfocusedContainerColor = Color.Transparent,
                        focusedIndicatorColor = Color.Transparent, unfocusedIndicatorColor = Color.Transparent,
                    ),
                )
            }
            group != null -> {
                IconButton(onClick = onBack, Modifier.testTag("groupBack")) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "All tabs", tint = icon) }
                val c = groupColor(b.groupColor(group))
                Box(Modifier.size(10.dp).background(Color(c.dot), CircleShape))
                Spacer(Modifier.width(8.dp))
                Text(group, Modifier.weight(1f).semantics { heading() }, fontSize = 20.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                GroupMenu(b, group, shown)
                IconButton(onClick = onSelect, Modifier.testTag("selectButton")) { Icon(Icons.Outlined.CheckBox, "Select tabs", tint = icon) }
            }
            else -> {
                val n = shown.size
                Text(if (n == 1) "1 tab" else "$n tabs", Modifier.weight(1f).semantics { heading() }, fontSize = 20.sp, fontWeight = FontWeight.SemiBold)
                IconButton(onClick = { onQuery("") }, Modifier.testTag("searchTabs")) { Icon(Icons.Outlined.Search, "Search tabs", tint = icon) }
                IconButton(onClick = onSelect, Modifier.testTag("selectButton")) { Icon(Icons.Outlined.CheckBox, "Select tabs", tint = icon) }
            }
        }
    }
}

/** Rename, colour and ungroup, in the group view's overflow menu. */
@Composable
private fun GroupMenu(b: Browser, group: String, members: List<Tab>) {
    var open by remember { mutableStateOf(false) }
    var renaming by remember { mutableStateOf(false) }
    var coloring by remember { mutableStateOf(false) }
    Box {
        IconButton(onClick = { open = true }, Modifier.testTag("groupMenu")) { Icon(Icons.Outlined.MoreVert, "Group options", tint = MaterialTheme.colorScheme.onSurfaceVariant) }
        DropdownMenu(open, { open = false }) {
            DropdownMenuItem({ Text("Rename") }, onClick = { open = false; renaming = true })
            DropdownMenuItem({ Text("Colour") }, onClick = { open = false; coloring = true })
            DropdownMenuItem({ Text("Ungroup") }, onClick = { open = false; b.setGroup(members, "") }, modifier = Modifier.testTag("ungroup"))
        }
    }
    if (renaming) {
        var name by remember { mutableStateOf(group) }
        AlertDialog(
            onDismissRequest = { renaming = false },
            title = { Text("Rename group") },
            text = { OutlinedTextField(name, { name = it }, singleLine = true, label = { Text("Name") }) },
            confirmButton = { TextButton(onClick = { b.renameGroup(group, name); renaming = false }) { Text("Rename") } },
            dismissButton = { TextButton(onClick = { renaming = false }) { Text("Cancel") } },
        )
    }
    if (coloring) {
        AlertDialog(
            onDismissRequest = { coloring = false },
            title = { Text("Group colour") },
            text = { Swatches(b.groupColor(group)) { b.setGroupColor(group, it); coloring = false } },
            confirmButton = {},
            dismissButton = { TextButton(onClick = { coloring = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Swatches(chosen: Int, onPick: (Int) -> Unit) {
    Row(horizontalArrangement = Arrangement.spacedBy(4.dp)) {
        for (i in 0 until Browser.GROUP_COLORS) {
            val c = groupColor(i)
            Box(
                Modifier
                    .size(44.dp)
                    .clip(CircleShape)
                    .clickable(onClickLabel = GroupColorNames[i]) { onPick(i) }
                    .semantics { contentDescription = GroupColorNames[i]; selected = i == chosen },
                contentAlignment = Alignment.Center,
            ) {
                Box(
                    Modifier.size(30.dp).background(Color(c.dot), CircleShape)
                        .then(if (i == chosen) Modifier.border(2.dp, MaterialTheme.colorScheme.onSurface, CircleShape) else Modifier),
                )
            }
        }
    }
}

/** Puts `tabs` in an existing group or a new one (name and colour). */
@Composable
private fun GroupChooser(b: Browser, tabs: List<Tab>, done: (Boolean) -> Unit) {
    val groups = b.tabs.map { it.group }.filter { it.isNotEmpty() }.distinct()
    var choice by remember { mutableStateOf(groups.firstOrNull()) }
    var name by remember { mutableStateOf("") }
    var color by remember { mutableStateOf(b.prefs.groupColors.size % Browser.GROUP_COLORS) }
    AlertDialog(
        onDismissRequest = { done(false) },
        title = { Text(if (tabs.size == 1) "Add to group" else "Group ${tabs.size} tabs") },
        text = {
            Column {
                for (g in groups) {
                    Row(Modifier.fillMaxWidth().height(48.dp).clickable { choice = g }, verticalAlignment = Alignment.CenterVertically) {
                        RadioButton(choice == g, onClick = null)
                        Spacer(Modifier.width(12.dp))
                        Box(Modifier.size(8.dp).background(Color(groupColor(b.groupColor(g)).dot), CircleShape))
                        Spacer(Modifier.width(8.dp))
                        Text(g)
                    }
                }
                Row(Modifier.fillMaxWidth().height(48.dp).clickable { choice = null }, verticalAlignment = Alignment.CenterVertically) {
                    RadioButton(choice == null, onClick = null)
                    Spacer(Modifier.width(12.dp))
                    Text("New group")
                }
                if (choice == null) {
                    OutlinedTextField(name, { name = it }, Modifier.testTag("groupName"), singleLine = true, label = { Text("Name") })
                    Spacer(Modifier.height(12.dp))
                    Swatches(color) { color = it }
                }
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    val target = choice ?: name.trim()
                    if (target.isNotEmpty()) {
                        if (choice == null) b.setGroupColor(target, color)
                        b.setGroup(tabs, target)
                        done(true)
                    }
                },
                modifier = Modifier.testTag("groupApply"),
            ) { Text("Group") }
        },
        dismissButton = { TextButton(onClick = { done(false) }) { Text("Cancel") } },
    )
}

@Composable
private fun Grid(
    b: Browser,
    cells: List<Cell>,
    current: Tab,
    selecting: Boolean,
    selected: List<Long>,
    inGroup: Boolean,
    onOpenStack: (String, TransformOrigin) -> Unit,
    onSelectStart: (List<Tab>) -> Unit,
    onToggle: (List<Tab>) -> Unit,
    onClose: (Tab) -> Unit,
    onGroupTabs: (List<Tab>) -> Unit,
) {
    val state = rememberLazyGridState()
    var gridBounds by remember { mutableStateOf(androidx.compose.ui.geometry.Rect.Zero) }
    // Dragging a card (long-press and move): which, and how far.
    var dragKey by remember { mutableStateOf<String?>(null) }
    var dragDelta by remember { mutableStateOf(Offset.Zero) }
    var dragStart by remember { mutableStateOf(Offset.Zero) }
    var pressedKey by remember { mutableStateOf<String?>(null) }

    // The card at `at`, other than the dragged one.
    fun under(at: Offset, dragged: String) = state.layoutInfo.visibleItemsInfo.firstOrNull { info ->
        info.key != dragged &&
            at.x >= info.offset.x && at.x < info.offset.x + info.size.width &&
            at.y >= info.offset.y && at.y < info.offset.y + info.size.height
    }?.key as String?

    fun drop(tab: Tab, at: Offset) {
        if (inGroup && at.y < 0) {
            b.setGroup(listOf(tab), "")
            return
        }
        val key = under(at, "tab:${tab.id}") ?: return
        if (key.startsWith("group:")) {
            b.setGroup(listOf(tab), key.removePrefix("group:"))
        } else {
            val other = b.tabs.firstOrNull { "tab:${it.id}" == key } ?: return
            b.move(tab, b.tabs.indexOf(other))
        }
    }

    // Two columns on a phone (folded too, at any display size), as many 160 dp ones as fit on a
    // wide screen; a card keeps the A2 proportions (160 x 180) whatever its width.
    androidx.compose.foundation.layout.BoxWithConstraints(Modifier.fillMaxSize()) {
    val inner = maxWidth - 32.dp
    val columns = if (maxWidth < 600.dp) 2 else ((inner + 12.dp) / (160.dp + 12.dp)).toInt().coerceAtLeast(1)
    val cardHeight = (inner - 12.dp * (columns - 1)) / columns * (180f / 160f)
    LazyVerticalGrid(
        GridCells.Fixed(columns),
        Modifier.fillMaxSize().onGloballyPositioned { gridBounds = it.boundsInRoot() }.testTag("tabGrid"),
        state = state,
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = if (selecting) 112.dp else 16.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalArrangement = Arrangement.spacedBy(16.dp),
    ) {
        items(cells, key = { it.key }) { cell ->
            val members = when (cell) {
                is Cell.One -> listOf(cell.tab)
                is Cell.Stack -> cell.members
            }
            val isSelected = members.isNotEmpty() && members.all { it.id in selected }
            val dragging = dragKey == cell.key
            var bounds by remember { mutableStateOf(androidx.compose.ui.geometry.Rect.Zero) }
            val click: () -> Unit = {
                when {
                    selecting -> onToggle(members)
                    cell is Cell.Stack -> {
                        val o = TransformOrigin(
                            ((bounds.center.x - gridBounds.left) / gridBounds.width.coerceAtLeast(1f)).coerceIn(0f, 1f),
                            ((bounds.center.y - gridBounds.top) / gridBounds.height.coerceAtLeast(1f)).coerceIn(0f, 1f),
                        )
                        onOpenStack(cell.name, o)
                    }
                    cell is Cell.One -> b.select(cell.tab)
                }
            }
            // One handler: a quick release is a tap; a long press then release starts selecting;
            // a long press then move drags the card (onto a stack: into that group) or the whole stack.
            val gestures = Modifier
                .pointerInput(cell.key, selecting) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        pressedKey = cell.key
                        val long = awaitLongPressOrCancellation(down.id)
                        if (long == null) {
                            pressedKey = null
                            val up = currentEvent.changes.firstOrNull { it.id == down.id }
                            if (up != null && up.changedToUp() && !up.isConsumed) {
                                up.consume()
                                click()
                            }
                            return@awaitEachGesture
                        }
                        val info = state.layoutInfo.visibleItemsInfo.firstOrNull { it.key == cell.key }
                        dragStart = Offset((info?.offset?.x ?: 0).toFloat(), (info?.offset?.y ?: 0).toFloat()) + long.position
                        dragDelta = Offset.Zero
                        dragKey = cell.key
                        drag(long.id) { change ->
                            dragDelta += change.positionChange()
                            change.consume()
                        }
                        pressedKey = null
                        dragKey = null
                        val moved = dragDelta.getDistance() > 24.dp.toPx()
                        val at = dragStart + dragDelta
                        when {
                            !moved || selecting -> onSelectStart(members)
                            cell is Cell.One -> drop(cell.tab, at)
                            cell is Cell.Stack -> cells.firstOrNull { it.key == under(at, cell.key) }?.let { on ->
                                b.moveGroup(cell.name, if (on is Cell.One) listOf(on.tab) else (on as Cell.Stack).members)
                            }
                        }
                    }
                }
                .semantics { onClick(label = if (selecting) "Toggle selection" else "Open") { click(); true } }
            val modifier = Modifier
                .animateItem()
                .onGloballyPositioned { bounds = it.boundsInRoot() }
                .zIndex(if (dragging) 1f else 0f)
                .graphicsLayer {
                    if (dragging) {
                        translationX = dragDelta.x
                        translationY = dragDelta.y
                        scaleX = 1.04f
                        scaleY = 1.04f
                    }
                }
            when (cell) {
                is Cell.One -> TabTile(
                    b, cell.tab, cell.tab === current, selecting, isSelected, pressedKey == cell.key, modifier, gestures, cardHeight,
                    onClose = { onClose(cell.tab) },
                    onSelect = { onSelectStart(listOf(cell.tab)) },
                    onGroup = { onGroupTabs(listOf(cell.tab)) },
                )
                is Cell.Stack -> StackTile(b, cell, current, selecting, isSelected, pressedKey == cell.key, modifier, gestures, cardHeight)
            }
        }
    }
    }
}

/** A tab's card: thumbnail (160 x 180 proportions, 16 dp corners), close or select circle, favicon and title. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun TabTile(
    b: Browser,
    tab: Tab,
    isCurrent: Boolean,
    selecting: Boolean,
    isSelected: Boolean,
    pressed: Boolean,
    modifier: Modifier,
    gestures: Modifier,
    cardHeight: androidx.compose.ui.unit.Dp,
    onClose: () -> Unit,
    onSelect: () -> Unit,
    onGroup: () -> Unit,
) {
    val colors = MaterialTheme.colorScheme
    var closing by remember { mutableStateOf(false) }
    val shrink by animateFloatAsState(if (closing) 0f else 1f, if (b.reduceMotion) tween(0) else tween(160), label = "close") {
        if (closing) onClose()
    }
    val dismiss = rememberSwipeToDismissBoxState()
    LaunchedEffect(dismiss.currentValue) {
        if (dismiss.currentValue != SwipeToDismissBoxValue.Settled) onClose()
    }
    val title = tab.title.ifEmpty { if (tab.isNewTab) "New tab" else displayHost(tab.url) }
    val description = buildString {
        append(title)
        if (isCurrent) append(", current tab")
        if (tab.group.isNotEmpty()) append(", in group ${tab.group}")
        if (selecting) append(if (isSelected) ", selected" else ", not selected")
    }
    SwipeToDismissBox(
        dismiss,
        backgroundContent = {},
        modifier = modifier.graphicsLayer { scaleX = shrink; scaleY = shrink; alpha = shrink },
        gesturesEnabled = !selecting,
    ) {
        Column(
            Modifier
                .semantics(mergeDescendants = true) {
                    contentDescription = description
                    role = Role.Button
                    if (selecting) selected = isSelected
                    customActions = listOf(
                        CustomAccessibilityAction("Close tab") { closing = true; true },
                        CustomAccessibilityAction("Select") { onSelect(); true },
                        CustomAccessibilityAction("Move to group") { onGroup(); true },
                    )
                }
                .testTag("tabCard"),
        ) {
            Card(isCurrent, selecting, isSelected, pressed, gestures, cardHeight) {
                Thumbnail(tab)
                Corner(selecting, isSelected, onClose = { closing = true })
            }
            Spacer(Modifier.height(8.dp))
            Row(verticalAlignment = Alignment.CenterVertically) {
                Favicon(tab, 16)
                Spacer(Modifier.width(6.dp))
                Text(
                    title,
                    fontSize = 13.sp,
                    fontWeight = if (isCurrent) FontWeight.SemiBold else FontWeight.Medium,
                    color = if (selecting && !isSelected) colors.onSurfaceVariant else colors.onSurface,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            }
        }
    }
}

/** The 180 dp card, with its ring (2 dp copper for the current or a selected tab) and press scale. */
@Composable
private fun Card(isCurrent: Boolean, selecting: Boolean, isSelected: Boolean, pressed: Boolean, gestures: Modifier, height: androidx.compose.ui.unit.Dp, content: @Composable BoxScope.() -> Unit) {
    val colors = MaterialTheme.colorScheme
    val press by animateFloatAsState(if (pressed) 0.97f else 1f, tween(120), label = "press")
    val strong = if (selecting) isSelected else isCurrent
    val shape = RoundedCornerShape(16.dp)
    Box(
        Modifier
            .padding(top = 12.dp)
            .fillMaxWidth()
            .height(height)
            .graphicsLayer { scaleX = press; scaleY = press; alpha = if (selecting && !isSelected) 0.72f else 1f }
            .clip(shape)
            .background(colors.surface)
            .border(if (strong) BorderStroke(2.dp, colors.primary) else BorderStroke(1.dp, colors.outlineVariant), shape)
            .then(gestures),
        content = content,
    )
}

/** Close (x on a dark translucent circle) or, while selecting, the round checkbox. 44 dp target. */
@Composable
private fun BoxScope.Corner(selecting: Boolean, isSelected: Boolean, onClose: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    if (selecting) {
        Box(
            Modifier.align(Alignment.TopEnd).padding(8.dp).size(26.dp)
                .background(if (isSelected) colors.primary else Color(0x8C16191B), CircleShape)
                .then(if (isSelected) Modifier else Modifier.border(1.5.dp, Color(0xCCECE7E1), CircleShape)),
            contentAlignment = Alignment.Center,
        ) {
            if (isSelected) Icon(Icons.Outlined.Done, null, Modifier.size(16.dp), tint = colors.onPrimary)
        }
    } else {
        Box(
            Modifier.align(Alignment.TopEnd).size(44.dp).clickable(onClickLabel = "Close tab", onClick = onClose)
                .semantics { contentDescription = "Close tab" },
            contentAlignment = Alignment.Center,
        ) {
            Box(Modifier.size(28.dp).background(Color(0x8C1E1A17), CircleShape), contentAlignment = Alignment.Center) {
                Icon(Icons.Outlined.Close, null, Modifier.size(14.dp), tint = Color.White)
            }
        }
    }
}

/** The page, its full width scaled down and anchored at the top; without a picture, the site's
 *  icon or letter on a soft tile. */
@Composable
private fun Thumbnail(tab: Tab) {
    val thumb = tab.thumbnail
    when {
        tab.isNewTab -> Image(painterResource(R.drawable.sunset), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop, alignment = Alignment.BottomCenter)
        thumb != null -> Image(thumb, null, Modifier.fillMaxSize(), contentScale = ContentScale.FillWidth, alignment = Alignment.TopCenter)
        else -> {
            val (_, bg, _) = letterTint(tab.title, tab.url, isDark())
            Box(Modifier.fillMaxSize().background(Color(bg)), contentAlignment = Alignment.Center) { Favicon(tab, 44) }
        }
    }
}

@Composable
private fun Favicon(tab: Tab, size: Int) {
    val icon = tab.favicon
    when {
        tab.isNewTab -> Image(painterResource(R.drawable.orb), null, Modifier.size(size.dp))
        icon != null -> Image(icon, null, Modifier.size(size.dp).clip(RoundedCornerShape((size / 4).dp)))
        else -> LetterIcon(tab.title, tab.url, size)
    }
}

/** A group: its front tab's card with two cards behind it in the group's colour; dot, name, count. */
@Composable
private fun StackTile(
    b: Browser,
    cell: Cell.Stack,
    current: Tab,
    selecting: Boolean,
    isSelected: Boolean,
    pressed: Boolean,
    modifier: Modifier,
    gestures: Modifier,
    cardHeight: androidx.compose.ui.unit.Dp,
) {
    val colors = MaterialTheme.colorScheme
    val c = groupColor(b.groupColor(cell.name))
    val front = cell.members.firstOrNull { it === current } ?: cell.members.first()
    val n = cell.members.size
    Column(
        modifier
            .semantics(mergeDescendants = true) {
                contentDescription = "Group ${cell.name}, $n tabs" + if (selecting) (if (isSelected) ", selected" else ", not selected") else ""
                role = Role.Button
            }
            .testTag("groupStack"),
    ) {
        Box(Modifier.fillMaxWidth().height(cardHeight + 12.dp)) {
            Box(
                Modifier.padding(start = 10.dp).fillMaxWidth().height(cardHeight).nudge(2)
                    .background(Color(c.back), RoundedCornerShape(16.dp)),
            )
            Box(
                Modifier.padding(start = 5.dp, end = 3.dp, top = 6.dp).fillMaxWidth().height(cardHeight)
                    .background(Color(c.middle), RoundedCornerShape(16.dp))
                    .border(1.dp, Color(c.ring), RoundedCornerShape(16.dp)),
            )
            Box(Modifier.padding(end = 8.dp)) {
                Card(cell.members.any { it === current }, selecting, isSelected, pressed, gestures, cardHeight) {
                    Thumbnail(front)
                    if (selecting) Corner(true, isSelected) {}
                }
            }
        }
        Spacer(Modifier.height(8.dp))
        Row(verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(8.dp).background(Color(c.dot), CircleShape))
            Spacer(Modifier.width(6.dp))
            Text(cell.name, fontSize = 13.sp, fontWeight = FontWeight.SemiBold, color = Color(c.text), maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.weight(1f, fill = false))
            Text(" · $n tabs", fontSize = 13.sp, color = colors.onSurfaceVariant, maxLines = 1)
        }
    }
}

private fun Modifier.nudge(x: Int) = this.then(Modifier.graphicsLayer { translationX = x.dp.toPx() })

/** The switch [Tabs | private | PC] and the New tab button, above the gesture area. */
@Composable
private fun BottomBar(b: Browser, segment: Segment, onSegment: (Segment) -> Unit, onNewTab: (Offset) -> Unit) {
    val colors = MaterialTheme.colorScheme
    var buttonCenter by remember { mutableStateOf(Offset.Zero) }
    Column(Modifier.fillMaxWidth().background(colors.background)) {
        Box(Modifier.fillMaxWidth().height(1.dp).background(colors.outlineVariant))
        Row(
            Modifier.navigationBarsPadding().padding(horizontal = 16.dp, vertical = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(10.dp),
        ) {
            Row(
                Modifier.height(48.dp).background(colors.surfaceContainerHigh, RoundedCornerShape(24.dp)).padding(horizontal = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                SegmentButton(segment == Segment.Tabs, "Tabs", "segmentTabs", { onSegment(Segment.Tabs) }) {
                    Icon(Icons.Outlined.Tab, null, Modifier.padding(horizontal = 13.dp).size(18.dp))
                }
                SegmentButton(segment == Segment.Private, "Private tabs", "privateTabsToggle", { onSegment(Segment.Private) }) {
                    Icon(Icons.Outlined.VisibilityOff, null, Modifier.padding(horizontal = 13.dp).size(18.dp))
                }
                SegmentButton(segment == Segment.Pc, "Tabs on your PC", "segmentPc", { onSegment(Segment.Pc) }) {
                    Icon(Icons.Outlined.Computer, null, Modifier.padding(horizontal = 13.dp).size(18.dp))
                }
            }
            Row(
                Modifier
                    .weight(1f)
                    .height(48.dp)
                    .onGloballyPositioned { buttonCenter = it.boundsInWindow().center }
                    .clip(RoundedCornerShape(24.dp))
                    .background(colors.primary)
                    .clickable(onClickLabel = "New tab") { onNewTab(buttonCenter) }
                    .testTag("newTabButton"),
                horizontalArrangement = Arrangement.Center,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Add, null, Modifier.size(18.dp), tint = colors.onPrimary)
                Spacer(Modifier.width(8.dp))
                Text(if (segment == Segment.Private) "New private tab" else "New tab", color = colors.onPrimary, fontSize = 15.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
            }
        }
    }
}

@Composable
private fun SegmentButton(on: Boolean, label: String, tag: String, onClick: () -> Unit, content: @Composable () -> Unit) {
    val colors = MaterialTheme.colorScheme
    // The whole bar height is the target (48 dp); the pill inside is 40 dp, as designed.
    Box(
        Modifier
            .height(48.dp)
            .widthIn(min = 48.dp)
            .clickable(interactionSource = null, indication = null, onClick = onClick)
            .semantics { contentDescription = label; role = Role.Tab; selected = on }
            .testTag(tag),
        contentAlignment = Alignment.Center,
    ) {
        Box(
            Modifier
                .height(40.dp)
                .widthIn(min = 44.dp)
                .then(if (on) Modifier.shadow(1.dp, RoundedCornerShape(20.dp)) else Modifier)
                .clip(RoundedCornerShape(20.dp))
                .background(if (on) colors.surface else Color.Transparent),
            contentAlignment = Alignment.Center,
        ) {
            androidx.compose.runtime.CompositionLocalProvider(
                androidx.compose.material3.LocalContentColor provides if (on) colors.onSurface else colors.onSurfaceVariant,
            ) { content() }
        }
    }
}

/** Select mode's floating bar: Group, Bookmark, Close N (Send to PC once a PC is paired). */
@Composable
private fun SelectionBar(count: Int, modifier: Modifier, onGroup: () -> Unit, pc: String?, onSend: () -> Unit, onBookmark: () -> Unit, onClose: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val danger = if (isDark()) Color(0xFFF2A08C) else Color(0xFFB3261E)
    Row(
        modifier
            .navigationBarsPadding()
            .padding(start = 16.dp, end = 16.dp, bottom = 16.dp)
            .fillMaxWidth()
            .height(64.dp)
            .shadow(12.dp, RoundedCornerShape(20.dp))
            .background(colors.surfaceContainerHigh, RoundedCornerShape(20.dp))
            .border(1.dp, colors.outlineVariant, RoundedCornerShape(20.dp)),
        horizontalArrangement = Arrangement.SpaceAround,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        BarButton(Icons.Outlined.Tab, "Group", colors.onSurface, count > 0, "groupSelected", onGroup)
        // Only when a PC is paired.
        if (pc != null) BarButton(Icons.Outlined.Computer, "Send to PC", colors.onSurface, count > 0, "sendSelected", onSend)
        BarButton(Icons.Outlined.BookmarkBorder, "Bookmark", colors.onSurface, count > 0, "bookmarkSelected", onBookmark)
        BarButton(Icons.Outlined.Close, "Close $count", danger, count > 0, "closeSelected", onClose)
    }
}

@Composable
private fun BarButton(icon: androidx.compose.ui.graphics.vector.ImageVector, label: String, tint: Color, enabled: Boolean, tag: String, onClick: () -> Unit) {
    Column(
        Modifier.width(88.dp).height(56.dp).clip(RoundedCornerShape(12.dp)).clickable(enabled = enabled, onClick = onClick).testTag(tag)
            .graphicsLayer { alpha = if (enabled) 1f else 0.4f },
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(icon, null, Modifier.size(20.dp), tint = tint)
        Spacer(Modifier.height(4.dp))
        Text(label, fontSize = 11.sp, fontWeight = FontWeight.Medium, color = tint, maxLines = 1)
    }
}

/** The PC segment until sync exists: what it will show, and the way to Settings. */
@Composable
private fun PcEmpty(b: Browser) {
    val colors = MaterialTheme.colorScheme
    Column(
        Modifier.fillMaxSize().padding(32.dp).testTag("pcEmpty"),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Icon(Icons.Outlined.Computer, null, Modifier.size(40.dp), tint = colors.onSurfaceVariant)
        Spacer(Modifier.height(16.dp))
        Text("Tabs on your PC", fontSize = 18.sp, fontWeight = FontWeight.SemiBold)
        Spacer(Modifier.height(8.dp))
        Text(
            if (b.app.sync.devices.isEmpty()) "Pair Ferrix on your PC to see the tabs open there"
            else "The tabs open on your PC show here after the next sync",
            color = colors.onSurfaceVariant,
            textAlign = androidx.compose.ui.text.style.TextAlign.Center,
        )
        Spacer(Modifier.height(20.dp))
        TextButton(onClick = { b.openSettings(SettingsPage.Devices) }, Modifier.testTag("pcSettings")) { Text("Devices in Settings", fontWeight = FontWeight.SemiBold) }
    }
}
