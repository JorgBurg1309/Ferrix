// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.core.tween
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.slideInHorizontally
import androidx.compose.animation.togetherWith
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.Info
import androidx.compose.material.icons.outlined.Palette
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Shield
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
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.runtime.LaunchedEffect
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
import androidx.activity.compose.BackHandler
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
    onBack: () -> Unit = { b.screen = b.screen.up },
    content: @Composable (Modifier) -> Unit,
) {
    Scaffold(
        topBar = {
            TopAppBar(
                title = { Text(title, Modifier.semantics { heading() }) },
                navigationIcon = { IconButton(onClick = onBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Back") } },
                actions = { actions() },
                colors = TopAppBarDefaults.topAppBarColors(containerColor = MaterialTheme.colorScheme.background),
            )
        },
        floatingActionButton = fab,
        containerColor = MaterialTheme.colorScheme.background,
    ) { pad -> content(Modifier.padding(pad)) }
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
    val items = remember(version, b.app.sync.changes) { b.core.bookmarks().reversed() }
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
    val items = remember(query, version, b.app.sync.changes) { b.core.history(query, 500u) }
    Page(b, "History", actions = { TextButton(onClick = { confirm = true }) { Text("Clear") } }) { mod ->
        Column(mod) {
            SearchField(query, { query = it }, "Search history")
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
private fun SearchField(query: String, onChange: (String) -> Unit, placeholder: String, modifier: Modifier = Modifier) {
    TextField(
        query, onChange,
        modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 4.dp),
        placeholder = { Text(placeholder) },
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

private val SettingsPage.icon
    get() = when (this) {
        SettingsPage.General -> Icons.Outlined.Settings
        SettingsPage.Appearance -> Icons.Outlined.Palette
        SettingsPage.Privacy -> Icons.Outlined.Shield
        SettingsPage.Devices -> Icons.Outlined.Devices
        SettingsPage.About -> Icons.Outlined.Info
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
    // A page slides in over the list and back out, a short way.
    AnimatedContent(
        b.settingsPage,
        transitionSpec = {
            val way = if (targetState == null) -1 else 1
            if (b.reduceMotion) EnterTransition.None togetherWith ExitTransition.None
            else (fadeIn(tween(180)) + slideInHorizontally(tween(220)) { way * it / 12 }) togetherWith fadeOut(tween(90))
        },
        label = "settings",
    ) { page ->
        Page(b, page?.title ?: "Settings", onBack = { b.up() }) { mod ->
            Column(mod.verticalScroll(rememberScrollState()).navigationBarsPadding()) {
                when (page) {
                    null -> for (p in SettingsPage.entries) {
                        ListItem(
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            leadingContent = { Icon(p.icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant) },
                            headlineContent = { Text(p.title) },
                            supportingContent = { Text(p.summary) },
                            modifier = Modifier.clickable { b.settingsPage = p }.testTag("settings${p.name}"),
                        )
                    }
                    SettingsPage.General -> {
                        Section("Search engine")
                        for (e in searchEngines()) Choice(e.name, prefs.engine == e.id) { prefs.engine = e.id }
                        Section("Default browser")
                        ListItem(
                                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            headlineContent = { Text("Make Ferrix the default browser") },
                            supportingContent = { Text("Opens Android's default apps settings") },
                            modifier = Modifier.clickable { runCatching { ctx.startActivity(Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS)) } },
                        )
                        Section("Bookmarks")
                        ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Import bookmarks") }, supportingContent = { Text("From an HTML file other browsers export") }, modifier = Modifier.clickable { import.launch(arrayOf("text/html")) })
                        ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Export bookmarks") }, modifier = Modifier.clickable { export.launch("bookmarks.html") })
                    }
                    SettingsPage.Appearance -> {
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
                    }
                    SettingsPage.Privacy -> {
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
                        Section("Browsing data")
                        ListItem(colors = ListItemDefaults.colors(containerColor = Color.Transparent), headlineContent = { Text("Clear browsing data") }, modifier = Modifier.clickable { clearing = true })
                    }
                    SettingsPage.Devices -> {
                        DevicesSection(b)
                    }
                    SettingsPage.About -> {
                        val updater = b.updater
                        ListItem(
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            headlineContent = { Text("Updates") },
                            supportingContent = { Text(updater.text, Modifier.testTag("updateStatus")) },
                            trailingContent = {
                                TextButton(onClick = { if (updater.found == null) updater.check() else updater.install() }, Modifier.testTag("update"), enabled = !updater.busy) {
                                    Text(if (updater.found == null) "Check" else "Update")
                                }
                            },
                        )
                        ListItem(
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            headlineContent = { Text("Open-source licenses") },
                            supportingContent = { Text("The software Ferrix is built from") },
                            modifier = Modifier.clickable { b.screen = Screen.Licenses }.testTag("licenses"),
                        )
                        ListItem(
                            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                            headlineContent = { Text("Report a problem") },
                            supportingContent = { Text("Opens a new issue on GitHub") },
                            modifier = Modifier.clickable { b.newTab(REPORT_URL) }.testTag("reportProblem"),
                        )
                        HorizontalDivider(Modifier.padding(top = 16.dp), color = MaterialTheme.colorScheme.outlineVariant)
                        Text(
                            "Ferrix ${ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName} for Android. Free software under the " +
                                "GNU General Public License, version 3 or later. This program comes with ABSOLUTELY NO WARRANTY.",
                            Modifier.padding(16.dp).testTag("aboutText"),
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
            }
        }
    }
    if (clearing) ClearDialog(b) { clearing = false }
}

/** One third-party component in the APK, from assets/licenses.json (made at build time by
 *  tools/gen_licenses.py from the Gradle and Rust dependencies). */
class OssLibrary(val name: String, val version: String, val kind: String, val license: String, val website: String, val texts: List<Pair<String, String>>)

/** Where "Report a problem" goes: GitHub's new-issue page with Ferrix's forms. */
const val REPORT_URL = "https://github.com/JorgBurg1309/Ferrix/issues/new/choose"

/** Ferrix itself (its license, GPL-3.0-or-later, in full), then the components it is built from. */
private fun loadLicenses(ctx: android.content.Context): Pair<OssLibrary, List<OssLibrary>> {
    val root = org.json.JSONObject(ctx.assets.open("licenses.json").bufferedReader().use { it.readText() })
    val texts = root.getJSONObject("licenses")
    val libs = root.getJSONArray("libraries")
    val own = root.getJSONObject("ferrix")
    val ferrix = OssLibrary(
        "Ferrix", ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName ?: "", "Ferrix", own.getString("license"),
        "https://github.com/JorgBurg1309/Ferrix", listOf("GNU General Public License v3.0" to own.getString("text")),
    )
    return ferrix to (0 until libs.length()).map { i ->
        val l = libs.getJSONObject(i)
        val ids = l.getJSONArray("ids")
        OssLibrary(
            l.getString("name"), l.getString("version"), l.getString("kind"), l.getString("license"), l.optString("website"),
            (0 until ids.length()).map { j -> texts.getJSONObject(ids.getString(j)).let { it.getString("name") to it.getString("text") } },
        )
    }
}

/** Settings > Open-source licenses: Ferrix's version, then every component, searchable; a tap shows its license. */
@Composable
fun LicensesScreen(b: Browser) {
    val ctx = LocalContext.current
    var ferrix by remember { mutableStateOf<OssLibrary?>(null) }
    var libs by remember { mutableStateOf<List<OssLibrary>?>(null) }
    var query by remember { mutableStateOf("") }
    var open by remember { mutableStateOf<OssLibrary?>(null) }
    LaunchedEffect(Unit) {
        val (own, all) = kotlinx.coroutines.withContext(kotlinx.coroutines.Dispatchers.IO) { loadLicenses(ctx) }
        ferrix = own
        libs = all
    }
    BackHandler(open != null) { open = null }
    open?.let { lib ->
        LicenseText(b, lib) { open = null }
        return
    }
    val shown = remember(libs, query) {
        val q = query.trim().lowercase()
        libs.orEmpty().filter { q.isEmpty() || q in it.name.lowercase() || q in it.license.lowercase() }
    }
    val colors = MaterialTheme.colorScheme
    Page(b, "Open-source licenses") { mod ->
        LazyColumn(mod.fillMaxSize().testTag("licenseList")) {
            item {
                Text(
                    "Ferrix ${ctx.packageManager.getPackageInfo(ctx.packageName, 0).versionName} for Android is free software: you can " +
                        "redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free " +
                        "Software Foundation, either version 3 of the License, or (at your option) any later version. This program " +
                        "comes with ABSOLUTELY NO WARRANTY.",
                    Modifier.padding(start = 16.dp, end = 16.dp, bottom = 8.dp),
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.onSurfaceVariant,
                )
                ferrix?.let { own ->
                    ListItem(
                        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                        headlineContent = { Text("GNU General Public License v3.0") },
                        supportingContent = { Text("The license of Ferrix: read it in full") },
                        modifier = Modifier.clickable(onClickLabel = "Read the license") { open = own }.testTag("ferrixLicense"),
                    )
                }
                Text(
                    "Ferrix is built from ${libs?.size ?: "these"} open-source components. Each keeps its own license, shown with it; " +
                        "tap one to read it.",
                    Modifier.padding(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 8.dp),
                    style = MaterialTheme.typography.bodyMedium,
                    color = colors.onSurfaceVariant,
                )
                SearchField(query, { query = it }, "Search licenses", Modifier.testTag("licenseSearch"))
            }
            items(shown, key = { "${it.kind}:${it.name}:${it.version}" }) { lib ->
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    headlineContent = { Text(lib.name, maxLines = 1, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    supportingContent = { Text("${lib.version} · ${lib.license}", maxLines = 2, overflow = androidx.compose.ui.text.style.TextOverflow.Ellipsis) },
                    trailingContent = { Text(lib.kind, style = MaterialTheme.typography.labelSmall, color = colors.onSurfaceVariant) },
                    modifier = Modifier
                        .clickable(onClickLabel = "Read the license") { open = lib }
                        .semantics(mergeDescendants = true) { contentDescription = "${lib.name}, version ${lib.version}, ${lib.license}" }
                        .testTag("licenseRow"),
                )
            }
            if (libs != null && shown.isEmpty()) {
                item { Text("Nothing matches", Modifier.padding(16.dp), color = colors.onSurfaceVariant) }
            }
            item { Spacer(Modifier.navigationBarsPadding()) }
        }
    }
}

/** A component's license, in full. */
@Composable
private fun LicenseText(b: Browser, lib: OssLibrary, back: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Page(b, lib.name, onBack = back) { mod ->
        LazyColumn(mod.fillMaxSize().testTag("licenseText"), contentPadding = PaddingValues(horizontal = 16.dp)) {
            item {
                Text("${lib.version} · ${lib.license}", style = MaterialTheme.typography.bodyMedium, color = colors.onSurfaceVariant)
                if (lib.website.isNotEmpty()) {
                    Text(lib.website, Modifier.padding(top = 4.dp), style = MaterialTheme.typography.bodySmall, color = colors.primary)
                }
            }
            for ((name, text) in lib.texts) {
                item { Text(name, Modifier.padding(top = 24.dp, bottom = 8.dp).semantics { heading() }, style = MaterialTheme.typography.titleSmall) }
                // A paragraph per item, so a long license scrolls smoothly.
                items(text.split("\n\n")) { para ->
                    Text(para.trim(), Modifier.padding(bottom = 12.dp), style = MaterialTheme.typography.bodySmall, color = colors.onSurface)
                }
            }
            item { Spacer(Modifier.navigationBarsPadding()) }
        }
    }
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
