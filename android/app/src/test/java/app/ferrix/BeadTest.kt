// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import org.junit.Assert.assertEquals
import org.junit.Test

class BeadTest {
    @Test
    fun requestKinds() {
        assertEquals("document", requestKind("https://a.test/", true, "text/html"))
        assertEquals("subdocument", requestKind("https://ads.test/frame", false, "text/html,*/*"))
        assertEquals("script", requestKind("https://a.test/x/ads.js?v=1", false, "*/*"))
        assertEquals("stylesheet", requestKind("https://a.test/s.CSS", false, null))
        assertEquals("image", requestKind("https://a.test/pixel", false, "image/avif,image/webp"))
        assertEquals("font", requestKind("https://a.test/f.woff2#x", false, null))
        assertEquals("other", requestKind("https://a.test/api", false, "application/json"))
        // A dot in the host is no extension.
        assertEquals("other", requestKind("https://cdn.js/", false, null))
    }

    @Test
    fun keepsTheMostRecent() {
        val used = listOf(1L to 10L, 2L to 30L, 3L to 20L, 4L to 5L)
        assertEquals(listOf(3L, 1L, 4L), leastRecent(used, 1) { it.second }.map { it.first })
        assertEquals(emptyList<Pair<Long, Long>>(), leastRecent(used, 4) { it.second })
    }
}
