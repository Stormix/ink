// Shows the effect with its settings.
//
// To compare with Ink at one moment, start it with
//   adb shell am start -S -n @@package@@/.MainActivity --ef time 1.5 --ez bare true
package @@package@@

import android.app.Activity
//#if pictures
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
//#end
import android.os.Bundle
//#if layer
import android.view.Gravity
//#end
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.SeekBar
import android.widget.Switch
import android.widget.TextView
import kotlin.math.roundToInt

class MainActivity : Activity() {
    private lateinit var effect: @@type@@Effect
    private lateinit var list: LinearLayout

    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        effect = @@type@@Effect(this)
        effect.contentDescription = getString(R.string.app_name)
//#if backdrop
        val image = android.graphics.Bitmap.createBitmap(dp(@@width@@f), dp(@@height@@f), android.graphics.Bitmap.Config.ARGB_8888)
        GradientDrawable(
            GradientDrawable.Orientation.TL_BR,
            intArrayOf(0xFFF2A65A.toInt(), 0xFF3B5BDB.toInt()),
        ).apply {
            setBounds(0, 0, image.width, image.height)
            draw(android.graphics.Canvas(image))
        }
        effect.backdrop = image
//#end
//#if layer
        // Stands in for the content of your app.
        effect.addView(TextView(this).apply {
            text = getString(R.string.app_name)
            textSize = 40f
            gravity = Gravity.CENTER
            setTextColor(Color.WHITE)
//#if !backdrop
            background = GradientDrawable(
                GradientDrawable.Orientation.TL_BR,
                intArrayOf(0xFFF2A65A.toInt(), 0xFF3B5BDB.toInt()),
            )
//#end
        })
//#end
        if (intent.hasExtra("time")) effect.time = intent.getFloatExtra("time", 0f)
        list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            addView(effect, dp(@@width@@f), dp(@@height@@f))
        }
        val settings = effect.settings
        if (!intent.getBooleanExtra("bare", false)) {
@@rows@@        }
        setContentView(ScrollView(this).apply {
            fitsSystemWindows = true
            addView(list)
        })
    }

    private fun dp(value: Float) = (value * resources.displayMetrics.density).roundToInt()

    private fun slider(label: String, min: Float, max: Float, value: Float, set: (Float) -> Unit) {
        val title = TextView(this).apply {
            text = label
            setPadding(dp(16f), dp(12f), dp(16f), 0)
        }
        val bar = SeekBar(this).apply {
            this.max = 1000
            progress = ((value - min) / (max - min) * 1000).roundToInt()
            contentDescription = label
            minimumHeight = dp(48f)
            setOnSeekBarChangeListener(object : SeekBar.OnSeekBarChangeListener {
                override fun onProgressChanged(bar: SeekBar, progress: Int, byUser: Boolean) {
                    val next = min + (max - min) * progress / 1000f
                    bar.stateDescription = "%.2f".format(next)
                    set(next)
                    effect.refresh()
                }

                override fun onStartTrackingTouch(bar: SeekBar) = Unit

                override fun onStopTrackingTouch(bar: SeekBar) = Unit
            })
        }
        list.addView(title)
        list.addView(bar)
    }

    private fun toggle(label: String, value: Boolean, set: (Boolean) -> Unit) {
        list.addView(Switch(this).apply {
            text = label
            isChecked = value
            minimumHeight = dp(48f)
            setPadding(dp(16f), 0, dp(16f), 0)
            setOnCheckedChangeListener { _, on ->
                set(on)
                effect.refresh()
            }
        })
    }

    /** One slider for each number in a color or point. */
    private fun lanes(label: String, names: List<String>, value: FloatArray) {
        names.forEachIndexed { i, name ->
            slider("$label $name", 0f, 1f, value[i]) { value[i] = it }
        }
    }
}
