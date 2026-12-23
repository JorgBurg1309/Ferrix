// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.content.ContextCompat
import androidx.core.content.IntentCompat
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import kotlin.concurrent.thread

private const val LATEST = "https://api.github.com/repos/JorgBurg1309/Ferrix/releases/latest"

/** Where a release's files must be: nothing else is downloaded. */
private const val FILES = "https://github.com/JorgBurg1309/Ferrix/releases/download/"
private const val INSTALL_RESULT = "app.ferrix.INSTALL_RESULT"

/** A newer app in the newest release. */
data class Update(val version: String, val file: String, val url: String, val sums: String)

private fun number(v: String): List<Int>? = v.split('.').map { it.toIntOrNull() ?: return null }.takeIf { it.size == 3 }

/** The app among a release's files (name to address) if it is newer than `own`. The release itself
 *  may be newer for Windows only: the version is in the app's file name. */
fun newerApp(files: Map<String, String>, own: String): Update? {
    val name = files.keys.firstOrNull { Regex("""Ferrix-\d+\.\d+\.\d+\.apk""").matches(it) } ?: return null
    val version = name.removePrefix("Ferrix-").removeSuffix(".apk")
    val (new, now) = (number(version) ?: return null) to (number(own) ?: return null)
    if ((0..2).firstOrNull { new[it] != now[it] }?.let { new[it] > now[it] } != true) return null
    val (url, sums) = (files[name] ?: return null) to (files["SHA256SUMS.txt"] ?: return null)
    return Update(version, name, url, sums).takeIf { url.startsWith(FILES) && sums.startsWith(FILES) }
}

/** The checksum of `file` in a `sha256sum` listing. */
fun checksum(sums: String, file: String) =
    sums.lines().map { it.trim().split(Regex("""\s+\*?""")) }.firstOrNull { it.size == 2 && it[1] == file }?.get(0)?.lowercase()

/** Settings > About > Updates. Only when the user asks: Ferrix never looks by itself. Android asks
 *  before it installs, and only accepts an app signed with Ferrix's own key. */
class Updater(private val app: Context) {
    var text by mutableStateOf("Ferrix only looks for a new version when you ask it to")
        private set
    var found by mutableStateOf<Update?>(null)
        private set
    var busy by mutableStateOf(false)
        private set

    private fun work(doing: String, block: () -> Unit) {
        if (busy) return
        busy = true
        text = doing
        thread {
            runCatching(block).onFailure { text = "That didn't work: ${it.message ?: it.javaClass.simpleName}" }
            busy = false
        }
    }

    fun check(own: String = app.packageManager.getPackageInfo(app.packageName, 0).versionName.orEmpty()) = work("Checking…") {
        val assets = JSONObject(open(LATEST).use { it.readBytes().decodeToString() }).getJSONArray("assets")
        val files = (0 until assets.length()).map { assets.getJSONObject(it) }.associate { it.getString("name") to it.getString("browser_download_url") }
        found = newerApp(files, own)
        text = found?.let { "Ferrix ${it.version} is ready to download" } ?: "You have the newest version"
    }

    fun install() {
        val update = found ?: return
        work("Downloading Ferrix ${update.version}…") { start(download(update)) }
    }

    /** The update's app, checked against the release's checksum. */
    fun download(update: Update): File {
        val want = open(update.sums).use { checksum(it.readBytes().decodeToString(), update.file) } ?: throw IOException("the release has no checksum")
        val file = File(app.cacheDir, "update.apk")
        val sha = MessageDigest.getInstance("SHA-256")
        open(update.url).use { from ->
            file.outputStream().use { to ->
                val buffer = ByteArray(1 shl 16)
                while (true) {
                    val n = from.read(buffer)
                    if (n < 0) break
                    sha.update(buffer, 0, n)
                    to.write(buffer, 0, n)
                }
            }
        }
        if (sha.digest().joinToString("") { "%02x".format(it) } != want) {
            file.delete()
            throw IOException("the download is damaged")
        }
        return file
    }

    /** Hand the app to Android, which asks the user. */
    fun start(file: File) {
        val receiver = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
                    PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                        text = "Android asks you to confirm"
                        IntentCompat.getParcelableExtra(intent, Intent.EXTRA_INTENT, Intent::class.java)
                            ?.let { context.startActivity(it.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)) }
                        return
                    }
                    PackageInstaller.STATUS_FAILURE_ABORTED -> text = "The update was not installed"
                    // (After a success this process is gone.)
                    else -> text = "Android could not install the update: ${intent.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}"
                }
                context.unregisterReceiver(this)
            }
        }
        ContextCompat.registerReceiver(app, receiver, IntentFilter(INSTALL_RESULT), ContextCompat.RECEIVER_NOT_EXPORTED)
        val installer = app.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply { setAppPackageName(app.packageName) }
        installer.openSession(installer.createSession(params)).use { session ->
            session.openWrite("ferrix", 0, file.length()).use { out ->
                file.inputStream().use { it.copyTo(out) }
                session.fsync(out)
            }
            file.delete()
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (android.os.Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
            session.commit(PendingIntent.getBroadcast(app, 0, Intent(INSTALL_RESULT).setPackage(app.packageName), flags).intentSender)
        }
    }

    private fun open(url: String) = (URL(url).openConnection() as HttpURLConnection).run {
        connectTimeout = 15_000
        readTimeout = 30_000
        setRequestProperty("User-Agent", "Ferrix")
        if (responseCode != 200) throw IOException("the server answered $responseCode")
        inputStream
    }
}
