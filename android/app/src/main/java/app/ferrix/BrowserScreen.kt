package app.ferrix

import android.content.Intent
import android.view.ViewGroup
import android.widget.FrameLayout
import androidx.activity.compose.BackHandler
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.EnterTransition
import androidx.compose.animation.ExitTransition
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.isImeVisible
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.statusBarsPadding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.OpenInNew
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Bookmark
import androidx.compose.material.icons.filled.BookmarkBorder
import androidx.compose.material.icons.filled.Bookmarks
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.DesktopWindows
import androidx.compose.material.icons.filled.Download
import androidx.compose.material.icons.filled.History
import androidx.compose.material.icons.filled.KeyboardArrowDown
import androidx.compose.material.icons.filled.KeyboardArrowUp
import androidx.compose.material.icons.filled.Language
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.TravelExplore
import androidx.compose.material.icons.filled.VisibilityOff
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.Surface
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextField
import androidx.compose.material3.TextFieldDefaults
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.swiperefreshlayout.widget.SwipeRefreshLayout
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.withContext
import uniffi.ferrix_android.Suggestion
import uniffi.ferrix_android.parseSuggestions
import uniffi.ferrix_android.siteKey
import uniffi.ferrix_android.suggestUrl
import uniffi.ferrix_android.wantsRemote
import java.net.HttpURLConnection
import java.net.URL

@Composable
fun BrowserScreen(b: Browser, dark: Boolean = when (b.prefs.theme) {
    "light" -> false
    "dark" -> true
    else -> isSystemInDarkTheme()
}) {
    val tab = b.current ?: return
    var menu by remember { mutableStateOf(false) }
    val files = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { r ->
        b.filesChosen(android.webkit.WebChromeClient.FileChooserParams.parseResult(r.resultCode, r.data))
    }
    LaunchedEffect(b.fileRequest) {
        b.fileRequest?.let { runCatching { files.launch(it.createIntent()) }.onFailure { b.filesChosen(null) } }
    }
    BackHandler(b.customView != null || b.editing || b.finding || b.screen != Screen.Browser || tab.canGoBack || !tab.isNewTab || tab.parent != null) {
        when {
            b.customView != null -> b.exitFullscreen()
            b.editing -> b.editing = false
            b.finding -> b.stopFind()
            b.screen != Screen.Browser -> b.screen = Screen.Browser
            else -> b.back()
        }
    }
    FerrixTheme(dark, tab.private) {
        Box(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            // The new tab scene runs under the status bar; pages stay clear of the system bars and keyboard.
            if (tab.isNewTab) NewTabPage(b, dark)
            else Box(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) { PageView(b, tab) }
            val imeOpen = WindowInsets.isImeVisible
            AnimatedVisibility(
                visible = (b.barVisible || tab.isNewTab) && !(imeOpen && !b.finding),
                modifier = Modifier.align(Alignment.BottomCenter),
                enter = if (b.reduceMotion) EnterTransition.None else slideInVertically { it },
                exit = if (b.reduceMotion) ExitTransition.None else slideOutVertically { it },
            ) {
                if (b.finding) FindBar(b) else AddressBar(b, tab, onMenu = { menu = true })
            }
            if (b.editing) EditOverlay(b, tab)
            when (b.screen) {
                Screen.Browser -> {}
                Screen.Tabs -> TabsScreen(b)
                Screen.Bookmarks -> BookmarksScreen(b)
                Screen.History -> HistoryScreen(b)
                Screen.Settings -> SettingsScreen(b)
            }
            if (menu) PageMenu(b, tab) { menu = false }
            b.customView?.let { v ->
                AndroidView(
                    factory = { ctx -> FrameLayout(ctx).apply { setBackgroundColor(android.graphics.Color.BLACK) } },
                    update = { f ->
                        if (f.getChildAt(0) !== v) {
                            f.removeAllViews()
                            (v.parent as? ViewGroup)?.removeView(v)
                            f.addView(v)
                        }
                    },
                    modifier = Modifier.fillMaxSize(),
                )
            }
        }
    }
}

