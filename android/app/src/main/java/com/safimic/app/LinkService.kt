package com.safimic.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import android.os.PowerManager

/**
 * Foreground service that keeps the microphone streaming while the app is in
 * the background, with a notification showing the connection state.
 */
class LinkService : Service(), LinkClient.Listener {
    private var client: LinkClient? = null
    private var capture: MicCapture? = null
    private var pairing: Pairing? = null
    private var usb = false
    private var wakeLock: PowerManager.WakeLock? = null
    private var lastNotification = ""

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopSelf()
            return START_NOT_STICKY
        }
        if (client != null) return START_STICKY

        pairing = Pairing.load(this)
        if (pairing == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        usb = intent?.getBooleanExtra(EXTRA_USB, false) ?: false

        createChannel()
        startInForeground(getString(R.string.notif_connecting))

        LinkStatus.update {
            it.copy(
                running = true,
                state = LinkClient.State.CONNECTING,
                usb = usb,
                pairedName = pairing?.name ?: "",
                address = pairing?.displayAddress(usb) ?: "",
            )
        }

        client = LinkClient(pairing!!, usb, this).also {
            activeClient = it
            it.start()
        }
        capture = MicCapture(this)
        val started = capture?.start { frame -> client?.push(frame) } ?: false
        if (!started) {
            AppLog.e(this, "mic", "microphone open failed")
            onState(LinkClient.State.ERROR, getString(R.string.error_no_mic))
            stopSelf()
            return START_NOT_STICKY
        }
        AppLog.i(this, "mic", "microphone opened at ${capture?.sampleRate() ?: 0} Hz")
        acquireWakeLock()
        return START_STICKY
    }

    override fun onDestroy() {
        capture?.stop()
        client?.stop()
        activeClient = null
        capture = null
        client = null
        releaseWakeLock()
        LinkStatus.reset()
        super.onDestroy()
    }

    override fun onState(state: LinkClient.State, detail: String) {
        LinkStatus.update { it.copy(state = state, detail = detail) }
        val text = when (state) {
            LinkClient.State.IDLE -> getString(R.string.notif_stopped)
            LinkClient.State.CONNECTING -> getString(R.string.notif_connecting)
            LinkClient.State.CONNECTED -> getString(R.string.notif_connected, pairing?.name ?: "")
            LinkClient.State.ERROR -> getString(R.string.notif_reconnecting, detail)
        }
        when (state) {
            LinkClient.State.CONNECTED -> AppLog.i(this, "link", "connected to ${pairing?.displayAddress(usb) ?: ""}")
            LinkClient.State.ERROR -> AppLog.w(this, "link", "error: $detail")
            LinkClient.State.CONNECTING -> AppLog.i(this, "link", "connecting")
            LinkClient.State.IDLE -> AppLog.i(this, "link", "idle")
        }
        updateNotification(text)
    }

    override fun onLevel(level: Float, peakDb: Float) {
        LinkStatus.update { it.copy(level = level, peakDb = peakDb) }
    }

    private fun startInForeground(text: String) {
        val notification = buildNotification(text)
        // FOREGROUND_SERVICE_TYPE_MICROPHONE exists from API 30 (R).
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            startForeground(NOTIFICATION_ID, notification, ServiceInfo.FOREGROUND_SERVICE_TYPE_MICROPHONE)
        } else {
            startForeground(NOTIFICATION_ID, notification)
        }
    }

    private fun updateNotification(text: String) {
        if (text == lastNotification) return
        lastNotification = text
        val manager = getSystemService(NotificationManager::class.java)
        manager.notify(NOTIFICATION_ID, buildNotification(text))
    }

    private fun createChannel() {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.O) return
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.notif_channel),
            NotificationManager.IMPORTANCE_LOW,
        ).apply {
            setShowBadge(false)
            description = getString(R.string.notif_channel_desc)
        }
        getSystemService(NotificationManager::class.java).createNotificationChannel(channel)
    }

    private fun buildNotification(text: String): Notification {
        val open = PendingIntent.getActivity(
            this, 0, Intent(this, MainActivity::class.java),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val stop = PendingIntent.getService(
            this, 1, Intent(this, LinkService::class.java).setAction(ACTION_STOP),
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE,
        )
        val builder = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            Notification.Builder(this, CHANNEL_ID)
        } else {
            @Suppress("DEPRECATION")
            Notification.Builder(this)
        }
        return builder
            .setContentTitle(getString(R.string.app_name))
            .setContentText(text)
            .setSmallIcon(R.drawable.ic_stat_mic)
            .setContentIntent(open)
            .setOngoing(true)
            .addAction(
                Notification.Action.Builder(null, getString(R.string.stop), stop).build()
            )
            .build()
    }

    @Suppress("WakelockTimeout")
    private fun acquireWakeLock() {
        val power = getSystemService(POWER_SERVICE) as PowerManager
        wakeLock = power.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "safimic:link").apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    private fun releaseWakeLock() {
        wakeLock?.let {
            if (it.isHeld) it.release()
        }
        wakeLock = null
    }

    companion object {
        /** The running client, for the mute button. */
        @Volatile
        var activeClient: LinkClient? = null
            private set

        const val ACTION_STOP = "com.safimic.app.STOP"
        const val EXTRA_USB = "usb"
        private const val CHANNEL_ID = "link"
        private const val NOTIFICATION_ID = 1

        fun start(context: Context, usb: Boolean) {
            val intent = Intent(context, LinkService::class.java).putExtra(EXTRA_USB, usb)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                context.startForegroundService(intent)
            } else {
                context.startService(intent)
            }
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, LinkService::class.java))
        }
    }
}
