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
import java.net.Inet4Address
import java.net.NetworkInterface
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
        findViewById<Button>(R.id.diagnostics).setOnClickListener { showDiagnostics() }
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
                "${address} · ${friendlyError(state.detail)}"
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

    private fun friendlyError(detail: String): String {
        val d = detail.lowercase()
        return when {
            "certificate fingerprint mismatch" in d || "certificate" in d && "mismatch" in d ->
                getString(R.string.error_cert_mismatch)
            "bad token" in d || "refused" in d && "token" in d || "pairing" in d && "invalid" in d ->
                getString(R.string.error_wrong_token)
            "no route to host" in d || "unreachable" in d || "timed out" in d ||
                "connect" in d && "failed" in d || "econnrefused" in d ||
                "connection refused" in d || "failed to connect" in d ->
                getString(R.string.error_unreachable)
            "network" in d || "socket" in d || "ehostunreach" in d || "enetunreach" in d ->
                getString(R.string.error_network)
            else -> detail
        }
    }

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
        if (checkSelfPermission(Manifest.permission.CAMERA) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.CAMERA), REQUEST_CAMERA)
            return
        }
        launchScanner()
    }

    private fun launchScanner() {
        try {
            IntentIntegrator(this)
                .setDesiredBarcodeFormats(IntentIntegrator.QR_CODE)
                .setPrompt(getString(R.string.scan_qr))
                .setBeepEnabled(false)
                .setOrientationLocked(false)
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
            AppLog.w(this, "pairing", "invalid pairing code")
            Toast.makeText(this, R.string.invalid_code, Toast.LENGTH_LONG).show()
            return
        }
        Pairing.save(this, parsed)
        pairing = parsed
        refreshPairing()
        AppLog.i(this, "pairing", "pairing saved for ${parsed.name}")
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

    private fun showDiagnostics() {
        val report = diagnosticsReport()
        AlertDialog.Builder(this)
            .setTitle(R.string.diag_title)
            .setMessage(report)
            .setPositiveButton(R.string.diag_copy) { _, _ ->
                val cm = getSystemService(CLIPBOARD_SERVICE) as android.content.ClipboardManager
                cm.setPrimaryClip(android.content.ClipData.newPlainText("SafiMic diagnostics", report))
                Toast.makeText(this, R.string.diag_copied, Toast.LENGTH_SHORT).show()
            }
            .setNeutralButton(R.string.diag_share_logs) { _, _ -> shareLogs() }
            .setNegativeButton(R.string.diag_close, null)
            .show()
    }

    private fun diagnosticsReport(): String {
        val mic = permissionState(Manifest.permission.RECORD_AUDIO)
        val cam = permissionState(Manifest.permission.CAMERA)
        val notif = if (Build.VERSION.SDK_INT >= 33) {
            permissionState(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            getString(R.string.diag_not_required)
        }
        val state = LinkStatus.current
        val lastErr = if (state.detail.isEmpty()) getString(R.string.diag_none) else friendlyError(state.detail)
        val localIp = localIpAddress() ?: getString(R.string.diag_none)
        val paired = pairing?.displayAddress(usbMode) ?: getString(R.string.diag_none)
        val appVersion = try {
            packageManager.getPackageInfo(packageName, 0).versionName ?: "?"
        } catch (_: Exception) { "?" }
        return buildString {
            appendLine("SafiMic Android diagnostics")
            appendLine("version: $appVersion")
            appendLine("device: ${Build.MANUFACTURER} ${Build.MODEL} (Android ${Build.VERSION.RELEASE}, SDK ${Build.VERSION.SDK_INT})")
            appendLine()
            appendLine(getString(R.string.diag_permissions))
            appendLine("- ${getString(R.string.diag_mic_perm)}: $mic")
            appendLine("- ${getString(R.string.diag_cam_perm)}: $cam")
            appendLine("- ${getString(R.string.diag_notif_perm)}: $notif")
            appendLine()
            appendLine(getString(R.string.diag_network))
            appendLine("- ${getString(R.string.diag_local_ip)}: $localIp")
            appendLine("- ${getString(R.string.diag_address)}: $paired")
            appendLine("- USB: $usbMode")
            appendLine()
            appendLine(getString(R.string.diag_link))
            appendLine("- running: ${state.running}")
            appendLine("- state: ${state.state}")
            appendLine("- connected address: ${state.address.ifEmpty { getString(R.string.diag_none) }}")
            appendLine("- ${getString(R.string.diag_last_error)}: $lastErr")
            appendLine("- ${getString(R.string.diag_level)}: ${(state.level * 100).toInt()}%")
        }.trimEnd()
    }

    private fun permissionState(permission: String): String {
        val granted = checkSelfPermission(permission) == PackageManager.PERMISSION_GRANTED
        return getString(if (granted) R.string.diag_granted else R.string.diag_denied)
    }

    private fun localIpAddress(): String? {
        return try {
            val interfaces = NetworkInterface.getNetworkInterfaces() ?: return null
            for (iface in java.util.Collections.list(interfaces)) {
                val addrs = java.util.Collections.list(iface.inetAddresses)
                for (addr in addrs) {
                    if (!addr.isLoopbackAddress && addr is Inet4Address) {
                        return addr.hostAddress
                    }
                }
            }
            null
        } catch (_: Exception) {
            null
        }
    }

    private fun shareLogs() {
        val file = AppLog.fileForShare(this)
        if (file == null || !file.exists()) {
            Toast.makeText(this, R.string.diag_no_logs, Toast.LENGTH_SHORT).show()
            return
        }
        val text = try { file.readText().takeLast(12000) } catch (_: Exception) { diagnosticsReport() }
        val intent = Intent(Intent.ACTION_SEND).apply {
            type = "text/plain"
            putExtra(Intent.EXTRA_SUBJECT, "SafiMic Android logs")
            putExtra(Intent.EXTRA_TEXT, text)
        }
        startActivity(Intent.createChooser(intent, getString(R.string.diag_share_logs)))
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

    override fun onRequestPermissionsResult(
        requestCode: Int,
        permissions: Array<out String>,
        grantResults: IntArray,
    ) {
        super.onRequestPermissionsResult(requestCode, permissions, grantResults)
        when (requestCode) {
            REQUEST_CAMERA -> {
                val granted = grantResults.isNotEmpty() &&
                    grantResults[0] == PackageManager.PERMISSION_GRANTED
                if (granted) {
                    launchScanner()
                } else {
                    val showRationale =
                        shouldShowRequestPermissionRationale(Manifest.permission.CAMERA)
                    val message = if (showRationale) {
                        R.string.camera_permission_needed
                    } else {
                        R.string.camera_permission_denied
                    }
                    Toast.makeText(this, message, Toast.LENGTH_LONG).show()
                }
            }
            REQUEST_MIC -> {
                // Mic permission is requested at startup / on start; no-op here
                // (the start button will explain if still missing).
            }
        }
    }

    companion object {
        private const val PREFS = "safimic"
        private const val USB = "usb"
        private const val LANGUAGE = "language"
        private const val REQUEST_MIC = 10
        private const val REQUEST_CAMERA = 11
    }
}