/** The tab's WebView inside pull-to-refresh. */
@Composable
private fun PageView(b: Browser, tab: Tab) {
    AndroidView(
        factory = { ctx -> SwipeRefreshLayout(ctx) },
        update = { srl ->
            val wv = b.webView(tab)
            srl.setOnRefreshListener {
                wv.reload()
                srl.isRefreshing = false
            }
            if (srl.getChildAt(0) !== wv) {
                srl.removeAllViews()
                (wv.parent as? ViewGroup)?.removeView(wv)
                srl.addView(wv)
            }
        },
        modifier = Modifier.fillMaxSize().testTag("page"),
    )
}

/** Address bar at the bottom: the site, tab count and menu. Swipe it sideways to change tabs. */
@Composable
private fun AddressBar(b: Browser, tab: Tab, onMenu: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    val swipe = with(LocalDensity.current) { 64.dp.toPx() }
    Surface(color = colors.surfaceContainer, tonalElevation = 0.dp) {
        Column(Modifier.navigationBarsPadding()) {
            if (tab.progress < 100 && !tab.isNewTab) {
                LinearProgressIndicator(
                    progress = { tab.progress / 100f },
                    modifier = Modifier.fillMaxWidth().height(2.dp),
                    drawStopIndicator = {},
                )
            } else HorizontalDivider(color = colors.outlineVariant)
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                var dragged by remember { mutableStateOf(0f) }
                Row(
                    Modifier
                        .weight(1f)
                        .height(48.dp)
                        .background(colors.surfaceContainerHighest, RoundedCornerShape(24.dp))
                        .pointerInput(tab) {
                            detectHorizontalDragGestures(
                                onDragEnd = {
                                    if (dragged < -swipe) b.switchBy(1) else if (dragged > swipe) b.switchBy(-1)
                                    dragged = 0f
                                },
                            ) { _, d -> dragged += d }
                        }
                        .clickable { b.editing = true }
                        .semantics { contentDescription = "Address bar" }
                        .testTag("addressBar")
                        .padding(horizontal = 14.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val icon = when {
                        tab.private -> Icons.Filled.VisibilityOff
                        tab.isNewTab -> Icons.Filled.Search
                        tab.url.startsWith("https://") -> Icons.Filled.Lock
                        else -> Icons.Filled.Language
                    }
                    Icon(icon, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant)
                    Spacer(Modifier.width(10.dp))
                    Text(
                        if (tab.isNewTab) "Search or type address" else displayHost(tab.url),
                        color = if (tab.isNewTab) colors.onSurfaceVariant else colors.onSurface,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                        style = MaterialTheme.typography.bodyLarge,
                    )
                }
                val count = b.tabs.count { it.private == tab.private }
                IconButton(onClick = { b.capture(tab); b.screen = Screen.Tabs }, Modifier.testTag("tabsButton").semantics {
                    contentDescription = "Tabs, $count open"
                }) {
                    Box(Modifier.size(22.dp).border(2.dp, colors.onSurface, RoundedCornerShape(6.dp)), contentAlignment = Alignment.Center) {
                        Text(if (count > 99) "99+" else "$count", style = MaterialTheme.typography.labelMedium, color = colors.onSurface)
                    }
                }
                IconButton(onClick = onMenu, Modifier.testTag("menuButton")) { Icon(Icons.Filled.MoreVert, "Menu") }
            }
        }
    }
}

/** What the address bar shows: the host without "www.". */
fun displayHost(url: String): String =
    android.net.Uri.parse(url).host?.removePrefix("www.")?.takeIf { it.isNotEmpty() } ?: url

