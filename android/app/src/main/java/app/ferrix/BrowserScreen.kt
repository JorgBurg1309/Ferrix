// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import androidx.compose.runtime.DisposableEffect
import androidx.compose.ui.platform.LocalView
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.outlined.ArrowBack
import androidx.compose.material.icons.automirrored.outlined.ArrowForward
import androidx.compose.material.icons.automirrored.outlined.OpenInNew
import androidx.compose.material.icons.outlined.Add
import androidx.compose.material.icons.outlined.Bookmark
import androidx.compose.material.icons.filled.Bookmark as FilledBookmark
import androidx.compose.material.icons.outlined.BookmarkBorder
import androidx.compose.material.icons.outlined.Bookmarks
import androidx.compose.material.icons.outlined.Close
import androidx.compose.material.icons.outlined.DesktopWindows
import androidx.compose.material.icons.outlined.Download
import androidx.compose.material.icons.outlined.History
import androidx.compose.material.icons.outlined.KeyboardArrowDown
import androidx.compose.material.icons.outlined.KeyboardArrowUp
import androidx.compose.material.icons.outlined.Language
import androidx.compose.material.icons.outlined.Lock
import androidx.compose.material.icons.outlined.MoreVert
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Search
import androidx.compose.material.icons.outlined.Settings
import androidx.compose.material.icons.outlined.Share
import androidx.compose.material.icons.outlined.Shield
import androidx.compose.material.icons.outlined.Star
import androidx.compose.material.icons.outlined.TravelExplore
import androidx.compose.material.icons.outlined.VisibilityOff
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
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.sp
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.painterResource
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.statusBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material.icons.outlined.GridView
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
import uniffi.ferrix_android.servoAvailable
import androidx.compose.runtime.key
import androidx.compose.material.icons.outlined.Science
import androidx.compose.material.icons.outlined.Computer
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
            b.screen != Screen.Browser -> b.up()
            else -> b.back()
        }
    }
    val wide = isWide()
    // A new tab from the tab screen zooms in from its New tab button.
    val zoom = remember { androidx.compose.animation.core.Animatable(1f) }
    var zoomOrigin by remember { mutableStateOf(androidx.compose.ui.graphics.TransformOrigin.Center) }
    val windowSize = LocalWindowInfo.current.containerSize
    LaunchedEffect(b.zoomFrom) {
        // The key is cleared only after the animation: clearing it first re-keyed this effect, which
        // cancelled the animation at its first frame and left the page invisible (a grey screen).
        val from = b.zoomFrom ?: return@LaunchedEffect
        try {
            if (b.reduceMotion || windowSize.width == 0) return@LaunchedEffect
            zoomOrigin = androidx.compose.ui.graphics.TransformOrigin(from.x / windowSize.width, from.y / windowSize.height)
            zoom.snapTo(0.2f)
            zoom.animateTo(1f, androidx.compose.animation.core.tween(280, easing = androidx.compose.animation.core.FastOutSlowInEasing))
        } finally {
            // Whatever ends the animation (a newer one, a fold or rotation, leaving), the page is whole.
            withContext(kotlinx.coroutines.NonCancellable) { zoom.snapTo(1f) }
            if (b.zoomFrom == from) b.zoomFrom = null
        }
    }
    FerrixTheme(dark, tab.private) {
        Box(
            Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background).graphicsLayer {
                scaleX = zoom.value
                scaleY = zoom.value
                // Never fully transparent, so the page can't vanish even mid-animation.
                alpha = 0.3f + 0.7f * (zoom.value - 0.2f) / 0.8f
                transformOrigin = zoomOrigin
            },
        ) {
            if (wide || b.prefs.barTop) {
                // Address bar above the page, always shown; on wide screens with a tab strip, like the desktop.
                Column(Modifier.fillMaxSize()) {
                    if (wide) WideChrome(b, tab, onMenu = { menu = true }) else AddressBar(b, tab, top = true, onMenu = { menu = true })
                    if (b.finding) FindBar(b, top = true)
                    Box(Modifier.weight(1f).fillMaxWidth().consumeWindowInsets(WindowInsets.statusBars)) {
                        if (tab.isNewTab) NewTabPage(b, dark)
                        else Box(Modifier.fillMaxSize().navigationBarsPadding().imePadding()) { PageView(b, tab) }
                    }
                }
            } else {
                // The new tab scene runs under the status bar; pages stay clear of the system bars and keyboard.
                if (tab.isNewTab) NewTabPage(b, dark)
                // Servo pages have no scroll events for the bar to hide on: keep them clear of it.
                else Box(Modifier.fillMaxSize().statusBarsPadding().navigationBarsPadding().imePadding().padding(bottom = if (tab.servo) 61.dp else 0.dp)) { PageView(b, tab) }
                val imeOpen = WindowInsets.isImeVisible
                AnimatedVisibility(
                    visible = (b.barVisible || tab.isNewTab) && !(imeOpen && !b.finding),
                    modifier = Modifier.align(Alignment.BottomCenter),
                    enter = if (b.reduceMotion) EnterTransition.None else slideInVertically { it },
                    exit = if (b.reduceMotion) ExitTransition.None else slideOutVertically { it },
                ) {
                    if (b.finding) FindBar(b) else AddressBar(b, tab, onMenu = { menu = true })
                }
            }
            if (b.editing) EditOverlay(b, tab, top = wide || b.prefs.barTop)
            when (b.screen) {
                Screen.Browser -> {}
                Screen.Tabs -> TabsScreen(b, dark)
                Screen.Bookmarks -> BookmarksScreen(b)
                Screen.History -> HistoryScreen(b)
                Screen.Settings -> SettingsScreen(b)
                Screen.Licenses -> LicensesScreen(b)
            }
            if (menu) PageMenu(b, tab) { menu = false }
            PairingDialog(b)
            b.customView?.let { v ->
                // A fullscreen video has the whole screen; a swipe from the edge shows the system bars.
                val window = (LocalView.current.context as android.app.Activity).window
                DisposableEffect(Unit) {
                    val bars = WindowCompat.getInsetsController(window, window.decorView)
                    bars.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
                    bars.hide(WindowInsetsCompat.Type.systemBars())
                    onDispose { bars.show(WindowInsetsCompat.Type.systemBars()) }
                }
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

/** The tab's WebView inside pull-to-refresh, or its Servo view. */
@Composable
private fun PageView(b: Browser, tab: Tab) {
    if (tab.servo) {
        key(tab.id) {
            AndroidView(
                factory = { ctx -> ServoView(ctx, tab).also { tab.servoView = it } },
                onRelease = { if (tab.servoView === it) tab.servoView = null },
                modifier = Modifier.fillMaxSize().testTag("page"),
            )
        }
        return
    }
    // One container per tab, made with its WebView inside: swapping the WebView of a shown
    // container happens during layout, and it stayed 0×0 (blank) until the next layout pass.
    key(tab.id) {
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
                    srl.post { srl.requestLayout() }
                }
            },
            modifier = Modifier.fillMaxSize().testTag("page"),
        )
    }
}

