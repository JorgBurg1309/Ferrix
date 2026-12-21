// SPDX-License-Identifier: GPL-3.0-or-later
package app.ferrix

import android.annotation.SuppressLint
import android.content.Context
import android.view.KeyEvent
import android.view.MotionEvent
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.view.inputmethod.BaseInputConnection
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import android.view.inputmethod.InputMethodManager
import androidx.core.content.getSystemService
import uniffi.ferrix_android.servoClose
import uniffi.ferrix_android.servoKey
import uniffi.ferrix_android.servoOpen
import uniffi.ferrix_android.servoResize
import uniffi.ferrix_android.servoText
import uniffi.ferrix_android.servoTouch

/** A tab drawn by Servo: Servo renders into this view's surface; touches and typing go to it.
 *  When the surface goes (tab switched, app in the background) the page is closed and opens
 *  again at its address next time (shortcut: Servo tabs lose their back history then, until
 *  Servo can keep a WebView without a surface). */
@SuppressLint("ViewConstructor")
class ServoView(context: Context, private val tab: Tab) : SurfaceView(context), SurfaceHolder.Callback {
    private var window = 0L
    /** The focused field's type from Servo ("" while none). */
    private var field = ""
    /** Text the keyboard is still composing, already sent to the page. */
    private var composing = ""
    private val id get() = tab.id.toULong()

    init {
        holder.addCallback(this)
        isFocusable = true
        isFocusableInTouchMode = true
    }

    override fun surfaceCreated(holder: SurfaceHolder) {}

    // Added while the menu sheet closes, the window may not lay out again until the next touch,
    // and the surface (and the page) would wait for it: ask for a pass once attached.
    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        post { rootView.requestLayout(); invalidate() }
    }

    override fun surfaceChanged(holder: SurfaceHolder, format: Int, width: Int, height: Int) {
        if (window == 0L) {
            window = nativeWindow(holder.surface)
            tab.servoOpen = window != 0L &&
                servoOpen(id, window.toULong(), width.toUInt(), height.toUInt(), resources.displayMetrics.density, tab.url)
        } else servoResize(id, width.toUInt(), height.toUInt())
    }

    override fun surfaceDestroyed(holder: SurfaceHolder) {
        servoClose(id)
        tab.servoOpen = false
        releaseWindow(window)
        window = 0L
    }

    @SuppressLint("ClickableViewAccessibility")
    override fun onTouchEvent(e: MotionEvent): Boolean {
        fun send(kind: Int, i: Int) = servoTouch(id, kind.toUByte(), e.getPointerId(i), e.getX(i), e.getY(i))
        when (e.actionMasked) {
            MotionEvent.ACTION_DOWN, MotionEvent.ACTION_POINTER_DOWN -> {
                requestFocus()
                send(0, e.actionIndex)
            }
            MotionEvent.ACTION_MOVE -> for (i in 0 until e.pointerCount) send(1, i)
            MotionEvent.ACTION_UP, MotionEvent.ACTION_POINTER_UP -> send(2, e.actionIndex)
            MotionEvent.ACTION_CANCEL -> for (i in 0 until e.pointerCount) send(3, i)
        }
        return true
    }

    /** Servo asks for the soft keyboard when a text field gets focus (`kind` its type, "" to hide). */
    fun keyboard(kind: String) {
        val imm = context.getSystemService<InputMethodManager>() ?: return
        field = kind
        composing = ""
        if (kind.isNotEmpty()) {
            requestFocus()
            imm.restartInput(this)
            imm.showSoftInput(this, 0)
        } else imm.hideSoftInputFromWindow(windowToken, 0)
    }

    override fun onCheckIsTextEditor() = true

    override fun onCreateInputConnection(outAttrs: EditorInfo): InputConnection {
        outAttrs.inputType = when (field) {
            "password" -> EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_VARIATION_PASSWORD
            "number" -> EditorInfo.TYPE_CLASS_NUMBER or EditorInfo.TYPE_NUMBER_FLAG_DECIMAL or EditorInfo.TYPE_NUMBER_FLAG_SIGNED
            "tel" -> EditorInfo.TYPE_CLASS_PHONE
            "email" -> EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_VARIATION_EMAIL_ADDRESS
            "url" -> EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_VARIATION_URI
            else -> EditorInfo.TYPE_CLASS_TEXT
        }
        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI or EditorInfo.IME_ACTION_GO or
            (if (field == "password") EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING else 0)
        return object : BaseInputConnection(this, false) {
            /** The page already has `composing`; make it `text` with the fewest key presses. */
            fun replace(text: String) {
                val keep = composing.commonPrefixWith(text).length
                repeat(composing.length - keep) { servoKey(id, "Backspace") }
                val add = text.substring(keep)
                if (add == "\n") servoKey(id, "Enter") else if (add.isNotEmpty()) servoText(id, add)
            }

            override fun setComposingText(text: CharSequence, newCursorPosition: Int): Boolean {
                replace(text.toString())
                composing = text.toString()
                return true
            }

            override fun commitText(text: CharSequence, newCursorPosition: Int): Boolean {
                replace(text.toString())
                composing = ""
                return true
            }

            override fun finishComposingText(): Boolean {
                composing = ""
                return true
            }

            override fun deleteSurroundingText(beforeLength: Int, afterLength: Int): Boolean {
                repeat(beforeLength) { servoKey(id, "Backspace") }
                repeat(afterLength) { servoKey(id, "Delete") }
                return true
            }

            override fun performEditorAction(actionCode: Int): Boolean {
                servoKey(id, "Enter")
                return true
            }

            override fun sendKeyEvent(event: KeyEvent): Boolean {
                if (event.action == KeyEvent.ACTION_DOWN) onKeyDown(event.keyCode, event)
                return true
            }
        }
    }

    override fun onKeyDown(keyCode: Int, event: KeyEvent): Boolean {
        val named = when (keyCode) {
            KeyEvent.KEYCODE_DEL -> "Backspace"
            KeyEvent.KEYCODE_FORWARD_DEL -> "Delete"
            KeyEvent.KEYCODE_ENTER -> "Enter"
            KeyEvent.KEYCODE_TAB -> "Tab"
            KeyEvent.KEYCODE_DPAD_LEFT -> "ArrowLeft"
            KeyEvent.KEYCODE_DPAD_RIGHT -> "ArrowRight"
            KeyEvent.KEYCODE_DPAD_UP -> "ArrowUp"
            KeyEvent.KEYCODE_DPAD_DOWN -> "ArrowDown"
            else -> null
        }
        when {
            named != null -> servoKey(id, named)
            event.unicodeChar != 0 -> servoText(id, event.unicodeChar.toChar().toString())
            else -> return super.onKeyDown(keyCode, event)
        }
        return true
    }

    companion object {
        init {
            System.loadLibrary("ferrix_android")
        }

        @JvmStatic external fun nativeWindow(surface: android.view.Surface): Long
        @JvmStatic external fun releaseWindow(window: Long)
    }
}
