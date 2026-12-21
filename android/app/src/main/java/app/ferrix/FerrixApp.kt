// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.app.Application
import android.content.Context
import android.os.Looper
import android.webkit.WebView
import androidx.compose.runtime.mutableStateOf
import androidx.core.content.edit
import uniffi.ferrix_android.Core
import java.io.File

class FerrixApp : Application() {
    lateinit var core: Core
    lateinit var prefs: Prefs
    lateinit var sync: Sync

    override fun onCreate() {
        super.onCreate()
        prefs = Prefs(this)
        // Bead's filter lists compile on a background thread at the first start, then load from a cache.
        core = Core(File(filesDir, "profile").path, prefs.bead, prefs.beadAllowed.toList())
        Browser.initServo(core)
        sync = Sync(this)
        sync.start()
        // Search engine and Bead settings go to the other devices when they change here.
        prefs.onSyncedChange = { core.syncSetSettings(prefs.engine, prefs.bead, prefs.beadAllowed.toList()) }
        prefs.onSyncedChange?.invoke()
        // Pre-warm: load the WebView engine once the first frame is up, so the first page opens fast.
        Looper.myQueue().addIdleHandler {
            WebView(this).destroy()
            false
        }
    }
}

/** The app's switches (SharedPreferences), as Compose state so screens follow changes. */
class Prefs(context: Context) {
    private val p = context.getSharedPreferences("settings", Context.MODE_PRIVATE)
    private val engineState = mutableStateOf(p.getString("engine", "duckduckgo")!!)
    private val beadState = mutableStateOf(p.getBoolean("bead", true))
    private val allowedState = mutableStateOf(p.getStringSet("beadAllowed", emptySet())!!.toSet())
    private val themeState = mutableStateOf(p.getString("theme", "system")!!)
    private val barTopState = mutableStateOf(p.getBoolean("barTop", false))
    private val groupColorsState = mutableStateOf(
        p.getStringSet("groupColors", emptySet())!!.mapNotNull { e ->
            e.substringAfterLast('=').toIntOrNull()?.let { e.substringBeforeLast('=') to it }
        }.toMap(),
    )

    /** Called when a setting other devices share changes here (not when it came from them). */
    var onSyncedChange: (() -> Unit)? = null

    var engine: String
        get() = engineState.value
        set(v) { engineState.value = v; p.edit { putString("engine", v) }; onSyncedChange?.invoke() }
    var bead: Boolean
        get() = beadState.value
        set(v) { beadState.value = v; p.edit { putBoolean("bead", v) }; onSyncedChange?.invoke() }
    /** Sites where Bead is off. */
    var beadAllowed: Set<String>
        get() = allowedState.value
        set(v) { allowedState.value = v; p.edit { putStringSet("beadAllowed", v) }; onSyncedChange?.invoke() }

    /** Settings from another device (without sending them back). */
    fun applySynced(engine: String, bead: Boolean, beadAllowed: Set<String>) {
        engineState.value = engine
        beadState.value = bead
        allowedState.value = beadAllowed
        p.edit { putString("engine", engine); putBoolean("bead", bead); putStringSet("beadAllowed", beadAllowed) }
    }
    /** system, light or dark. */
    var theme: String
        get() = themeState.value
        set(v) { themeState.value = v; p.edit { putString("theme", v) } }
    /** The address bar above the page instead of at the bottom. */
    var barTop: Boolean
        get() = barTopState.value
        set(v) { barTopState.value = v; p.edit { putBoolean("barTop", v) } }
    /** Tab group colours (group name to an index into the group palette). */
    var groupColors: Map<String, Int>
        get() = groupColorsState.value
        set(v) { groupColorsState.value = v; p.edit { putStringSet("groupColors", v.map { (k, c) -> "$k=$c" }.toSet()) } }
}
