// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import androidx.core.content.getSystemService

/** Finds paired PCs on the network (mDNS, `_ferrix-sync._tcp`, as the PC announces itself) and
 *  updates their addresses; announces this phone while Ferrix runs, so the PC can reach it. */
class Discovery(private val app: FerrixApp) {
    private val nsd = app.getSystemService<NsdManager>()
    private var browsing: NsdManager.DiscoveryListener? = null
    private var announced: NsdManager.RegistrationListener? = null
    /** NsdManager resolves one service at a time: the rest wait here. */
    private val queue = ArrayDeque<NsdServiceInfo>()
    private var resolving = false

    fun start() {
        val nsd = nsd ?: return
        if (browsing != null || app.sync.devices.isEmpty() || !app.sync.localNetwork) return
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(info: NsdServiceInfo) = resolve(info)
            override fun onServiceLost(info: NsdServiceInfo) {}
            override fun onDiscoveryStarted(type: String) {}
            override fun onDiscoveryStopped(type: String) {}
            override fun onStartDiscoveryFailed(type: String, code: Int) { browsing = null }
            override fun onStopDiscoveryFailed(type: String, code: Int) {}
        }
        browsing = listener
        runCatching { nsd.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, listener) }.onFailure { browsing = null }
        announce(nsd)
    }

    fun stop() {
        val nsd = nsd ?: return
        browsing?.let { runCatching { nsd.stopServiceDiscovery(it) } }
        announced?.let { runCatching { nsd.unregisterService(it) } }
        browsing = null
        announced = null
    }

    private fun announce(nsd: NsdManager) {
        val id = app.core.syncId()
        if (id.isEmpty()) return
        val info = NsdServiceInfo().apply {
            serviceName = "ferrix-${id.take(12)}"
            serviceType = TYPE
            port = PORT
            setAttribute("id", id)
        }
        val listener = object : NsdManager.RegistrationListener {
            override fun onServiceRegistered(info: NsdServiceInfo) {}
            override fun onRegistrationFailed(info: NsdServiceInfo, code: Int) { announced = null }
            override fun onServiceUnregistered(info: NsdServiceInfo) {}
            override fun onUnregistrationFailed(info: NsdServiceInfo, code: Int) {}
        }
        announced = listener
        runCatching { nsd.registerService(info, NsdManager.PROTOCOL_DNS_SD, listener) }.onFailure { announced = null }
    }

    @Synchronized
    private fun resolve(info: NsdServiceInfo) {
        queue.addLast(info)
        next()
    }

    @Synchronized
    private fun next() {
        val nsd = nsd ?: return
        if (resolving) return
        val info = queue.removeFirstOrNull() ?: return
        resolving = true
        @Suppress("DEPRECATION") // The replacement (registerServiceInfoCallback) needs Android 14.
        nsd.resolveService(info, object : NsdManager.ResolveListener {
            override fun onServiceResolved(found: NsdServiceInfo) {
                val id = found.attributes["id"]?.decodeToString()
                @Suppress("DEPRECATION")
                val host = found.host?.hostAddress
                if (id != null && host != null && app.sync.devices.any { it.id == id }) {
                    app.core.syncSetAddress(id, if (':' in host) "[$host]:${found.port}" else "$host:${found.port}")
                }
                done()
            }
            override fun onResolveFailed(info: NsdServiceInfo, code: Int) = done()
        })
    }

    @Synchronized
    private fun done() {
        resolving = false
        next()
    }

    companion object {
        const val TYPE = "_ferrix-sync._tcp"
        const val PORT = 47600
    }
}