/** Typing in the address bar: the field sits at the bottom, suggestions above it, nearest first. */
@Composable
private fun EditOverlay(b: Browser, tab: Tab) {
    val colors = MaterialTheme.colorScheme
    var text by remember { mutableStateOf(TextFieldValue(tab.url, TextRange(0, tab.url.length))) }
    var remote by remember { mutableStateOf(emptyList<String>()) }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    LaunchedEffect(text.text) {
        remote = emptyList()
        // No search engine suggestions in private tabs, nor for addresses (the page's own URL is
        // the starting text): what is sent never reveals a site the user visits.
        if (tab.private || !wantsRemote(text.text)) return@LaunchedEffect
        delay(150)
        remote = fetchSuggestions(text.text.trim().trimStart('?').trim(), b.prefs.engine)
    }
    val rows: List<Suggestion> = remember(text.text, remote) { b.core.suggest(text.text, remote, b.prefs.engine) }
    Surface(Modifier.fillMaxSize(), color = colors.surface) {
        Column(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding()) {
            LazyColumn(Modifier.weight(1f), reverseLayout = true) {
                items(rows) { s ->
                    ListItem(
                        headlineContent = { Text(s.title.ifEmpty { s.url }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        supportingContent = if (s.title.isNotEmpty() && s.url.isNotEmpty()) {
                            { Text(s.url, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                        } else null,
                        leadingContent = {
                            Icon(
                                when (s.kind) {
                                    "search" -> Icons.Filled.Search
                                    "bookmark" -> Icons.Filled.Star
                                    "history" -> Icons.Filled.History
                                    else -> Icons.Filled.Language
                                },
                                null,
                            )
                        },
                        colors = ListItemDefaults.colors(containerColor = colors.surface),
                        modifier = Modifier.clickable { b.load(tab, s.target) }.testTag("suggestion"),
                    )
                }
            }
            HorizontalDivider(color = colors.outlineVariant)
            Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextField(
                    value = text,
                    onValueChange = { text = it },
                    singleLine = true,
                    placeholder = { Text("Search or type address") },
                    keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go, autoCorrectEnabled = false),
                    keyboardActions = KeyboardActions(onGo = { b.load(tab, text.text) }),
                    shape = RoundedCornerShape(24.dp),
                    colors = TextFieldDefaults.colors(
                        focusedIndicatorColor = colors.surface.copy(alpha = 0f),
                        unfocusedIndicatorColor = colors.surface.copy(alpha = 0f),
                    ),
                    modifier = Modifier.weight(1f).focusRequester(focus).testTag("addressField"),
                )
                IconButton(onClick = { b.editing = false }) { Icon(Icons.Filled.Close, "Cancel") }
            }
        }
    }
}

private suspend fun fetchSuggestions(query: String, engine: String): List<String> = withContext(Dispatchers.IO) {
    runCatching {
        val c = URL(suggestUrl(query, engine)).openConnection() as HttpURLConnection
        c.connectTimeout = 2000
        c.readTimeout = 2000
        try {
            parseSuggestions(c.inputStream.use { it.readBytes() }, query)
        } finally {
            c.disconnect()
        }
    }.getOrDefault(emptyList())
}

@Composable
private fun FindBar(b: Browser) {
    var text by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Row(Modifier.navigationBarsPadding().imePadding().padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
            TextField(
                value = text,
                onValueChange = { text = it; b.find(it) },
                singleLine = true,
                placeholder = { Text("Find in page") },
                suffix = { if (text.isNotEmpty()) Text("${b.findResult.first}/${b.findResult.second}") },
                shape = RoundedCornerShape(24.dp),
                colors = TextFieldDefaults.colors(
                    focusedIndicatorColor = MaterialTheme.colorScheme.surface.copy(alpha = 0f),
                    unfocusedIndicatorColor = MaterialTheme.colorScheme.surface.copy(alpha = 0f),
                ),
                modifier = Modifier.weight(1f).focusRequester(focus),
            )
            IconButton(onClick = { b.findNext(false) }) { Icon(Icons.Filled.KeyboardArrowUp, "Previous match") }
            IconButton(onClick = { b.findNext(true) }) { Icon(Icons.Filled.KeyboardArrowDown, "Next match") }
            IconButton(onClick = { b.stopFind() }) { Icon(Icons.Filled.Close, "Close find") }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun PageMenu(b: Browser, tab: Tab, close: () -> Unit) {
    val ctx = LocalContext.current
    val web = !tab.isNewTab
    var bookmarked by remember(tab.url) { mutableStateOf(web && b.core.isBookmarked(tab.url)) }
    fun go(action: () -> Unit) { close(); action() }
    ModalBottomSheet(onDismissRequest = close, containerColor = MaterialTheme.colorScheme.surfaceContainerLow) {
      Column(Modifier.verticalScroll(rememberScrollState())) {
        Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp), horizontalArrangement = Arrangement.SpaceEvenly) {
            IconButton(onClick = { go { tab.webView?.goBack() } }, enabled = tab.canGoBack) { Icon(Icons.AutoMirrored.Filled.ArrowBack, "Back") }
            IconButton(onClick = { go { tab.webView?.goForward() } }, enabled = tab.canGoForward) { Icon(Icons.AutoMirrored.Filled.ArrowForward, "Forward") }
            IconButton(onClick = { go { tab.webView?.reload() } }, enabled = web) { Icon(Icons.Filled.Refresh, "Reload") }
            IconButton(
                onClick = {
                    if (bookmarked) b.core.removeBookmark(tab.url) else b.core.addBookmark(tab.title, tab.url)
                    bookmarked = !bookmarked
                },
                enabled = web,
                modifier = Modifier.testTag("bookmarkButton"),
            ) { Icon(if (bookmarked) Icons.Filled.Bookmark else Icons.Filled.BookmarkBorder, if (bookmarked) "Remove bookmark" else "Add bookmark") }
            IconButton(
                onClick = {
                    go {
                        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, tab.url).putExtra(Intent.EXTRA_SUBJECT, tab.title)
                        ctx.startActivity(Intent.createChooser(send, null))
                    }
                },
                enabled = web,
            ) { Icon(Icons.Filled.Share, "Share") }
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp), color = MaterialTheme.colorScheme.outlineVariant)
        MenuRow(Icons.Filled.Add, "New tab") { go { b.newTab() } }
        MenuRow(Icons.Filled.VisibilityOff, "New private tab") { go { b.newTab(private = true) } }
        MenuRow(Icons.Filled.Bookmarks, "Bookmarks") { go { b.screen = Screen.Bookmarks } }
        MenuRow(Icons.Filled.History, "History") { go { b.screen = Screen.History } }
        MenuRow(Icons.Filled.Download, "Downloads") { go { ctx.startActivity(Intent(android.app.DownloadManager.ACTION_VIEW_DOWNLOADS)) } }
        if (web) {
            MenuRow(Icons.Filled.TravelExplore, "Find in page") { go { b.finding = true; b.findResult = 0 to 0 } }
            MenuRow(Icons.Filled.DesktopWindows, "Desktop site", checked = tab.desktopSite) { go { b.setDesktopSite(tab, !tab.desktopSite) } }
            MenuRow(Icons.AutoMirrored.Filled.OpenInNew, "Open in other app") {
                go {
                    val view = Intent(Intent.ACTION_VIEW, android.net.Uri.parse(tab.url)).addCategory(Intent.CATEGORY_BROWSABLE)
                    runCatching { ctx.startActivity(Intent.createChooser(view, "Open with")) }
                }
            }
            val site = siteKey(tab.url)
            if (site != null && b.prefs.bead) {
                val on = site !in b.prefs.beadAllowed
                MenuRow(
                    Icons.Filled.Shield,
                    if (on) "Bead: ${tab.blocked} blocked" else "Bead is off for $site",
                    checked = on,
                ) { go { b.allowSite(tab, on) } }
            }
        }
        MenuRow(Icons.Filled.Settings, "Settings") { go { b.screen = Screen.Settings } }
        Spacer(Modifier.height(16.dp))
      }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, checked: Boolean? = null, onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(icon, null) },
        trailingContent = checked?.let { { Switch(checked = it, onCheckedChange = null) } },
        colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        modifier = Modifier.clickable(onClick = onClick),
    )
}

/** A round letter tile for a site (no favicons yet). */
@Composable
fun Monogram(title: String, url: String, size: Int = 40) {
    val letter = (title.ifBlank { displayHost(url) }.firstOrNull { it.isLetterOrDigit() } ?: '?').uppercaseChar()
    Box(
        Modifier.size(size.dp).background(MaterialTheme.colorScheme.primaryContainer, CircleShape),
        contentAlignment = Alignment.Center,
    ) { Text("$letter", color = MaterialTheme.colorScheme.onPrimaryContainer, style = MaterialTheme.typography.titleMedium) }
}
