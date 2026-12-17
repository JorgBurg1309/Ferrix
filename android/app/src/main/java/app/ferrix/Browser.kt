package app.ferrix

import android.annotation.SuppressLint
import android.app.DownloadManager
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Canvas
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.os.Message
import android.view.View
import android.webkit.CookieManager
import android.webkit.URLUtil
import android.webkit.ValueCallback
import android.webkit.WebChromeClient
import android.webkit.WebResourceRequest
import android.webkit.WebResourceResponse
import android.webkit.WebSettings
import android.webkit.WebStorage
import android.webkit.WebView
import android.webkit.WebViewClient
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.core.content.getSystemService
import androidx.core.graphics.scale
import androidx.webkit.ProfileStore
import androidx.webkit.WebViewCompat
import androidx.webkit.WebViewFeature
import org.json.JSONObject
import uniffi.ferrix_android.OpenTab
import uniffi.ferrix_android.ServoHost
import uniffi.ferrix_android.ServoState
import uniffi.ferrix_android.servoAvailable
import uniffi.ferrix_android.servoBack
import uniffi.ferrix_android.servoClose
import uniffi.ferrix_android.servoForward
import uniffi.ferrix_android.servoInit
import uniffi.ferrix_android.servoLoad
import uniffi.ferrix_android.servoReload
import uniffi.ferrix_android.servoSpin
import uniffi.ferrix_android.newGuid
import uniffi.ferrix_android.resolveInput
import uniffi.ferrix_android.siteKey
import java.io.ByteArrayInputStream

/** One tab. `url` is empty on the new tab page. */
class Tab(val id: Long, val guid: String, val private: Boolean, url: String, title: String, group: String) {
    var url by mutableStateOf(url)
    var title by mutableStateOf(title)
    /** Tab group name; empty when in no group. */
    var group by mutableStateOf(group)
    var progress by mutableIntStateOf(100)
    var canGoBack by mutableStateOf(false)
    var canGoForward by mutableStateOf(false)
    var thumbnail by mutableStateOf<ImageBitmap?>(null)
    var desktopSite by mutableStateOf(false)
    var blocked by mutableIntStateOf(0)
    var lastUsed = System.currentTimeMillis()
    /** The tab that opened this one: closing it with Back returns there. */
    var parent: Tab? = null
    /** Null while the tab is not shown and its WebView was let go (memory); `state` restores it. */
    var webView: WebView? = null
    var state: Bundle? = null
    /** Drawn by Servo instead of the system WebView (experimental, never in private tabs). */
    var servo by mutableStateOf(false)
    /** Servo has this tab's page open (its surface is on screen). */
    var servoOpen = false
    /** The Servo view on screen, for the soft keyboard. */
    var servoView: ServoView? = null
    val isNewTab get() = url.isEmpty()
}

/** The full-screen pages over the browser. */
enum class Screen { Browser, Tabs, Bookmarks, History, Settings }

/** All tabs and their WebViews. Lives as long as the activity (WebView needs it for popups). */
class Browser(private val activity: ComponentActivity) {
    val app = activity.application as FerrixApp
    val core get() = app.core
    val prefs get() = app.prefs
    val tabs = mutableStateListOf<Tab>()
    var current by mutableStateOf<Tab?>(null)
        private set
    var screen by mutableStateOf(Screen.Browser)
    var editing by mutableStateOf(false)
    var barVisible by mutableStateOf(true)
    var finding by mutableStateOf(false)
    var findResult by mutableStateOf(0 to 0)
    /** A page's full-screen video. */
    var customView by mutableStateOf<View?>(null)
    private var customViewDone: WebChromeClient.CustomViewCallback? = null
    /** A page asked for files (`<input type=file>`); the UI opens the picker. */
    var fileRequest by mutableStateOf<WebChromeClient.FileChooserParams?>(null)
    private var fileCallback: ValueCallback<Array<Uri>>? = null
    private var nextId = 1L
    /** "Remove animations" (animator scale 0): slides become cuts. */
    val reduceMotion get() =
        android.provider.Settings.Global.getFloat(activity.contentResolver, android.provider.Settings.Global.ANIMATOR_DURATION_SCALE, 1f) == 0f

