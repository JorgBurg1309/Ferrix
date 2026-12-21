// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

/**
 * The adblock request type of a WebView request. WebView does not say what a request is for,
 * so it is read from the file extension and the Accept header.
 */
fun requestKind(url: String, mainFrame: Boolean, accept: String?): String {
    if (mainFrame) return "document"
    val path = url.substringBefore('#').substringBefore('?').lowercase()
    val ext = path.substringAfterLast('/').substringAfterLast('.', "")
    val acc = accept.orEmpty()
    return when {
        acc.startsWith("text/html") -> "subdocument"
        ext == "js" || ext == "mjs" -> "script"
        ext == "css" || acc.startsWith("text/css") -> "stylesheet"
        ext in IMAGE || acc.startsWith("image/") -> "image"
        ext in FONT -> "font"
        ext in MEDIA -> "media"
        else -> "other"
    }
}

private val IMAGE = setOf("png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "ico", "bmp")
private val FONT = setOf("woff", "woff2", "ttf", "otf", "eot")
private val MEDIA = setOf("mp4", "webm", "mp3", "m4a", "ogg", "m3u8", "mpd")

/** The items past the `keep` most recent: tabs whose WebView is let go to save memory. */
fun <T> leastRecent(items: List<T>, keep: Int, recency: (T) -> Long): List<T> =
    items.sortedByDescending(recency).drop(keep)
