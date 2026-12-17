package app.ferrix

import android.content.Intent
import android.provider.Settings
import android.text.format.DateUtils
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.Delete
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Checkbox
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.RadioButton
import androidx.compose.material3.Scaffold
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.rememberSwipeToDismissBoxState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import uniffi.ferrix_android.Page
import uniffi.ferrix_android.searchEngines

/** The new tab page: the sunset, the orb, a search box and the most visited sites. */
@Composable
fun NewTabPage(b: Browser, dark: Boolean) {
    val tiles = remember(b.current) {
        b.core.topSites(8u).ifEmpty { b.core.bookmarks().take(8) }
    }
    // On a tall phone the scene fills the lower part, its sky colour continues above it.
    Box(Modifier.fillMaxSize().background(Color(0xFF0B3D44))) {
        Image(
            painterResource(R.drawable.sunset),
            contentDescription = null,
            contentScale = ContentScale.Crop,
            alignment = Alignment.BottomCenter,
            modifier = Modifier.fillMaxWidth().fillMaxHeight(0.62f).align(Alignment.BottomCenter),
        )
        // Muted like the desktop scene (--sunset-dim), lighter in dark so the sun keeps its copper.
        Box(Modifier.fillMaxSize().background(if (dark) Color(0x6616191B) else Color(0x40464A4A)))
        Column(
            Modifier.fillMaxSize().statusBarsPadding().verticalScroll(rememberScrollState()).padding(horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Spacer(Modifier.height(72.dp))
            Image(painterResource(R.drawable.orb), contentDescription = "Ferrix", modifier = Modifier.size(64.dp))
            Spacer(Modifier.height(24.dp))
            Row(
                Modifier
                    .widthIn(max = 560.dp)
                    .fillMaxWidth()
                    .height(52.dp)
                    .shadow(8.dp, RoundedCornerShape(26.dp))
                    .clip(RoundedCornerShape(26.dp))
                    .background(MaterialTheme.colorScheme.surface)
                    .border(1.dp, SunsetEdge, RoundedCornerShape(26.dp))
                    .clickable { b.editing = true }
                    .semantics { contentDescription = "Search or type address" }
                    .testTag("newTabSearch")
                    .padding(horizontal = 18.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Icon(Icons.Outlined.Search, null, Modifier.size(20.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                Spacer(Modifier.width(12.dp))
                Text("Search or type address", color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            Spacer(Modifier.height(32.dp))
            // Most visited sites on dark glass over the scene, like the desktop's tiles.
            FlowRow(
                Modifier.widthIn(max = 560.dp).fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
                maxItemsInEachRow = 4,
            ) {
                for (p in tiles) {
                    Column(
                        Modifier
                            .weight(1f)
                            .clip(RoundedCornerShape(16.dp))
                            .background(SunsetGlass)
                            .border(1.dp, SunsetEdge, RoundedCornerShape(16.dp))
                            .clickable { b.current?.let { b.load(it, p.url) } }
                            .padding(vertical = 12.dp, horizontal = 4.dp),
                        horizontalAlignment = Alignment.CenterHorizontally,
                    ) {
                        LetterIcon(p.title, p.url, 40)
                        Spacer(Modifier.height(8.dp))
                        Text(
                            siteName(p.url),
                            color = SunsetText,
                            style = MaterialTheme.typography.labelMedium,
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                // Keep the last row's tiles the same width as the others.
                repeat((4 - tiles.size % 4) % 4) { Spacer(Modifier.weight(1f)) }
            }
            Spacer(Modifier.height(120.dp))
        }
    }
}

// The new tab scene's text and glass (DESIGN.md --sunset-text, --sunset-glass, --sunset-edge).
private val SunsetText = Color(0xFFF3EEE7)
private val SunsetGlass = Color(0x8C062429)
private val SunsetEdge = Color(0x38F3EEE7)

/** A full-screen page with a title bar and back arrow. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Page(
    b: Browser,
    title: String,
    actions: @Composable () -> Unit = {},
    fab: @Composable () -> Unit = {},
    content: @Composable (Modifier) -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(title, Modifier.semantics { heading() }) },
                navigationIcon = { IconButton(onClick = { b.screen = Screen.Browser }) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Back") } },
                actions = { actions() },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        floatingActionButton = fab,
        containerColor = MaterialTheme.colorScheme.background,
    ) { pad -> content(Modifier.padding(pad)) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
fun TabsScreen(b: Browser) {
    val current = b.current ?: return
    var private by remember { mutableStateOf(current.private) }
    var grouping by remember { mutableStateOf<Tab?>(null) }
    val shown = b.tabs.filter { it.private == private }
    // Tabs in no group first, then each group as a section.
    val sections = shown.groupBy { it.group }.toSortedMap(compareBy { it })
    Page(
        b,
        "Tabs",
        fab = {
            FloatingActionButton(
                onClick = { b.newTab(private = private) },
                Modifier.testTag("newTabButton"),
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
            ) {
                Icon(Icons.Outlined.Add, if (private) "New private tab" else "New tab")
            }
        },
    ) { mod ->
        Column(mod) {
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 8.dp)) {
                SegmentedButton(!private, { private = false }, SegmentedButtonDefaults.itemShape(0, 2), icon = {}) { Counted("Tabs", b.tabs.count { !it.private }) }
                SegmentedButton(private, { private = true }, SegmentedButtonDefaults.itemShape(1, 2), Modifier.testTag("privateTabsToggle"), icon = {}) {
                    Counted("Private", b.tabs.count { it.private })
                }
            }
            if (shown.isEmpty()) {
                Text(
                    if (private) "Private tabs keep no history, and their cookies go when the last one closes." else "No tabs",
                    Modifier.padding(24.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            LazyVerticalGrid(GridCells.Adaptive(160.dp), Modifier.fillMaxSize().navigationBarsPadding(), contentPadding = androidx.compose.foundation.layout.PaddingValues(12.dp)) {
                for ((group, list) in sections) {
                    if (group.isNotEmpty()) {
                        item(span = { GridItemSpan(maxLineSpan) }, key = "group:$group") {
                            Text(group, Modifier.padding(8.dp, 16.dp, 8.dp, 4.dp).semantics { heading() }, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                    }
                    items(list, key = { it.id }) { tab -> TabCard(b, tab, tab === current, onGroup = { grouping = tab }) }
                }
            }
        }
    }
    grouping?.let { tab -> GroupDialog(tab, b.tabs.map { it.group }.filter { it.isNotEmpty() }.distinct()) { grouping = null; b.save() } }
}

/** A label with its count in the muted text colour: "Tabs 4". */
@Composable
private fun Counted(label: String, n: Int) {
    Text(buildAnnotatedString {
        append(label)
        withStyle(SpanStyle(color = MaterialTheme.colorScheme.onSurfaceVariant)) { append("  $n") }
    })
}

@OptIn(ExperimentalMaterial3Api::class, androidx.compose.foundation.ExperimentalFoundationApi::class)
@Composable
private fun TabCard(b: Browser, tab: Tab, selected: Boolean, onGroup: () -> Unit) {
    val dismiss = rememberSwipeToDismissBoxState()
    var menu by remember { mutableStateOf(false) }
    SwipeToDismissBox(
        dismiss,
        backgroundContent = {},
        onDismiss = { b.close(tab) },
        modifier = Modifier.padding(6.dp),
    ) {
        Card(
            colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surface),
            modifier = Modifier
                .then(if (selected) Modifier.border(2.dp, MaterialTheme.colorScheme.primary, RoundedCornerShape(12.dp)) else Modifier)
                .combinedClickable(onClick = { b.select(tab) }, onLongClick = { menu = true }, onLongClickLabel = "Tab group")
                .semantics { contentDescription = "${tab.title.ifEmpty { "New tab" }}${if (selected) ", current tab" else ""}" }
                .testTag("tabCard"),
        ) {
            Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    tab.title.ifEmpty { if (tab.isNewTab) "New tab" else displayHost(tab.url) },
                    Modifier.weight(1f),
                    style = MaterialTheme.typography.labelLarge,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                IconButton(onClick = { b.close(tab) }) { Icon(Icons.Outlined.Close, "Close tab", Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant) }
            }
            Box(Modifier.fillMaxWidth().aspectRatio(0.8f).background(MaterialTheme.colorScheme.surfaceContainerHigh)) {
                val thumb = tab.thumbnail
                when {
                    tab.isNewTab -> Image(painterResource(R.drawable.sunset), null, contentScale = ContentScale.Crop, alignment = Alignment.BottomCenter, modifier = Modifier.fillMaxSize())
                    thumb != null -> Image(thumb, null, contentScale = ContentScale.Crop, alignment = Alignment.TopCenter, modifier = Modifier.fillMaxSize())
                    else -> Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { LetterIcon(tab.title, tab.url, 48) }
                }
            }
        }
        DropdownMenu(menu, { menu = false }) {
            DropdownMenuItem({ Text("Add to group…") }, onClick = { menu = false; onGroup() })
            if (tab.group.isNotEmpty()) DropdownMenuItem({ Text("Remove from group") }, onClick = { menu = false; tab.group = ""; b.save() })
        }
    }
}

@Composable
private fun GroupDialog(tab: Tab, groups: List<String>, done: () -> Unit) {
    var name by remember { mutableStateOf(tab.group) }
    AlertDialog(
        onDismissRequest = done,
        title = { Text("Tab group") },
        text = {
            Column {
                OutlinedTextField(name, { name = it }, label = { Text("Group name") }, singleLine = true)
                for (g in groups) TextButton(onClick = { name = g }) { Text(g) }
            }
        },
        confirmButton = { TextButton(onClick = { tab.group = name.trim(); done() }) { Text("Save") } },
        dismissButton = { TextButton(onClick = done) { Text("Cancel") } },
    )
}

@Composable
private fun PageRow(p: Page, supporting: String, open: () -> Unit, delete: () -> Unit, deleteLabel: String) {
    ListItem(
        headlineContent = { Text(p.title.ifBlank { p.url }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        supportingContent = { Text(supporting, maxLines = 1, overflow = TextOverflow.Ellipsis) },
        leadingContent = { LetterIcon(p.title, p.url, 36) },
        trailingContent = { IconButton(onClick = delete) { Icon(Icons.Outlined.Delete, deleteLabel) } },
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        modifier = Modifier.clickable(onClick = open),
    )
}

private fun Browser.open(url: String) {
    current?.let { load(it, url) }
    screen = Screen.Browser
}

@Composable
fun BookmarksScreen(b: Browser) {
    var version by remember { mutableIntStateOf(0) }
    val items = remember(version) { b.core.bookmarks().reversed() }
    Page(b, "Bookmarks") { mod ->
        if (items.isEmpty()) Text("Bookmarks you add from the menu show here.", mod.padding(24.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
        LazyColumn(mod.testTag("bookmarkList")) {
            items(items, key = { it.url }) { p ->
                PageRow(p, displayHost(p.url), { b.open(p.url) }, { b.core.removeBookmark(p.url); version++ }, "Delete bookmark")
            }
        }
    }
}

@Composable
fun HistoryScreen(b: Browser) {
    var query by remember { mutableStateOf("") }
    var version by remember { mutableIntStateOf(0) }
    var confirm by remember { mutableStateOf(false) }
    val items = remember(query, version) { b.core.history(query, 500u) }
    Page(b, "History", actions = { TextButton(onClick = { confirm = true }) { Text("Clear") } }) { mod ->
        Column(mod) {
            TextField(
                query, { query = it },
                Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
                placeholder = { Text("Search history") },
                leadingIcon = { Icon(Icons.Outlined.Search, null) },
                singleLine = true,
                shape = RoundedCornerShape(24.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = Color.Transparent,
                    unfocusedIndicatorColor = Color.Transparent,
                    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHighest,
                ),
            )
            LazyColumn {
                items(items, key = { it.url }) { p ->
                    val now = System.currentTimeMillis()
                    val ago = if (now - p.time < DateUtils.MINUTE_IN_MILLIS) "Just now"
                    else DateUtils.getRelativeTimeSpanString(p.time, now, DateUtils.MINUTE_IN_MILLIS)
                    PageRow(p, "${displayHost(p.url)} · $ago", { b.open(p.url) }, { b.core.removeHistory(p.url); version++ }, "Delete from history")
                }
            }
        }
    }
    if (confirm) {
        AlertDialog(
            onDismissRequest = { confirm = false },
            title = { Text("Clear all history?") },
            confirmButton = { TextButton(onClick = { b.core.clearHistory(); version++; confirm = false }) { Text("Clear") } },
            dismissButton = { TextButton(onClick = { confirm = false }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun Section(title: String) {
    Text(
        title,
        Modifier.padding(start = 16.dp, top = 24.dp, bottom = 8.dp).semantics { heading() },
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
    )
}

@Composable
private fun Choice(label: String, selected: Boolean, onClick: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().height(48.dp).selectable(selected, onClick = onClick, role = Role.RadioButton).padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        RadioButton(selected, onClick = null)
        Spacer(Modifier.width(16.dp))
        Text(label)
    }
}

@Composable
fun SettingsScreen(b: Browser) {
    val ctx = LocalContext.current
    val prefs = b.prefs
    var clearing by remember { mutableStateOf(false) }
    val import = rememberLauncherForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        val html = runCatching { ctx.contentResolver.openInputStream(uri)?.use { it.readBytes().decodeToString() } }.getOrNull()
        val n = html?.let { b.core.importBookmarks(it).toInt() } ?: 0
        Toast.makeText(ctx, if (html == null) "Couldn't read the file" else "$n bookmarks imported", Toast.LENGTH_SHORT).show()
    }
    val export = rememberLauncherForActivityResult(ActivityResultContracts.CreateDocument("text/html")) { uri ->
        uri ?: return@rememberLauncherForActivityResult
        val ok = runCatching { ctx.contentResolver.openOutputStream(uri)?.use { it.write(b.core.exportBookmarks().toByteArray()) } }.isSuccess
        Toast.makeText(ctx, if (ok) "Bookmarks exported" else "Couldn't write the file", Toast.LENGTH_SHORT).show()
    }
    Page(b, "Settings") { mod ->
        Column(mod.verticalScroll(rememberScrollState()).navigationBarsPadding()) {
            Section("Search engine")
            for (e in searchEngines()) Choice(e.name, prefs.engine == e.id) { prefs.engine = e.id }

            Section("Bead")
            ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                headlineContent = { Text("Block ads and trackers") },
                supportingContent = { Text("EasyList and EasyPrivacy, built in") },
                trailingContent = { Switch(prefs.bead, onCheckedChange = null) },
                modifier = Modifier.selectable(prefs.bead, role = Role.Switch) { b.setBead(!prefs.bead) }.testTag("beadSwitch"),
            )
            for (site in prefs.beadAllowed.sorted()) {
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    headlineContent = { Text(site) },
                    supportingContent = { Text("Bead is off here") },
                    trailingContent = { IconButton(onClick = { b.core.allowSite(false, site, false); b.core.allowSite(true, site, false); prefs.beadAllowed -= site }) { Icon(Icons.Outlined.Delete, "Turn Bead back on for $site") } },
                )
            }

            Section("Theme")
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                val themes = listOf("system" to "System", "light" to "Light", "dark" to "Dark")
                themes.forEachIndexed { i, (id, label) ->
                    SegmentedButton(prefs.theme == id, { prefs.theme = id }, SegmentedButtonDefaults.itemShape(i, themes.size), icon = {}) { Text(label) }
                }
            }

            Section("Address bar")
            SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth().padding(horizontal = 16.dp)) {
                SegmentedButton(!prefs.barTop, { prefs.barTop = false }, SegmentedButtonDefaults.itemShape(0, 2), icon = {}) { Text("Bottom") }
                SegmentedButton(prefs.barTop, { prefs.barTop = true }, SegmentedButtonDefaults.itemShape(1, 2), Modifier.testTag("barTop"), icon = {}) { Text("Top") }
            }
            if (isWide()) {
                Text(
                    "On this wide screen it is always on top, with the tabs below it",
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp),
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    style = MaterialTheme.typography.bodySmall,
                )
            }

            Section("Browsing data")
            ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Clear browsing data") }, modifier = Modifier.clickable { clearing = true })
            ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Import bookmarks") }, supportingContent = { Text("From an HTML file other browsers export") }, modifier = Modifier.clickable { import.launch(arrayOf("text/html")) })
            ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Export bookmarks") }, modifier = Modifier.clickable { export.launch("bookmarks.html") })

            Section("Default browser")
            ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                headlineContent = { Text("Make Ferrix the default browser") },
                supportingContent = { Text("Opens Android's default apps settings") },
                modifier = Modifier.clickable { runCatching { ctx.startActivity(Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS)) } },
            )
            HorizontalDivider(Modifier.padding(top = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
            Text(
                "Ferrix ${ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName} for Android",
                Modifier.padding(16.dp),
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                style = MaterialTheme.typography.bodySmall,
            )
        }
    }
    if (clearing) ClearDialog(b) { clearing = false }
}

@Composable
private fun ClearDialog(b: Browser, done: () -> Unit) {
    var history by remember { mutableStateOf(true) }
    var cookies by remember { mutableStateOf(true) }
    var cache by remember { mutableStateOf(true) }
    val ctx = LocalContext.current
    @Composable
    fun Check(label: String, on: Boolean, set: (Boolean) -> Unit) {
        Row(
            Modifier.fillMaxWidth().height(48.dp).selectable(on, role = Role.Checkbox) { set(!on) },
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Checkbox(on, onCheckedChange = null)
            Spacer(Modifier.width(12.dp))
            Text(label)
        }
    }
    AlertDialog(
        onDismissRequest = done,
        title = { Text("Clear browsing data") },
        text = {
            Column {
                Check("History", history) { history = it }
                Check("Cookies and site data", cookies) { cookies = it }
                Check("Cached images and files", cache) { cache = it }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                b.clearData(history, cookies, cache)
                Toast.makeText(ctx, "Cleared", Toast.LENGTH_SHORT).show()
                done()
            }) { Text("Clear") }
        },
        dismissButton = { TextButton(onClick = done) { Text("Cancel") } },
    )
}