    init {
        servoBrowser = this
        dropPrivateProfile()
        for (t in core.loadTabs()) {
            tabs += Tab(nextId++, t.guid, false, t.url, t.title, t.group).also { it.lastUsed = t.lastUsed }
        }
        val last = tabs.maxByOrNull { it.lastUsed }
        if (last != null) current = last else newTab()
    }

    fun save() {
        core.saveTabs(tabs.filter { !it.private }.map { OpenTab(it.guid, it.url, it.title, it.group, it.lastUsed) })
    }

    /** Opens a tab with `input` (an address or words to search), or the new tab page. */
    fun newTab(input: String = "", private: Boolean = false, parent: Tab? = null): Tab {
        val tab = Tab(nextId++, newGuid(), private, "", "", parent?.group ?: "")
        tab.parent = parent
        val at = parent?.let { tabs.indexOf(it) + 1 } ?: tabs.size
        tabs.add(at, tab)
        select(tab)
        if (input.isNotBlank()) load(tab, input)
        save()
        return tab
    }

    fun select(tab: Tab) {
        current?.let { capture(it) }
        tab.lastUsed = System.currentTimeMillis()
        current = tab
        barVisible = true
        finding = false
        screen = Screen.Browser
    }

    fun close(tab: Tab) {
        val i = tabs.indexOf(tab)
        if (i < 0) return
        tabs.removeAt(i)
        core.forgetTab(tab.id.toULong())
        tab.webView?.destroy()
        tab.webView = null
        if (tab.servo) servoClose(tab.id.toULong())
        if (tab.private && tabs.none { it.private }) dropPrivateProfile()
        if (current === tab) {
            val same = tabs.filter { it.private == tab.private }
            val next = tab.parent?.takeIf { it in tabs } ?: same.getOrNull(i.coerceAtMost(same.size - 1)) ?: same.lastOrNull()
            val other = next ?: tabs.maxByOrNull { it.lastUsed }
            when {
                other == null -> newTab()
                // In the tab grid the grid stays open.
                screen == Screen.Tabs -> current = other
                else -> select(other)
            }
        }
        save()
    }

    /** Shows what was typed in the address bar in `tab`. */
    fun load(tab: Tab, input: String) {
        val url = resolveInput(input, prefs.engine) ?: return
        tab.url = url
        // A Servo tab not on screen yet opens at tab.url when its view comes.
        if (tab.servo) { if (tab.servoOpen) servoLoad(tab.id.toULong(), url) } else webView(tab).loadUrl(url)
        editing = false
    }

    fun goHome(tab: Tab) {
        if (tab.servo) servoClose(tab.id.toULong())
        tab.servo = false
        tab.url = ""
        tab.title = ""
        tab.webView?.destroy()
        tab.webView = null
        tab.state = null
    }

    /** Back: page history, then the tab that opened this one. False when there is nothing to go back to. */
    fun back(): Boolean {
        val tab = current ?: return false
        return when {
            if (tab.servo) tab.canGoBack else tab.webView?.canGoBack() == true -> { goBack(tab); true }
            !tab.isNewTab && tab.parent == null -> { goHome(tab); true }
            tab.parent != null -> { close(tab); true }
            else -> false
        }
    }

    fun goBack(tab: Tab) {
        if (tab.servo) servoBack(tab.id.toULong()) else tab.webView?.goBack()
    }

    fun goForward(tab: Tab) {
        if (tab.servo) servoForward(tab.id.toULong()) else tab.webView?.goForward()
    }

    fun reload(tab: Tab) {
        if (tab.servo) servoReload(tab.id.toULong()) else tab.webView?.reload()
    }

    /** Shows the tab's page in Servo (on) or the system WebView (off), at the same address. */
    fun setServo(tab: Tab, on: Boolean) {
        if (tab.private || tab.servo == on || (on && !servoAvailable())) return
        if (on) {
            tab.webView?.destroy()
            tab.webView = null
            tab.state = null
        } else servoClose(tab.id.toULong())
        tab.canGoBack = false
        tab.canGoForward = false
        tab.blocked = 0
        tab.servo = on
    }