/** Unfolded foldables and tablets: wide and tall enough for the desktop layout (not a phone on its side). */
@Composable
fun isWide(): Boolean = LocalConfiguration.current.let { it.screenWidthDp >= 600 && it.screenHeightDp >= 480 }

/** Address bar at the bottom (or top): the site, new tab, tab count and menu. */
@Composable
private fun AddressBar(b: Browser, tab: Tab, top: Boolean = false, onMenu: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Surface(color = colors.surfaceContainer, tonalElevation = 0.dp) {
        Column(if (top) Modifier.statusBarsPadding() else Modifier.navigationBarsPadding()) {
            if (!top) ProgressLine(tab)
            Row(Modifier.fillMaxWidth().padding(start = 8.dp, end = 4.dp, top = 6.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                AddressPill(b, tab, Modifier.weight(1f))
                IconButton(onClick = { b.newTab(private = tab.private) }, Modifier.testTag("quickNewTab")) {
                    Icon(Icons.Outlined.Add, if (tab.private) "New private tab" else "New tab")
                }
                val count = b.tabs.count { it.private == tab.private }
                IconButton(onClick = { b.capture(tab); b.screen = Screen.Tabs }, Modifier.testTag("tabsButton").semantics {
                    contentDescription = "Tabs, $count open"
                }) {
                    Box(Modifier.size(22.dp).border(1.5.dp, colors.onSurface, RoundedCornerShape(6.dp)), contentAlignment = Alignment.Center) {
                        Text(if (count > 99) "99+" else "$count", style = MaterialTheme.typography.labelMedium, color = colors.onSurface)
                    }
                }
                IconButton(onClick = onMenu, Modifier.testTag("menuButton")) { Icon(Icons.Outlined.MoreVert, "Menu") }
            }
            if (top) ProgressLine(tab)
        }
    }
}

/** The loading progress as a thin copper line, or a hairline when loaded. */
@Composable
private fun ProgressLine(tab: Tab) {
    if (tab.progress < 100 && !tab.isNewTab) {
        LinearProgressIndicator(
            progress = { tab.progress / 100f },
            modifier = Modifier.fillMaxWidth().height(2.dp),
            drawStopIndicator = {},
        )
    } else HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant)
}

