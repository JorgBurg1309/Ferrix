// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.view.ViewGroup
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.updateLayoutParams
import com.journeyapps.barcodescanner.CaptureActivity
import com.journeyapps.barcodescanner.DecoratedBarcodeView

/** Scans the PC's pairing QR code: upright like the rest of the app, in a square frame without
 *  the barcode laser line (the library's own screen is landscape-only and made for barcodes). */
class QrScanActivity : CaptureActivity() {
    override fun initializeContent(): DecoratedBarcodeView {
        setContentView(R.layout.qr_scan)
        val view = findViewById<DecoratedBarcodeView>(R.id.zxing_barcode_scanner)
        view.viewFinder.setLaserVisibility(false)
        view.statusView.textAlignment = android.view.View.TEXT_ALIGNMENT_CENTER
        // The screen is drawn edge to edge: keep the instructions above the navigation bar.
        ViewCompat.setOnApplyWindowInsetsListener(view.statusView) { v, insets ->
            val bars = insets.getInsets(WindowInsetsCompat.Type.systemBars())
            val dp = resources.displayMetrics.density
            v.updateLayoutParams<ViewGroup.MarginLayoutParams> {
                bottomMargin = bars.bottom + (32 * dp).toInt()
                leftMargin = (24 * dp).toInt()
                rightMargin = (24 * dp).toInt()
            }
            insets
        }
        return view
    }
}