    /** Servo reports what a tab shows (main thread). */
    fun servoChanged(id: Long, s: ServoState) {
        val tab = tabs.find { it.id == id && it.servo } ?: return
        if (s.url.isNotEmpty()) tab.url = s.url
        tab.title = s.title
        tab.canGoBack = s.canBack
        tab.canGoForward = s.canForward
        tab.blocked = s.blocked.toInt()
        if (s.loadingKnown) {
            tab.progress = if (s.loading) 30 else 100
            if (!s.loading && s.url.isNotEmpty()) {
                core.recordVisit(s.url, s.title)
                save()
            }
        }
    }

    /** Switches to the next (+1) or previous (-1) tab of the same kind (private or not). */
    fun switchBy(step: Int) {
        val tab = current ?: return
        val same = tabs.filter { it.private == tab.private }
        val next = same.getOrNull(same.indexOf(tab) + step) ?: return
        select(next)
    }

    /** Keeps a small picture of the tab for the tab grid. */
    fun capture(tab: Tab) {
        val wv = tab.webView ?: return
        if (wv.width == 0 || wv.height == 0) return
        val bmp = Bitmap.createBitmap(wv.width, wv.height, Bitmap.Config.ARGB_8888)
        wv.draw(Canvas(bmp))
        tab.thumbnail = bmp.scale(wv.width / 3, wv.height / 3).asImageBitmap()
        bmp.recycle()
    }

    /** The tab's WebView, created (and restored) when needed. Only a few stay alive: the least recently
     *  used ones are let go and come back from their saved state when shown again. */
    fun webView(tab: Tab): WebView {
        tab.webView?.let { return it }
        val wv = create(tab)
        tab.webView = wv
        val state = tab.state
        tab.state = null
        if (state != null) wv.restoreState(state) else if (!tab.isNewTab) wv.loadUrl(tab.url)
        for (old in leastRecent(tabs.filter { it.webView != null && it !== tab }, MAX_LIVE - 1) { it.lastUsed }) {
            old.state = Bundle().also { old.webView?.saveState(it) }
            old.webView?.destroy()
            old.webView = null
        }
        return wv
    }

    fun setDesktopSite(tab: Tab, on: Boolean) {
        tab.desktopSite = on
        tab.webView?.let { applyUserAgent(it, on); it.reload() }
    }

    /** Turns Bead off (allow) or on for the current page's site, then reloads. */
    fun allowSite(tab: Tab, allow: Boolean) {
        val site = siteKey(tab.url) ?: return
        core.allowSite(false, site, allow)
        core.allowSite(true, site, allow)
        prefs.beadAllowed = if (allow) prefs.beadAllowed + site else prefs.beadAllowed - site
        reload(tab)
    }

    fun setBead(on: Boolean) {
        prefs.bead = on
        core.setBead(false, on)
        core.setBead(true, on)
    }

    fun find(text: String) {
        current?.webView?.findAllAsync(text)
    }

    fun findNext(forward: Boolean) {
        current?.webView?.findNext(forward)
    }

    fun stopFind() {
        finding = false
        current?.webView?.clearMatches()
    }

    fun filesChosen(uris: Array<Uri>?) {
        fileCallback?.onReceiveValue(uris)
        fileCallback = null
        fileRequest = null
    }

    fun exitFullscreen() {
        customViewDone?.onCustomViewHidden()
        customViewDone = null
        customView = null
    }

    fun clearData(history: Boolean, cookies: Boolean, cache: Boolean) {
        if (history) core.clearHistory()
        if (cookies) {
            CookieManager.getInstance().removeAllCookies(null)
            WebStorage.getInstance().deleteAllData()
        }
        if (cache) (tabs.firstNotNullOfOrNull { it.webView } ?: WebView(activity).also { it.destroy() }).clearCache(true)
    }

    fun destroy() {
        save()
        tabs.forEach { it.webView?.destroy(); if (it.servo) servoClose(it.id.toULong()) }
        if (servoBrowser === this) servoBrowser = null
        dropPrivateProfile()
    }

    /** Private tabs share one WebView profile; deleting it removes their cookies and site data. */
    private fun dropPrivateProfile() {
        if (WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) {
            runCatching { ProfileStore.getInstance().deleteProfile(PRIVATE_PROFILE) }
        }
    }

