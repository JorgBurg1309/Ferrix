// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.Manifest
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Computer
import androidx.compose.material.icons.outlined.Smartphone
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.Role
import androidx.compose.foundation.selection.toggleable
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.journeyapps.barcodescanner.ScanContract
import com.journeyapps.barcodescanner.ScanOptions
import uniffi.ferrix_android.SyncTypes

/** Settings > Devices: pair with the PC (scan its code, or paste it), the paired devices, what syncs. */
@Composable
fun DevicesSection(b: Browser) {
    val sync = b.app.sync
    val colors = MaterialTheme.colorScheme
    var pasting by remember { mutableStateOf(false) }
    var removing by remember { mutableStateOf<String?>(null) }
    var addressing by remember { mutableStateOf<Pair<String, String>?>(null) }
    val scan = rememberLauncherForActivityResult(ScanContract()) { r -> r.contents?.let { sync.pair(it) } }
    // Pairing and sync need the home network: ask first, then go on with what was tapped.
    var thenDo by remember { mutableStateOf<(() -> Unit)?>(null) }
    val allow = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        sync.refresh()
        if (granted) thenDo?.invoke()
        thenDo = null
    }
    fun withNetwork(then: () -> Unit) {
        if (sync.localNetwork) then() else { thenDo = then; allow.launch(LOCAL_NETWORK) }
    }
    val clear = ListItemDefaults.colors(containerColor = Color.Transparent)

    for (d in sync.devices) {
        ListItem(
            colors = clear,
            leadingContent = { Icon(if (d.kind == "windows") Icons.Outlined.Computer else Icons.Outlined.Smartphone, null, tint = colors.onSurfaceVariant) },
            headlineContent = { Text(d.name) },
            supportingContent = { Text(d.status, color = if (d.error.isEmpty()) colors.onSurfaceVariant else colors.error) },
            trailingContent = {
                Row {
                    TextButton(onClick = { addressing = d.id to d.address }) { Text("Address") }
                    TextButton(onClick = { removing = d.id }) { Text("Remove") }
                }
            },
            modifier = Modifier.testTag("syncDevice"),
        )
    }
    if (!sync.localNetwork && sync.devices.isNotEmpty()) {
        ListItem(
            colors = clear,
            headlineContent = { Text("Allow access to your network") },
            supportingContent = { Text("Ferrix needs it to reach your PC. Until then, nothing syncs.") },
            trailingContent = { TextButton(onClick = { withNetwork {} }, Modifier.testTag("syncAllowNetwork")) { Text("Allow") } },
        )
    }
    ListItem(
        colors = clear,
        headlineContent = { Text(if (sync.devices.isEmpty()) "Sync with your PC" else "Pair another PC") },
        supportingContent = {
            Text(
                "Bookmarks, history, open tabs and your search and Bead settings go straight between your " +
                    "phone and PC over your own network, encrypted end to end. No account, no cloud. Private tabs are never synced.",
            )
        },
    )
    Row(Modifier.padding(horizontal = 16.dp), horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Button(
            onClick = {
                withNetwork {
                    scan.launch(
                        ScanOptions().setDesiredBarcodeFormats(ScanOptions.QR_CODE).setPrompt("Scan the code in Ferrix on your PC: Settings, Devices, Pair a phone")
                            .setBeepEnabled(false).setOrientationLocked(false).setCaptureActivity(QrScanActivity::class.java),
                    )
                }
            },
            modifier = Modifier.testTag("syncScan"),
        ) { Text("Scan the code") }
        TextButton(onClick = { withNetwork { pasting = true } }, Modifier.testTag("syncPaste")) { Text("Paste the code") }
    }
    if (sync.pairingError.isNotEmpty()) {
        Text("Pairing didn't work: ${sync.pairingError}", Modifier.padding(16.dp), color = colors.error, style = MaterialTheme.typography.bodySmall)
    }
    if (sync.devices.isNotEmpty()) {
        var types by remember { mutableStateOf(b.core.syncTypes()) }
        fun set(t: SyncTypes) {
            types = t
            b.core.syncSetTypes(t)
        }
        Text("What this phone syncs (a kind syncs only when both devices have it on)", Modifier.padding(start = 16.dp, end = 16.dp, top = 16.dp), color = colors.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
        TypeRow("Bookmarks", types.bookmarks) { set(types.copy(bookmarks = it)) }
        TypeRow("History", types.history) { set(types.copy(history = it)) }
        TypeRow("Open tabs", types.tabs) { set(types.copy(tabs = it)) }
        TypeRow("Search engine and Bead settings", types.settings) { set(types.copy(settings = it)) }
    }

    if (pasting) {
        var text by remember { mutableStateOf("") }
        AlertDialog(
            onDismissRequest = { pasting = false },
            title = { Text("Paste the pairing code") },
            text = { OutlinedTextField(text, { text = it }, Modifier.testTag("syncCode"), label = { Text("ferrix-pair:…") }, singleLine = true) },
            confirmButton = { TextButton(onClick = { sync.pair(text); pasting = false }, Modifier.testTag("syncCodeGo")) { Text("Pair") } },
            dismissButton = { TextButton(onClick = { pasting = false }) { Text("Cancel") } },
        )
    }
    addressing?.let { (id, current) ->
        var text by remember { mutableStateOf(current) }
        AlertDialog(
            onDismissRequest = { addressing = null },
            title = { Text("Address of this device") },
            text = {
                Column {
                    Text("Found by itself on your network. Set it here for a VPN like Tailscale, or a network that hides devices from each other.", style = MaterialTheme.typography.bodySmall)
                    OutlinedTextField(text, { text = it }, Modifier.padding(top = 12.dp), label = { Text("IP address or host, port optional") }, singleLine = true)
                }
            },
            confirmButton = { TextButton(onClick = { b.core.syncSetAddress(id, text); addressing = null }) { Text("Save") } },
            dismissButton = { TextButton(onClick = { addressing = null }) { Text("Cancel") } },
        )
    }
    removing?.let { id ->
        AlertDialog(
            onDismissRequest = { removing = null },
            title = { Text("Remove this device?") },
            text = { Text("It can no longer sync with this phone until you pair it again.") },
            confirmButton = { TextButton(onClick = { b.core.syncRemove(id); removing = null }) { Text("Remove") } },
            dismissButton = { TextButton(onClick = { removing = null }) { Text("Cancel") } },
        )
    }
}

