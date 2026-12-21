// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.Base64
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import androidx.core.content.edit
import androidx.work.Constraints
import androidx.work.ExistingPeriodicWorkPolicy
import androidx.work.NetworkType
import androidx.work.PeriodicWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.Worker
import androidx.work.WorkerParameters
import uniffi.ferrix_android.SyncDevice
import uniffi.ferrix_android.SyncDeviceTabs
import uniffi.ferrix_android.SyncEvents
import uniffi.ferrix_android.SyncTab
import uniffi.ferrix_android.newSyncKey
import java.security.KeyStore
import java.util.concurrent.TimeUnit
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/** Device sync on Android: the shared hub (in the Rust core) and what the screens show of it. */
class Sync(private val app: FerrixApp) : SyncEvents {
    private val main = Handler(Looper.getMainLooper())
    /** mDNS: paired PCs' addresses, and this phone for the PC (while Ferrix runs). */
    val discovery = Discovery(app)

    var devices by mutableStateOf(emptyList<SyncDevice>())
        private set
    var remoteTabs by mutableStateOf(emptyList<SyncDeviceTabs>())
        private set
    /** A pairing waiting for the user: the code and the PC's name. */
    var pairing by mutableStateOf<Pair<String, String>?>(null)
        private set
    var pairingError by mutableStateOf("")
        private set
    /** Counts changes that came from other devices (screens that list bookmarks or history follow it). */
    var changes by mutableIntStateOf(0)
        private set
    /** Android 17 keeps apps off the home network without this permission, and searching for the
     *  PC without it makes the system ask at random moments (even with Ferrix closed). */
    var localNetwork by mutableStateOf(false)
        private set

    /** The first paired PC (for "Send to PC"), if any. */
    val pc get() = devices.firstOrNull { it.kind == "windows" }

    fun start() {
        app.core.syncStart(deviceKey(app), deviceName(app), this)
        refresh()
        if (devices.isNotEmpty()) schedule(app)
    }

    fun refresh() {
        localNetwork = Build.VERSION.SDK_INT < 37 || app.checkSelfPermission(LOCAL_NETWORK) == PackageManager.PERMISSION_GRANTED
        devices = app.core.syncDevices()
        if (devices.isNotEmpty()) discovery.start() else discovery.stop()
        remoteTabs = app.core.syncRemoteTabs()
        pairingError = app.core.syncPairingError()
    }

    /** Pairs with the PC in a scanned or pasted QR text. */
    fun pair(text: String) {
        pairingError = app.core.syncPair(text)
    }

    fun confirm(accept: Boolean) {
        pairing = null
        app.core.syncConfirm(accept)
        if (accept) schedule(app)
    }

    // ---- SyncEvents (worker threads) ----

    override fun changed(doc: String) {
        main.post { changes++ }
    }

    override fun settings(engine: String, bead: Boolean, beadAllowed: List<String>) {
        main.post {
            val prefs = app.prefs
            prefs.applySynced(engine, bead, beadAllowed.toSet())
            app.core.setBead(false, bead)
            for (site in beadAllowed) app.core.allowSite(false, site, true)
        }
    }

    override fun tabReceived(from: String, url: String, title: String) {
        main.post { notifyTab(app, from, url, title) }
    }

    override fun status() {
        main.post { refresh() }
    }

    override fun pairing(code: String, peer: String) {
        main.post { pairing = code to peer }
    }

    companion object {
        private const val KEY_ALIAS = "ferrix-sync"
        private const val CHANNEL = "tabs"
        private const val WORK = "ferrix-sync"

        /** This device's sync key: made once, stored encrypted with a key that never leaves the
         *  Android Keystore. */
        fun deviceKey(context: Context): ByteArray {
            val prefs = context.getSharedPreferences("sync", Context.MODE_PRIVATE)
            val ks = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
            val aes = (ks.getKey(KEY_ALIAS, null) as? SecretKey) ?: KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").run {
                init(
                    KeyGenParameterSpec.Builder(KEY_ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
                        .setBlockModes(KeyProperties.BLOCK_MODE_GCM)
                        .setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE)
                        .build(),
                )
                generateKey()
            }
            prefs.getString("key", null)?.let { stored ->
                runCatching {
                    val bytes = Base64.decode(stored, Base64.NO_WRAP)
                    val cipher = Cipher.getInstance("AES/GCM/NoPadding")
                    cipher.init(Cipher.DECRYPT_MODE, aes, GCMParameterSpec(128, bytes, 0, 12))
                    return cipher.doFinal(bytes, 12, bytes.size - 12)
                }
            }
            val key = newSyncKey()
            val cipher = Cipher.getInstance("AES/GCM/NoPadding")
            cipher.init(Cipher.ENCRYPT_MODE, aes)
            val sealed = cipher.iv + cipher.doFinal(key)
            prefs.edit { putString("key", Base64.encodeToString(sealed, Base64.NO_WRAP)) }
            return key
        }

        fun deviceName(context: Context): String =
            Settings.Global.getString(context.contentResolver, Settings.Global.DEVICE_NAME)?.takeIf { it.isNotBlank() }
                ?: "${Build.MANUFACTURER.replaceFirstChar { it.uppercase() }} ${Build.MODEL}"

        /** Syncs every 15 minutes or so when on Wi-Fi (or another unmetered network), app open or not. */
        fun schedule(context: Context) {
            val request = PeriodicWorkRequestBuilder<SyncWorker>(15, TimeUnit.MINUTES)
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.UNMETERED).build())
                .build()
            WorkManager.getInstance(context).enqueueUniquePeriodicWork(WORK, ExistingPeriodicWorkPolicy.KEEP, request)
        }

        /** A tab sent from another device: a notification that opens it in Ferrix. */
        fun notifyTab(context: Context, from: String, url: String, title: String) {
            val nm = NotificationManagerCompat.from(context)
            if (Build.VERSION.SDK_INT >= 26) {
                context.getSystemService(NotificationManager::class.java)?.createNotificationChannel(
                    NotificationChannel(CHANNEL, "Tabs from your devices", NotificationManager.IMPORTANCE_DEFAULT),
                )
            }
            val open = Intent(Intent.ACTION_VIEW, Uri.parse(url)).setPackage(context.packageName).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            val pending = PendingIntent.getActivity(context, url.hashCode(), open, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val n = NotificationCompat.Builder(context, CHANNEL)
                .setSmallIcon(R.drawable.ic_launcher_monochrome)
                .setContentTitle(title.ifBlank { Uri.parse(url).host ?: url })
                .setContentText("From $from")
                .setContentIntent(pending)
                .setAutoCancel(true)
                .build()
            if (nm.areNotificationsEnabled()) {
                runCatching { nm.notify(url.hashCode(), n) }
            }
        }
    }
}

/** The permission for the home network (`Manifest.permission.ACCESS_LOCAL_NETWORK`, Android 17). */
const val LOCAL_NETWORK = "android.permission.ACCESS_LOCAL_NETWORK"

/** WorkManager's periodic sync: runs the sessions and returns when they are done. */
class SyncWorker(context: Context, params: WorkerParameters) : Worker(context, params) {
    override fun doWork(): Result {
        val app = applicationContext as FerrixApp
        app.core.syncWait()
        return Result.success()
    }
}

/** The open tabs other devices see: normal tabs with a web page, never private ones. */
fun Browser.syncTabs(): List<SyncTab> =
    tabs.filter { !it.private && !it.isNewTab && (it.url.startsWith("http://") || it.url.startsWith("https://")) }
        .map { SyncTab(it.url, it.title, "", it.lastUsed) }