    @SuppressLint("SetJavaScriptEnabled")
    private fun create(tab: Tab): WebView {
        val wv = WebView(activity)
        if (tab.private && WebViewFeature.isFeatureSupported(WebViewFeature.MULTI_PROFILE)) {
            ProfileStore.getInstance().getOrCreateProfile(PRIVATE_PROFILE)
            WebViewCompat.setProfile(wv, PRIVATE_PROFILE)
        }
        wv.settings.apply {
            javaScriptEnabled = true
            domStorageEnabled = true
            setSupportMultipleWindows(true)
            loadWithOverviewMode = true
            useWideViewPort = true
            builtInZoomControls = true
            displayZoomControls = false
            mixedContentMode = WebSettings.MIXED_CONTENT_NEVER_ALLOW
            if (tab.private) saveFormData()
        }
        applyUserAgent(wv, tab.desktopSite)
        wv.webViewClient = Client(tab)
        wv.webChromeClient = Chrome(tab)
        wv.setOnScrollChangeListener { _, _, y, _, oldY ->
            if (y - oldY > SCROLL_SLOP) barVisible = false
            else if (oldY - y > SCROLL_SLOP || y == 0) barVisible = true
        }
        wv.setFindListener { active, count, done -> if (done) findResult = (if (count == 0) 0 else active + 1) to count }
        wv.setDownloadListener { url, userAgent, disposition, mime, _ -> download(tab, url, userAgent, disposition, mime) }
        return wv
    }

    @Suppress("DEPRECATION")
    private fun WebSettings.saveFormData() {
        saveFormData = false
    }

    private fun applyUserAgent(wv: WebView, desktop: Boolean) {
        val mobile = WebSettings.getDefaultUserAgent(activity)
        wv.settings.userAgentString = if (desktop) {
            mobile.replace(Regex("\\(Linux; Android [^)]*\\)"), "(X11; Linux x86_64)").replace(" Mobile", "")
        } else null
    }

    private fun download(tab: Tab, url: String, userAgent: String, disposition: String?, mime: String?) {
        if (!URLUtil.isNetworkUrl(url)) {
            Toast.makeText(activity, "This file can't be downloaded", Toast.LENGTH_SHORT).show()
            return
        }
        val name = URLUtil.guessFileName(url, disposition, mime)
        val req = DownloadManager.Request(Uri.parse(url))
            .setMimeType(mime)
            .addRequestHeader("User-Agent", userAgent)
            .setTitle(name)
            .setNotificationVisibility(DownloadManager.Request.VISIBILITY_VISIBLE_NOTIFY_COMPLETED)
        if (!tab.private) CookieManager.getInstance().getCookie(url)?.let { req.addRequestHeader("Cookie", it) }
        // Android 10+ writes to Downloads without a permission; older versions use the app's own folder.
        if (Build.VERSION.SDK_INT >= 29) req.setDestinationInExternalPublicDir(Environment.DIRECTORY_DOWNLOADS, name)
        else req.setDestinationInExternalFilesDir(activity, Environment.DIRECTORY_DOWNLOADS, name)
        activity.getSystemService<DownloadManager>()?.enqueue(req)
        Toast.makeText(activity, "Downloading $name", Toast.LENGTH_SHORT).show()
    }