/** The pill with the site: tap to type, swipe sideways to change tabs. */
@Composable
private fun AddressPill(b: Browser, tab: Tab, modifier: Modifier) {
    val colors = MaterialTheme.colorScheme
    val swipe = with(LocalDensity.current) { 64.dp.toPx() }
    var dragged by remember { mutableStateOf(0f) }
    Row(
        modifier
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
            .padding(horizontal = 16.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        val icon = when {
            tab.private -> Icons.Outlined.VisibilityOff
            tab.isNewTab -> Icons.Outlined.Search
            tab.url.startsWith("https://") -> Icons.Outlined.Lock
            else -> Icons.Outlined.Language
        }
        Icon(icon, null, Modifier.size(18.dp), tint = colors.onSurfaceVariant)
        Spacer(Modifier.width(12.dp))
        Text(
            if (tab.isNewTab) "Search or type address" else displayHost(tab.url),
            color = if (tab.isNewTab) colors.onSurfaceVariant else colors.onSurface,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
            style = MaterialTheme.typography.bodyLarge,
        )
    }
}

/** Wide screens: navigation and the address bar on top, the open tabs as pills below, like Ferrix on Windows. */
@Composable
private fun WideChrome(b: Browser, tab: Tab, onMenu: () -> Unit) {
    val colors = MaterialTheme.colorScheme
    Surface(color = colors.surfaceContainer) {
        Column(Modifier.statusBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 8.dp, vertical = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                IconButton(onClick = { b.goBack(tab) }, enabled = tab.canGoBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Back") }
                IconButton(onClick = { b.goForward(tab) }, enabled = tab.canGoForward) { Icon(Icons.AutoMirrored.Outlined.ArrowForward, "Forward") }
                IconButton(onClick = { b.reload(tab) }, enabled = !tab.isNewTab) { Icon(Icons.Outlined.Refresh, "Reload") }
                Spacer(Modifier.width(8.dp))
                Box(Modifier.weight(1f), contentAlignment = Alignment.Center) {
                    AddressPill(b, tab, Modifier.widthIn(max = 720.dp).fillMaxWidth())
                }
                Spacer(Modifier.width(8.dp))
                IconButton(onClick = { b.capture(tab); b.screen = Screen.Tabs }, Modifier.testTag("tabsButton")) { Icon(Icons.Outlined.GridView, "All tabs") }
                IconButton(onClick = onMenu, Modifier.testTag("menuButton")) { Icon(Icons.Outlined.MoreVert, "Menu") }
            }
            TabShelf(b, tab)
            ProgressLine(tab)
        }
    }
}

/** The tab strip of the wide layout: the current tab brightest, a close button on each, then a new tab button.
 *  A group is one track, as on Windows: a pill tinted and outlined in the group's colour holding a solid
 *  chip with its name, then its tabs (gathered where its first tab is). Tapping the chip folds the
 *  group, leaving only the current tab of it. */
@Composable
private fun TabShelf(b: Browser, current: Tab) {
    val shown = b.tabs.filter { it.private == current.private }
    var folded by remember { mutableStateOf(setOf<String>()) }
    val runs = groupRuns(shown)
    val list = rememberLazyListState()
    LaunchedEffect(current) {
        runs.indexOfFirst { (_, members) -> current in members }.takeIf { it >= 0 }?.let { list.animateScrollToItem(it) }
    }
    LazyRow(
        state = list,
        modifier = Modifier.fillMaxWidth().height(48.dp),
        contentPadding = PaddingValues(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        items(runs, key = { (group, members) -> if (group.isEmpty()) members[0].id else "group:$group" }) { (group, members) ->
            if (group.isEmpty()) {
                TabPill(b, members[0], members[0] === current)
                return@items
            }
            val gc = groupColor(b.groupColor(group))
            val isFolded = group in folded
            Row(
                Modifier
                    .height(44.dp)
                    .clip(RoundedCornerShape(22.dp))
                    .background(Color(gc.dot).copy(alpha = 0.12f))
                    .border(1.dp, Color(gc.dot).copy(alpha = 0.55f), RoundedCornerShape(22.dp))
                    .testTag("groupTrack")
                    .padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Row(
                    Modifier
                        .height(28.dp)
                        .clip(RoundedCornerShape(14.dp))
                        // The palette's text shade: AA for the page-coloured name on it in both themes.
                        .background(Color(gc.text))
                        .clickable(onClickLabel = if (isFolded) "Unfold" else "Fold") { folded = if (isFolded) folded - group else folded + group }
                        .semantics { contentDescription = "Group $group, ${members.size} tabs, ${if (isFolded) "folded" else "open"}" }
                        .testTag("groupPill")
                        .padding(horizontal = 12.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    val on = MaterialTheme.colorScheme.surface
                    Text(group, style = MaterialTheme.typography.labelLarge, color = on, maxLines = 1, overflow = TextOverflow.Ellipsis, modifier = Modifier.widthIn(max = 140.dp))
                    if (isFolded) Text(" +${members.size}", style = MaterialTheme.typography.labelLarge, color = on)
                }
                for (t in members) {
                    if (!isFolded || t === current) TabPill(b, t, t === current)
                }
            }
        }
        item(key = "new") {
            IconButton(onClick = { b.newTab(private = current.private) }, Modifier.testTag("quickNewTab")) {
                Icon(Icons.Outlined.Add, if (current.private) "New private tab" else "New tab")
            }
        }
    }
}

/** One tab of the strip. */
@Composable
private fun TabPill(b: Browser, t: Tab, active: Boolean) {
    val colors = MaterialTheme.colorScheme
    Row(
        Modifier
            .widthIn(min = 120.dp, max = 220.dp)
            .height(36.dp)
            .clip(RoundedCornerShape(18.dp))
            .background(if (active) colors.surface else colors.surfaceContainerHigh)
            .then(if (active) Modifier.border(1.dp, colors.outlineVariant, RoundedCornerShape(18.dp)) else Modifier)
            .clickable { b.select(t) }
            .semantics { contentDescription = "${t.title.ifEmpty { "New tab" }}${if (active) ", current tab" else ""}" }
            .testTag("tabPill")
            .padding(start = 12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (t.isNewTab) Image(painterResource(R.drawable.orb), null, Modifier.size(16.dp))
        else LetterIcon(t.title, t.url, 16)
        Spacer(Modifier.width(8.dp))
        Text(
            t.title.ifEmpty { if (t.isNewTab) "New tab" else displayHost(t.url) },
            Modifier.weight(1f, fill = false),
            style = MaterialTheme.typography.labelLarge,
            color = if (active) colors.onSurface else colors.onSurfaceVariant,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        IconButton(onClick = { b.close(t) }, Modifier.size(36.dp)) {
            Icon(Icons.Outlined.Close, "Close tab", Modifier.size(16.dp), tint = colors.onSurfaceVariant)
        }
    }
}

/** What the address bar shows: the host without "www.". */
fun displayHost(url: String): String =
    android.net.Uri.parse(url).host?.removePrefix("www.")?.takeIf { it.isNotEmpty() } ?: url

/** Typing in the address bar: the field sits where the bar is, suggestions run away from it, nearest first. */
@Composable
private fun EditOverlay(b: Browser, tab: Tab, top: Boolean) {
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
            if (top) AddressField(text, { text = it }, focus, b, tab, top = true)
            LazyColumn(Modifier.weight(1f), reverseLayout = !top) {
                items(rows) { s ->
                    ListItem(
                        headlineContent = { Text(s.title.ifEmpty { s.url }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                        supportingContent = if (s.title.isNotEmpty() && s.url.isNotEmpty()) {
                            { Text(s.url, maxLines = 1, overflow = TextOverflow.Ellipsis) }
                        } else null,
                        leadingContent = {
                            Icon(
                                tint = colors.onSurfaceVariant,
                                imageVector = when (s.kind) {
                                    "search" -> Icons.Outlined.Search
                                    "bookmark" -> Icons.Outlined.Star
                                    "history" -> Icons.Outlined.History
                                    else -> Icons.Outlined.Language
                                },
                                contentDescription = null,
                            )
                        },
                        colors = ListItemDefaults.colors(containerColor = colors.surface),
                        modifier = Modifier.clickable { b.load(tab, s.target) }.testTag("suggestion"),
                    )
                }
            }
            if (!top) AddressField(text, { text = it }, focus, b, tab)
        }
    }
}

@Composable
private fun AddressField(text: TextFieldValue, onText: (TextFieldValue) -> Unit, focus: FocusRequester, b: Browser, tab: Tab, top: Boolean = false) {
    val colors = MaterialTheme.colorScheme
    Column {
            if (!top) HorizontalDivider(color = colors.outlineVariant)
            Row(Modifier.padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
                TextField(
                    value = text,
                    onValueChange = onText,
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
                IconButton(onClick = { b.editing = false }) { Icon(Icons.Outlined.Close, "Cancel") }
            }
            if (top) HorizontalDivider(color = colors.outlineVariant)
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
private fun FindBar(b: Browser, top: Boolean = false) {
    var text by remember { mutableStateOf("") }
    val focus = remember { FocusRequester() }
    LaunchedEffect(Unit) { focus.requestFocus() }
    Surface(color = MaterialTheme.colorScheme.surfaceContainer) {
        Row((if (top) Modifier else Modifier.navigationBarsPadding().imePadding()).padding(8.dp), verticalAlignment = Alignment.CenterVertically) {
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
            IconButton(onClick = { b.findNext(false) }) { Icon(Icons.Outlined.KeyboardArrowUp, "Previous match") }
            IconButton(onClick = { b.findNext(true) }) { Icon(Icons.Outlined.KeyboardArrowDown, "Next match") }
            IconButton(onClick = { b.stopFind() }) { Icon(Icons.Outlined.Close, "Close find") }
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
            IconButton(onClick = { go { b.goBack(tab) } }, enabled = tab.canGoBack) { Icon(Icons.AutoMirrored.Outlined.ArrowBack, "Back") }
            IconButton(onClick = { go { b.goForward(tab) } }, enabled = tab.canGoForward) { Icon(Icons.AutoMirrored.Outlined.ArrowForward, "Forward") }
            IconButton(onClick = { go { b.reload(tab) } }, enabled = web) { Icon(Icons.Outlined.Refresh, "Reload") }
            IconButton(
                onClick = {
                    if (bookmarked) b.core.removeBookmark(tab.url) else b.core.addBookmark(tab.title, tab.url)
                    bookmarked = !bookmarked
                },
                enabled = web,
                modifier = Modifier.testTag("bookmarkButton"),
            ) { Icon(if (bookmarked) Icons.Filled.FilledBookmark else Icons.Outlined.BookmarkBorder, if (bookmarked) "Remove bookmark" else "Add bookmark") }
            IconButton(
                onClick = {
                    go {
                        val send = Intent(Intent.ACTION_SEND).setType("text/plain").putExtra(Intent.EXTRA_TEXT, tab.url).putExtra(Intent.EXTRA_SUBJECT, tab.title)
                        ctx.startActivity(Intent.createChooser(send, null))
                    }
                },
                enabled = web,
            ) { Icon(Icons.Outlined.Share, "Share") }
        }
        HorizontalDivider(Modifier.padding(vertical = 8.dp), color = MaterialTheme.colorScheme.outlineVariant)
        MenuRow(Icons.Outlined.Add, "New tab") { go { b.newTab() } }
        MenuRow(Icons.Outlined.VisibilityOff, "New private tab") { go { b.newTab(private = true) } }
        MenuRow(Icons.Outlined.Bookmarks, "Bookmarks") { go { b.screen = Screen.Bookmarks } }
        MenuRow(Icons.Outlined.History, "History") { go { b.screen = Screen.History } }
        MenuRow(Icons.Outlined.Download, "Downloads") { go { ctx.startActivity(Intent(android.app.DownloadManager.ACTION_VIEW_DOWNLOADS)) } }
        if (web) {
            // Find and the desktop site are WebView features; Servo tabs go without them for now.
            if (!tab.servo) {
                MenuRow(Icons.Outlined.TravelExplore, "Find in page") { go { b.finding = true; b.findResult = 0 to 0 } }
                MenuRow(Icons.Outlined.DesktopWindows, "Desktop site", checked = tab.desktopSite) { go { b.setDesktopSite(tab, !tab.desktopSite) } }
            }
            b.app.sync.pc?.takeIf { !tab.private }?.let { pc ->
                MenuRow(Icons.Outlined.Computer, "Send to ${pc.name}", tag = "sendToPc") {
                    go {
                        b.core.syncSendTab(pc.id, tab.url, tab.title)
                        android.widget.Toast.makeText(ctx, "Sent to ${pc.name}", android.widget.Toast.LENGTH_SHORT).show()
                    }
                }
            }
            if (!tab.private && servoAvailable()) {
                MenuRow(Icons.Outlined.Science, "Servo engine (experimental)", checked = tab.servo, tag = "servoSwitch") { go { b.setServo(tab, !tab.servo) } }
            }
            MenuRow(Icons.AutoMirrored.Outlined.OpenInNew, "Open in other app") {
                go {
                    val view = Intent(Intent.ACTION_VIEW, android.net.Uri.parse(tab.url)).addCategory(Intent.CATEGORY_BROWSABLE)
                    runCatching { ctx.startActivity(Intent.createChooser(view, "Open with")) }
                }
            }
            val site = siteKey(tab.url)
            if (site != null && b.prefs.bead) {
                val on = site !in b.prefs.beadAllowed
                MenuRow(
                    Icons.Outlined.Shield,
                    if (on) "Bead: ${tab.blocked} blocked" else "Bead is off for $site",
                    checked = on,
                ) { go { b.allowSite(tab, on) } }
            }
        }
        MenuRow(Icons.Outlined.Settings, "Settings") { go { b.openSettings() } }
        Spacer(Modifier.height(16.dp))
      }
    }
}

@Composable
private fun MenuRow(icon: ImageVector, label: String, checked: Boolean? = null, tag: String = "", onClick: () -> Unit) {
    ListItem(
        headlineContent = { Text(label) },
        leadingContent = { Icon(icon, null) },
        trailingContent = checked?.let { { Switch(checked = it, onCheckedChange = null) } },
        colors = ListItemDefaults.colors(containerColor = MaterialTheme.colorScheme.surfaceContainerLow),
        modifier = Modifier.clickable(onClick = onClick).then(if (tag.isEmpty()) Modifier else Modifier.testTag(tag)),
    )
}

/** A site's letter favicon, as on the desktop: the first letter of its name on one of eight tints,
 *  picked by a hash of the host so a site always keeps its colour (ui/icons.js fxLetter). */
@Composable
fun LetterIcon(title: String, url: String, size: Int = 40) {
    val (letter, bg, fg) = letterTint(title, url, MaterialTheme.colorScheme.background.luminance() < 0.5f)
    Box(
        Modifier.size(size.dp).background(Color(bg), RoundedCornerShape((size / 4).dp)),
        contentAlignment = Alignment.Center,
    ) {
        Text("$letter", color = Color(fg), fontSize = (size * 0.55f).sp, fontWeight = FontWeight.SemiBold, lineHeight = (size * 0.55f).sp)
    }
}

/** A site's letter and its tint (background, letter colour) for the theme. */
fun letterTint(title: String, url: String, dark: Boolean): Triple<Char, Long, Long> {
    val host = android.net.Uri.parse(url).host.orEmpty()
    val labels = host.split('.').filter { it.isNotEmpty() }
    var name = ""
    if (labels.size > 1 && !host.all { it.isDigit() || it == '.' }) {
        name = labels[labels.size - 2]
        if (name.length <= 3 && labels.size > 2) name = labels[labels.size - 3]
    }
    val letter = (name.ifEmpty { title.ifEmpty { host } }.firstOrNull { it.isLetterOrDigit() } ?: '?').uppercaseChar()
    var h = 0L
    for (c in host.ifEmpty { title }) h = (h * 31 + c.code) and 0xFFFFFFFFL
    val (bg, fg) = (if (dark) LetterTintsDark else LetterTintsLight)[(h % 8).toInt()]
    return Triple(letter, bg, fg)
}

// DESIGN.md letter favicon tints (--lf-0…7), background to letter; on Android the lilac tint is
// sand (the Ferrix palette has no purple).
private val LetterTintsLight = listOf(
    0xFFF7E4D8 to 0xFF9C421B, 0xFFDCEFEF to 0xFF0D4F57, 0xFFEDE6DA to 0xFF6B4A2E, 0xFFE4E1DC to 0xFF3B3530,
    0xFFE2E6EE to 0xFF2B4468, 0xFFEFE6D8 to 0xFF6B5536, 0xFFEAE5CF to 0xFF5A4E1E, 0xFFF9E2CF to 0xFF8A3F0E,
)
private val LetterTintsDark = listOf(
    0xFF3A2A21 to 0xFFE8915F, 0xFF1D3436 to 0xFF5CC1C1, 0xFF3A3024 to 0xFFE3C08F, 0xFF30363B to 0xFFECE7E1,
    0xFF24304A to 0xFF8AB0F2, 0xFF3A3328 to 0xFFD9C3A0, 0xFF3A3520 to 0xFFEBC85A, 0xFF3D2A1C to 0xFFF0AE7A,
)

/** A site's short name for tiles: "en.wikipedia.org" → "Wikipedia". */
fun siteName(url: String): String {
    val host = displayHost(url)
    val labels = host.split('.')
    val name = if (labels.size > 1) labels[labels.size - 2].let { if (it.length <= 3 && labels.size > 2) labels[labels.size - 3] else it } else host
    return name.replaceFirstChar { it.uppercaseChar() }
}