@Composable
private fun TypeRow(label: String, on: Boolean, set: (Boolean) -> Unit) {
    ListItem(
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(label) },
        trailingContent = { Switch(on, onCheckedChange = null) },
        modifier = Modifier.toggleable(on, role = Role.Switch, onValueChange = set),
    )
}

/** "Does your PC show 123 456?", over whatever screen is open while a pairing waits. */
@Composable
fun PairingDialog(b: Browser) {
    val sync = b.app.sync
    val (code, peer) = sync.pairing ?: return
    val notifications = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}
    AlertDialog(
        onDismissRequest = {},
        title = { Text("Pair with $peer?") },
        text = {
            Column {
                Text("Does your PC show this code?")
                Text("${code.take(3)} ${code.drop(3)}", Modifier.padding(top = 12.dp).testTag("syncPairCode"), fontSize = 28.sp, fontWeight = FontWeight.SemiBold)
                Text("Pair only if both show the same six digits.", Modifier.padding(top = 12.dp), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    sync.confirm(true)
                    // Tabs sent from the PC arrive as notifications.
                    if (Build.VERSION.SDK_INT >= 33) notifications.launch(Manifest.permission.POST_NOTIFICATIONS)
                },
                modifier = Modifier.testTag("syncPairYes"),
            ) { Text("Yes, pair") }
        },
        dismissButton = { TextButton(onClick = { sync.confirm(false) }) { Text("No") } },
    )
}

/** The PC segment of the tab screen: each paired device's open tabs; tap one to open it here. */
@Composable
fun RemoteTabs(b: Browser) {
    val colors = MaterialTheme.colorScheme
    LazyColumn(Modifier.fillMaxWidth().testTag("remoteTabs")) {
        for (d in b.app.sync.remoteTabs) {
            item(key = "dev:${d.id}") {
                Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 4.dp)) {
                    Icon(if (d.kind == "windows") Icons.Outlined.Computer else Icons.Outlined.Smartphone, null, tint = colors.onSurfaceVariant)
                    Text(d.name, Modifier.padding(start = 10.dp), fontWeight = FontWeight.SemiBold)
                }
            }
            if (d.tabs.isEmpty()) {
                item(key = "none:${d.id}") { Text("No open tabs", Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = colors.onSurfaceVariant) }
            }
            items(d.tabs, key = { "t:${d.id}:${it.url}" }) { t ->
                ListItem(
                    colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                    leadingContent = { LetterIcon(t.title, t.url, 32) },
                    headlineContent = { Text(t.title.ifBlank { t.url }, maxLines = 1, overflow = TextOverflow.Ellipsis) },
                    supportingContent = { Text(displayHost(t.url), maxLines = 1, color = colors.onSurfaceVariant) },
                    modifier = Modifier.height(64.dp).clickable { b.newTab(t.url) }.testTag("remoteTab"),
                )
            }
        }
    }
}