    private inner class Client(val tab: Tab) : WebViewClient() {
        // Called off the UI thread for every request: Bead decides here.
        override fun shouldInterceptRequest(view: WebView, req: WebResourceRequest): WebResourceResponse? {
            val url = req.url.toString()
            if (req.isForMainFrame) {
                core.setPage(tab.id.toULong(), url)
                return null
            }
            val kind = requestKind(url, false, req.requestHeaders["Accept"])
            if (!core.shouldBlock(tab.private, tab.id.toULong(), url, kind)) return null
            val count = core.blockedCount(tab.id.toULong()).toInt()
            activity.runOnUiThread { tab.blocked = count }
            return WebResourceResponse("text/plain", "utf-8", 403, "Blocked", emptyMap(), ByteArrayInputStream(ByteArray(0)))
        }

        override fun shouldOverrideUrlLoading(view: WebView, req: WebResourceRequest): Boolean {
            val uri = req.url
            if (uri.scheme in WEB_SCHEMES) return false
            // mailto:, tel:, intent:, market: ... go to the app that handles them.
            try {
                val intent = if (uri.scheme == "intent") {
                    Intent.parseUri(uri.toString(), Intent.URI_INTENT_SCHEME).apply {
                        addCategory(Intent.CATEGORY_BROWSABLE)
                        component = null
                        selector = null
                    }
                } else Intent(Intent.ACTION_VIEW, uri)
                try {
                    activity.startActivity(intent)
                } catch (_: Exception) {
                    intent.getStringExtra("browser_fallback_url")?.takeIf { URLUtil.isNetworkUrl(it) }?.let { view.loadUrl(it) }
                }
            } catch (_: Exception) {
            }
            return true
        }

        override fun onPageStarted(view: WebView, url: String, favicon: Bitmap?) {
            tab.url = url
            tab.blocked = 0
            core.setPage(tab.id.toULong(), url)
            barVisible = true
        }

        override fun onPageCommitVisible(view: WebView, url: String) {
            core.hidingCss(tab.private, url)?.let { css ->
                view.evaluateJavascript(
                    "(function(){var s=document.createElement('style');s.textContent=${JSONObject.quote(css)};" +
                        "(document.head||document.documentElement).appendChild(s);})()",
                    null,
                )
            }
        }

        override fun doUpdateVisitedHistory(view: WebView, url: String, isReload: Boolean) {
            tab.url = url
            tab.canGoBack = view.canGoBack()
            tab.canGoForward = view.canGoForward()
            if (!tab.private && !isReload) core.recordVisit(url, view.title.orEmpty())
            if (!tab.private) save()
        }

        override fun onPageFinished(view: WebView, url: String) {
            tab.canGoBack = view.canGoBack()
            tab.canGoForward = view.canGoForward()
        }
    }

    private inner class Chrome(val tab: Tab) : WebChromeClient() {
        override fun onProgressChanged(view: WebView, progress: Int) {
            tab.progress = progress
        }

        override fun onReceivedTitle(view: WebView, title: String) {
            tab.title = title
            val url = view.url ?: return
            if (!tab.private) core.setTitle(url, title)
        }

        // target=_blank and window.open, only from a tap: a new tab next to this one.
        override fun onCreateWindow(view: WebView, isDialog: Boolean, userGesture: Boolean, msg: Message): Boolean {
            if (!userGesture) return false
            val t = newTab(private = tab.private, parent = tab)
            (msg.obj as WebView.WebViewTransport).webView = webView(t)
            msg.sendToTarget()
            return true
        }

        override fun onCloseWindow(window: WebView) {
            tabs.find { it.webView === window }?.let { close(it) }
        }

        override fun onShowCustomView(view: View, callback: CustomViewCallback) {
            customView = view
            customViewDone = callback
        }

        override fun onHideCustomView() {
            customView = null
            customViewDone = null
        }

        override fun onShowFileChooser(view: WebView, callback: ValueCallback<Array<Uri>>, params: FileChooserParams): Boolean {
            fileCallback?.onReceiveValue(null)
            fileCallback = callback
            fileRequest = params
            return true
        }
    }

    companion object {
        /** The browser Servo reports to (the activity's; Servo itself lives as long as the process). */
        private var servoBrowser: Browser? = null
        private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
        private val spinPosted = java.util.concurrent.atomic.AtomicBoolean(false)

        /** Starts Servo's link to the app once per process (when the build has Servo). */
        fun initServo(core: uniffi.ferrix_android.Core) {
            if (!servoAvailable()) return
            servoInit(object : ServoHost {
                override fun wake() {
                    if (spinPosted.compareAndSet(false, true)) mainHandler.post { spinPosted.set(false); servoSpin() }
                }
                override fun changed(tab: ULong, state: ServoState) {
                    mainHandler.post { servoBrowser?.servoChanged(tab.toLong(), state) }
                }
                override fun keyboard(tab: ULong, kind: String) {
                    mainHandler.post { servoBrowser?.tabs?.find { it.id == tab.toLong() }?.servoView?.keyboard(kind) }
                }
            }, core)
        }

        /** WebViews kept alive; other tabs keep only their saved state. */
        const val MAX_LIVE = 4
        const val PRIVATE_PROFILE = "private"
        private const val SCROLL_SLOP = 12
        private val WEB_SCHEMES = setOf("http", "https", "about", "data", "blob", "javascript")
    }
}
