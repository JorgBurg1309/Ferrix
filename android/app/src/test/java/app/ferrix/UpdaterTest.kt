// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class UpdaterTest {
    private val base = "https://github.com/JorgBurg1309/Ferrix/releases/download/v0.9.10/"
    private fun files(apk: String, from: String = base) = listOf("Ferrix-Setup-0.9.10.exe", apk, "SHA256SUMS.txt").associateWith { from + it }

    @Test
    fun onlyANewerAppFromOurReleases() {
        assertEquals("0.9.10", newerApp(files("Ferrix-0.9.10.apk"), "0.9.9")?.version)
        assertEquals("1.0.0", newerApp(files("Ferrix-1.0.0.apk"), "0.9.9")?.version)
        // A release that is new for Windows only.
        assertNull(newerApp(files("Ferrix-0.9.0.apk"), "0.9.0"))
        assertNull(newerApp(files("Ferrix-0.9.0.apk"), "0.9.1"))
        assertNull(newerApp(files("Ferrix-9.0.0.apk", "https://evil.test/"), "0.9.0"))
        assertNull(newerApp(files("Ferrix-9.0.0.apk") - "SHA256SUMS.txt", "0.9.0"))
        assertNull(newerApp(mapOf("Ferrix-Setup-9.0.0.exe" to base), "0.9.0"))
    }

    @Test
    fun findsTheChecksum() {
        val sums = "AB12  Ferrix-Setup-0.9.10.exe\r\ncd34 *Ferrix-0.9.10.apk\n"
        assertEquals("ab12", checksum(sums, "Ferrix-Setup-0.9.10.exe"))
        assertEquals("cd34", checksum(sums, "Ferrix-0.9.10.apk"))
        assertNull(checksum(sums, "Ferrix-0.9.11.apk"))
    }
}
