package com.safimic.app

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.Configuration
import android.graphics.drawable.GradientDrawable
import android.os.Build
import android.os.Bundle
import android.view.View
import android.widget.Button
import android.widget.EditText
import android.widget.ProgressBar
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import com.google.zxing.integration.android.IntentIntegrator
import java.util.Locale

/**
 * One screen: connection state, level meter, start/stop, mute, pairing and
 * the USB switch. English and Arabic (in-app language toggle, RTL aware).
 */
class MainActivity : Activity() {
    private lateinit var stateDot: View
    private lateinit var stateText: TextView
    private lateinit var addressText: TextView
    private lateinit var level: ProgressBar
    private lateinit var toggle: Button
    private lateinit var mute: Button
    private lateinit var mutedChip: TextView
    private lateinit var pairingText: TextView
    private lateinit var usbSwitch: Switch

    private var usbMode = false
    private var pairing: Pairing? = null

    private val statusListener: (LinkStatus.State) -> Unit = { state ->
        runOnUiThread { render(state) }
    }

    override fun attachBaseContext(newBase: Context) {
        val language = newBase.getSharedPreferences(PREFS, MODE_PRIVATE).getString(LANGUAGE, "")
        if (language.isNullOrEmpty()) {
            super.attachBaseContext(newBase)
        } else {
            val config = Configuration(newBase.resources.configuration)
            config.setLocale(Locale.forLanguageTag(language))
            super.attachBaseContext(newBase.createConfigurationContext(config))
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(R.layout.activity_main)

        stateDot = findViewById(R.id.state_dot)
        stateText = findViewById(R.id.state_text)
        addressText = findViewById(R.id.address_text)
        level = findViewById(R.id.level)
        toggle = findViewById(R.id.toggle)
        mute = findViewById(R.id.mute)
        mutedChip = findViewById(R.id.muted_chip)
        pairingText = findViewById(R.id.pairing_text)
        usbSwitch = findViewById(R.id.usb)

        pairing = Pairing.load(this)
        usbMode = prefs().getBoolean(USB, false)
        usbSwitch.isChecked = usbMode
        refreshPairing()

        toggle.setOnClickListener { onToggle() }
        mute.setOnClickListener { onMute() }
        findViewById<Button>(R.id.scan).setOnClickListener { scan() }
        findViewById<Button>(R.id.manual).setOnClickListener { manualEntry() }
        findViewById<Button>(R.id.forget).setOnClickListener { forget() }
        findViewById<Button>(R.id.language).setOnClickListener { toggleLanguage() }
        usbSwitch.setOnCheckedChangeListener { _, checked ->
            usbMode = checked
            prefs().edit().putBoolean(USB, checked).apply()
            if (LinkStatus.current.running) {
                LinkService.stop(this)
                LinkService.start(this, checked)
            }
        }

        requestPermissionsIfNeeded()
    }

    override fun onResume() {
        super.onResume()
        LinkStatus.addListener(statusListener)
        render(LinkStatus.current)
    }

    override fun onPause() {
        LinkStatus.removeListener(statusListener)
        super.onPause()
    }

    private fun prefs() = getSharedPreferences(PREFS, MODE_PRIVATE)

    private fun render(state: LinkStatus.State) {
        val label = when {
            !state.running -> getString(R.string.state_idle)
            state.state == LinkClient.State.CONNECTING -> getString(R.string.state_connecting)
            state.state == LinkClient.State.CONNECTED -> getString(R.string.state_connected)
            state.state == LinkClient.State.ERROR -> getString(R.string.state_error)
            else -> getString(R.string.state_idle)
        }
        stateText.text = label
        val color = when {
            !state.running -> getString(R.string.state_idle).let { _ -> getColorCompat(R.color.text_dim) }
            state.state == LinkClient.State.CONNECTED -> getColorCompat(R.color.accent)
            state.state == LinkClient.State.ERROR -> getColorCompat(R.color.danger)
            else -> getColorCompat(R.color.warning)
        }
        (stateDot.background as GradientDrawable).setTint(color)
        val address = state.address.ifEmpty { pairing?.displayAddress(usbMode) ?: "" }
        addressText.text = when {
            state.running && state.detail.isNotEmpty() && state.state == LinkClient.State.ERROR ->
                "${address} · ${state.detail}"
            else -> address
        }
        level.progress = (state.level * 100).toInt()
        toggle.text = getString(if (state.running) R.string.stop else R.string.start)
        mute.visibility = if (state.running) View.VISIBLE else View.GONE
        mute.text = getString(if (state.muted) R.string.unmute else R.string.mute)
        mutedChip.visibility = if (state.muted) View.VISIBLE else View.GONE
    }

    private fun getColorCompat(id: Int): Int =
        if (Build.VERSION.SDK_INT >= 23) getColor(id) else resources.getColor(id)

    private fun onToggle() {
        if (LinkStatus.current.running) {
            LinkService.stop(this)
        } else {
            if (pairing == null) {
                Toast.makeText(this, R.string.pairing_none, Toast.LENGTH_LONG).show()
                return
            }
            if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
                requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), REQUEST_MIC)
                return
            }
            LinkService.start(this, usbMode)
        }
    }

    private fun onMute() {
        val client = LinkService.activeClient ?: return
        client.muted = !client.muted
        LinkStatus.update { it.copy(muted = client.muted) }
    }

    private fun refreshPairing() {
        pairingText.text = if (pairing == null) {
            getString(R.string.pairing_none)
        } else {
            getString(
                R.string.pairing_paired,
                pairing?.name?.ifEmpty { getString(R.string.pairing_unnamed) } ?: "",
            )
        }
    }

    private fun scan() {
        try {
            IntentIntegrator(this)
                .setDesiredBarcodeFormats(IntentIntegrator.QR_CODE)
                .setPrompt(getString(R.string.scan_qr))
                .setBeepEnabled(false)
                .initiateScan()
        } catch (_: Exception) {
            Toast.makeText(this, R.string.error_no_camera, Toast.LENGTH_LONG).show()
        }
    }

    @Deprecated("The zxing helper uses the classic onActivityResult API")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        val result = IntentIntegrator.parseActivityResult(requestCode, resultCode, data)
        if (result != null) {
            val contents = result.contents
            if (contents != null) savePairing(contents)
        } else {
            super.onActivityResult(requestCode, resultCode, data)
        }
    }

    private fun manualEntry() {
        val input = EditText(this).apply {
            hint = getString(R.string.manual_hint)
            setSingleLine(true)
        }
        val dialog = AlertDialog.Builder(this)
            .setTitle(R.string.manual_title)
            .setView(input)
            .setPositiveButton(R.string.manual_save) { _, _ -> savePairing(input.text.toString()) }
            .setNegativeButton(R.string.cancel, null)
            .create()
        dialog.show()
    }

    private fun savePairing(uri: String) {
        val parsed = Pairing.parse(uri.trim())
        if (parsed == null) {
            Toast.makeText(this, R.string.invalid_code, Toast.LENGTH_LONG).show()
            return
        }
        Pairing.save(this, parsed)
        pairing = parsed
        refreshPairing()
    }

    private fun forget() {
        if (LinkStatus.current.running) LinkService.stop(this)
        Pairing.clear(this)
        pairing = null
        refreshPairing()
    }

    private fun toggleLanguage() {
        val current = resources.configuration.locales[0].language
        val next = if (current == "ar") "en" else "ar"
        prefs().edit().putString(LANGUAGE, next).apply()
        recreate()
    }

    private fun requestPermissionsIfNeeded() {
        val wanted = ArrayList<String>()
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            wanted.add(Manifest.permission.RECORD_AUDIO)
        }
        if (Build.VERSION.SDK_INT >= 33 &&
            checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
        ) {
            wanted.add(Manifest.permission.POST_NOTIFICATIONS)
        }
        if (wanted.isNotEmpty()) requestPermissions(wanted.toTypedArray(), REQUEST_MIC)
    }

    companion object {
        private const val PREFS = "safimic"
        private const val USB = "usb"
        private const val LANGUAGE = "language"
        private const val REQUEST_MIC = 10
    }
}
