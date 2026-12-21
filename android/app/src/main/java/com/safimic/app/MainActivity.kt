package com.safimic.app

import android.app.Activity
import android.graphics.Color
import android.os.Bundle
import android.view.Gravity
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView

/**
 * Minimal shell for the SafiMic microphone app.
 *
 * This milestone only establishes the build and the permission model: microphone
 * capture, QR pairing and the Opus link arrive in later milestones.
 */
class MainActivity : Activity() {

    private lateinit var status: TextView
    private lateinit var info: TextView
    private lateinit var meter: ProgressBar
    private var muted = false

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        val padding = (24 * resources.displayMetrics.density).toInt()
        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(padding, padding, padding, padding)
        }

        val title = TextView(this).apply {
            text = getString(R.string.app_name)
            textSize = 28f
            gravity = Gravity.CENTER
        }
        status = TextView(this).apply {
            text = getString(R.string.status_idle)
            textSize = 18f
            gravity = Gravity.CENTER
        }
        info = TextView(this).apply {
            text = getString(R.string.info_not_connected)
            textSize = 14f
            gravity = Gravity.CENTER
            setTextColor(Color.GRAY)
        }
        meter = ProgressBar(this, null, android.R.attr.progressBarStyleHorizontal).apply {
            max = 100
            progress = 0
        }
        val muteButton = Button(this).apply {
            text = getString(R.string.mute)
            setOnClickListener { toggleMute() }
        }

        root.addView(title, layoutParams(height = ViewGroup.LayoutParams.WRAP_CONTENT))
        root.addView(status, layoutParams())
        root.addView(info, layoutParams())
        root.addView(meter, layoutParams(height = (48 * resources.displayMetrics.density).toInt()))
        root.addView(muteButton, layoutParams())
        setContentView(root)
    }

    private fun toggleMute() {
        muted = !muted
        status.text = getString(if (muted) R.string.status_muted else R.string.status_idle)
        meter.progress = 0
    }

    private fun layoutParams(height: Int = ViewGroup.LayoutParams.WRAP_CONTENT) =
        LinearLayout.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, height).apply {
            topMargin = (16 * resources.displayMetrics.density).toInt()
        }
}
