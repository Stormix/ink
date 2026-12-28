// @@title@@. Exported from Ink for Android 13 and later.
package @@package@@

import android.animation.ValueAnimator
import android.content.Context
//#if !layer
import android.graphics.Canvas
import android.graphics.Paint
//#else
import android.graphics.RenderEffect
//#end
//#if backdrop
import android.graphics.Bitmap
import android.graphics.BitmapShader
import android.graphics.Color
import android.graphics.Matrix
import android.graphics.Shader
//#end
import android.graphics.RuntimeShader
import android.os.SystemClock
import android.util.AttributeSet
//#if layer
import android.view.Choreographer
//#end
//#if pointer
import android.view.MotionEvent
//#end
//#if !layer
import android.view.View
//#else
import android.widget.FrameLayout
//#end

/** What can change, with the values from the design. Colors run from 0 to 1. */
class @@type@@Settings {
@@fields@@}

//#if layer
/** Changes the views inside it. Call [refresh] after changing a setting. */
class @@type@@Effect @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) :
    FrameLayout(context, attrs), Choreographer.FrameCallback {
//#else
/** Fills its bounds. Call [refresh] after changing a setting. */
class @@type@@Effect @JvmOverloads constructor(context: Context, attrs: AttributeSet? = null) :
    View(context, attrs) {
//#end
    val settings = @@type@@Settings()
//#if backdrop

    /** The image behind the view, stretched to its bounds. */
    var backdrop: Bitmap? = null
        set(value) {
            field = value
            bindBackdrop()
            refresh()
        }

    private fun bindBackdrop() {
        val image = backdrop
        val input = if (image == null || width == 0 || height == 0) {
            android.graphics.LinearGradient(0f, 0f, 1f, 1f, Color.TRANSPARENT, Color.TRANSPARENT, Shader.TileMode.CLAMP)
        } else {
            BitmapShader(image, Shader.TileMode.CLAMP, Shader.TileMode.CLAMP).apply {
                setFilterMode(BitmapShader.FILTER_MODE_LINEAR)
                setLocalMatrix(Matrix().apply {
                    setScale(width.toFloat() / image.width, height.toFloat() / image.height)
                })
            }
        }
        shader.setInputShader("ink_background", input)
    }
//#end

    /** Seconds to show instead of playing. */
    var time: Float? = null
        set(value) {
            field = value
            refresh()
        }

    var paused = false
        set(value) {
            if (field == value) return
            if (value) played = seconds() else start = SystemClock.uptimeMillis()
            field = value
            refresh()
        }
//#if outline

    /** Radius of the rounded corners in dp. */
    var corner = @@corner@@f
        set(value) {
            field = value
            refresh()
        }
//#end
//#if pointer

    /** Follows a finger on the view. */
    var followsTouch = true
    private var pointerX = 0f
    private var pointerY = 0f
//#end

    private val shader = RuntimeShader(SOURCE)
//#if !layer
    private val paint = Paint()
//#end
    private var start = SystemClock.uptimeMillis()
    private var played = 0f

    private fun seconds() =
        if (paused) played else played + (SystemClock.uptimeMillis() - start) / 1000f

    // The system setting that removes animations counts as a request for less motion.
    private val moves
        get() = @@moves@@ && !paused && time == null && ValueAnimator.areAnimatorsEnabled()

//#if pictures
    override fun onSizeChanged(width: Int, height: Int, oldWidth: Int, oldHeight: Int) {
        super.onSizeChanged(width, height, oldWidth, oldHeight)
//#if backdrop
        bindBackdrop()
//#end
        refresh()
    }

//#end
    private fun update() {
        val density = resources.displayMetrics.density
        shader.setFloatUniform("ink_size", width / density, height / density)
        shader.setFloatUniform("ink_scale", density)
//#if outline
        shader.setFloatUniform("ink_corner", corner)
//#end
//#if time
        val now = time ?: if (ValueAnimator.areAnimatorsEnabled()) seconds() else 0f
        shader.setFloatUniform("ink_time", now)
//#end
//#if pointer
        // Zero for both means that there is no pointer.
        val touching = pointerX != 0f || pointerY != 0f
        val up = if (touching) height - pointerY else 0f
        shader.setFloatUniform("ink_pointer", pointerX / density, up / density)
//#end
@@values@@    }

//#if layer
    fun refresh() {
        if (width == 0 || height == 0) return
        update()
        // A render effect keeps the values it was made with.
        setRenderEffect(RenderEffect.createRuntimeShaderEffect(shader, "ink_content"))
        val frames = Choreographer.getInstance()
        frames.removeFrameCallback(this)
        if (isAttachedToWindow && moves) frames.postFrameCallback(this)
    }

    override fun doFrame(now: Long) = refresh()

    override fun onAttachedToWindow() {
        super.onAttachedToWindow()
        refresh()
    }

    override fun onDetachedFromWindow() {
        Choreographer.getInstance().removeFrameCallback(this)
        super.onDetachedFromWindow()
    }
//#else
    fun refresh() = invalidate()

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        update()
        paint.shader = shader
        canvas.drawPaint(paint)
        if (moves) postInvalidateOnAnimation()
    }
//#end
//#if pointer

    override fun onTouchEvent(event: MotionEvent): Boolean {
        if (!followsTouch) return super.onTouchEvent(event)
        val over = event.actionMasked == MotionEvent.ACTION_UP ||
            event.actionMasked == MotionEvent.ACTION_CANCEL
        pointerX = if (over) 0f else event.x
        pointerY = if (over) 0f else event.y
        if (event.actionMasked == MotionEvent.ACTION_UP) performClick()
        refresh()
        return true
    }

    override fun performClick(): Boolean = super.performClick()
//#end

    private companion object {
        const val SOURCE = """
@@shader@@"""
    }
}
