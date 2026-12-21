// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RectF
import android.util.AttributeSet
import com.journeyapps.barcodescanner.ViewfinderView

/** The scanner's frame, marked as a QR code: white corner brackets, and the three position
 *  squares a QR code has in its corners, faint, so it is clear what to fit in the square. */
class QrViewfinderView(context: Context, attrs: AttributeSet) : ViewfinderView(context, attrs) {
    private val dp = resources.displayMetrics.density
    private val line = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = 0xFFFFFFFF.toInt()
        style = Paint.Style.STROKE
        strokeWidth = 4 * dp
        strokeCap = Paint.Cap.ROUND
    }
    private val hint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = 0x66FFFFFF }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        val f = framingRect ?: return
        // Corner brackets.
        val l = 28 * dp
        val (x0, y0, x1, y1) = listOf(f.left.toFloat(), f.top.toFloat(), f.right.toFloat(), f.bottom.toFloat())
        for ((x, sx) in listOf(x0 to 1f, x1 to -1f)) {
            for ((y, sy) in listOf(y0 to 1f, y1 to -1f)) {
                canvas.drawLine(x, y, x + sx * l, y, line)
                canvas.drawLine(x, y, x, y + sy * l, line)
            }
        }
        // Position squares (top left, top right, bottom left): a ring with a dot, as in a QR code.
        val size = f.width() * 0.2f
        val pad = f.width() * 0.08f
        val ring = 0.14f * size
        for ((x, y) in listOf(x0 + pad to y0 + pad, x1 - pad - size to y0 + pad, x0 + pad to y1 - pad - size)) {
            hint.style = Paint.Style.STROKE
            hint.strokeWidth = ring
            canvas.drawRect(RectF(x + ring / 2, y + ring / 2, x + size - ring / 2, y + size - ring / 2), hint)
            hint.style = Paint.Style.FILL
            val inset = size * 0.3f
            canvas.drawRect(RectF(x + inset, y + inset, x + size - inset, y + size - inset), hint)
        }
    }
}
