package com.safimic.app

import java.io.DataInputStream
import java.io.OutputStream
import java.net.InetSocketAddress
import java.security.MessageDigest
import java.security.SecureRandom
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.ArrayBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.SSLContext
import javax.net.ssl.SSLSocket
import javax.net.ssl.X509TrustManager
import kotlin.math.log10
import kotlin.math.sqrt

/**
 * The phone side of the link: TLS pinned to the desktop certificate, token
 * authentication, then 20 ms PCM frames.
 *
 * Wire format (see `crates/safimic-net/src/server.rs`):
 * `"SAF1" | version | len u32le | JSON hello`, then `len u32le | s16le samples`.
 */
class LinkClient(
    private val pairing: Pairing,
    private val usb: Boolean,
    private val listener: Listener,
) {
    /** Connection state shown by the UI. */
    enum class State { IDLE, CONNECTING, CONNECTED, ERROR }

    /** Callbacks, delivered on background threads. */
    interface Listener {
        fun onState(state: State, detail: String)
        fun onLevel(level: Float, peakDb: Float)
    }

    private val running = AtomicBoolean(false)
    private val queue = ArrayBlockingQueue<ShortArray>(QUEUE_FRAMES)
    @Volatile
    var muted: Boolean = false
    @Volatile
    private var socket: SSLSocket? = null
    private var networkThread: Thread? = null

    /** True while the service keeps the client alive. */
    fun isRunning(): Boolean = running.get()

    /** Starts connecting; frames pushed meanwhile are (re)sent when connected. */
    fun start() {
        if (!running.compareAndSet(false, true)) return
        networkThread = Thread({ loop() }, "safimic-link").apply {
            isDaemon = true
            start()
        }
    }

    /** Stops the link and closes the socket. */
    fun stop() {
        running.set(false)
        closeSocket()
        networkThread?.join(2000)
        networkThread = null
        listener.onState(State.IDLE, "")
    }

    /** Queues one 20 ms frame; drops the oldest when the link is behind. */
    fun push(frame: ShortArray) {
        if (!running.get()) return
        if (muted) {
            frame.fill(0)
        }
        while (!queue.offer(frame.copyOf())) {
            queue.poll()
        }
    }

    private fun closeSocket() {
        try {
            socket?.close()
        } catch (_: Exception) {
        }
        socket = null
    }

    private fun loop() {
        var backoff = 1000L
        while (running.get()) {
            try {
                listener.onState(State.CONNECTING, "")
                connectAndStream()
                backoff = 1000L
            } catch (e: Exception) {
                if (!running.get()) break
                listener.onState(State.ERROR, e.message ?: e.javaClass.simpleName)
                sleep(backoff)
                backoff = (backoff * 2).coerceAtMost(8000L)
            } finally {
                closeSocket()
                queue.clear()
            }
        }
    }

    private fun connectAndStream() {
        val host = if (usb) pairing.usbHost() else pairing.host
        val raw = java.net.Socket()
        raw.connect(InetSocketAddress(host, pairing.port), CONNECT_TIMEOUT_MS)
        raw.tcpNoDelay = true
        val ssl = (pinnedContext(pairing.fingerprint).socketFactory.createSocket(
            raw, host, pairing.port, true
        )) as SSLSocket
        ssl.soTimeout = HANDSHAKE_TIMEOUT_MS
        socket = ssl
        ssl.startHandshake()

        // Defense in depth: check the pinned fingerprint again after the
        // handshake even though the TrustManager already did.
        val peer = ssl.session.peerCertificates.firstOrNull() as? X509Certificate
            ?: throw CertificateException("the desktop sent no certificate")
        val actual = sha256Hex(peer.encoded)
        if (actual != pairing.fingerprint.lowercase()) {
            throw CertificateException("certificate fingerprint mismatch")
        }

        val output = ssl.outputStream
        val input = DataInputStream(ssl.inputStream)
        sendHello(output, pairing)
        readReply(input)
        // Keep a socket timeout during streaming too: with no timeout a
        // half-open connection (Wi-Fi drop, desktop sleep) blocks writes
        // forever and the auto-reconnect never runs. The 4 s heartbeat
        // frame makes a dead link surface within about two beats.
        ssl.soTimeout = STREAM_TIMEOUT_MS

        listener.onState(State.CONNECTED, "$host:${pairing.port}")
        var lastSend = System.currentTimeMillis()
        while (running.get()) {
            val frame = queue.poll(200, TimeUnit.MILLISECONDS)
            if (frame == null) {
                if (System.currentTimeMillis() - lastSend > HEARTBEAT_MS) {
                    writeFrame(output, ShortArray(0))
                    lastSend = System.currentTimeMillis()
                }
                continue
            }
            writeFrame(output, frame)
            lastSend = System.currentTimeMillis()
            listener.onLevel(levelOf(frame), peakDbOf(frame))
        }
    }

    private fun sendHello(output: OutputStream, pairing: Pairing) {
        val body = buildString {
            append("{\"token\":\"").append(jsonEscape(pairing.token)).append('"')
            append(",\"name\":\"").append(jsonEscape(deviceName())).append('"')
            append(",\"codec\":\"pcm_s16le\",\"rate\":48000,\"channels\":1}")
        }.toByteArray(Charsets.UTF_8)
        val header = byteArrayOf('S'.code.toByte(), 'A'.code.toByte(), 'F'.code.toByte(), '1'.code.toByte(), 1)
        output.write(header)
        output.write(uint32(body.size))
        output.write(body)
        output.flush()
    }

    private fun readReply(input: DataInputStream) {
        val length = readUint32(input)
        require(length in 1..65536) { "bad reply length $length" }
        val body = ByteArray(length)
        input.readFully(body)
        val text = String(body, Charsets.UTF_8)
        if (!text.contains("\"ok\":true")) {
            val reason = Regex("\"error\":\"([^\"]*)\"").find(text)?.groupValues?.get(1)
            throw IllegalStateException(reason ?: "the desktop refused the connection")
        }
    }

    private fun writeFrame(output: OutputStream, frame: ShortArray) {
        val payload = ByteArray(frame.size * 2)
        for (i in frame.indices) {
            val v = frame[i].toInt()
            payload[2 * i] = (v and 0xff).toByte()
            payload[2 * i + 1] = ((v shr 8) and 0xff).toByte()
        }
        output.write(uint32(payload.size))
        output.write(payload)
        output.flush()
    }

    private fun deviceName(): String = android.os.Build.MODEL ?: "Android phone"

    companion object {
        const val SAMPLE_RATE = 48000
        const val FRAME_SAMPLES = 960
        private const val QUEUE_FRAMES = 25
        private const val CONNECT_TIMEOUT_MS = 5000
        private const val HANDSHAKE_TIMEOUT_MS = 8000
        private const val STREAM_TIMEOUT_MS = 10000
        private const val HEARTBEAT_MS = 4000L

        internal fun uint32(value: Int): ByteArray = byteArrayOf(
            (value and 0xff).toByte(),
            ((value shr 8) and 0xff).toByte(),
            ((value shr 16) and 0xff).toByte(),
            ((value shr 24) and 0xff).toByte(),
        )

        internal fun readUint32(input: DataInputStream): Int {
            val b = ByteArray(4)
            input.readFully(b)
            return (b[0].toInt() and 0xff) or
                ((b[1].toInt() and 0xff) shl 8) or
                ((b[2].toInt() and 0xff) shl 16) or
                ((b[3].toInt() and 0xff) shl 24)
        }

        internal fun sha256Hex(data: ByteArray): String =
            MessageDigest.getInstance("SHA-256").digest(data)
                .joinToString("") { "%02x".format(it) }

        internal fun jsonEscape(text: String): String {
            val out = StringBuilder()
            for (c in text) {
                when (c) {
                    '"' -> out.append("\\\"")
                    '\\' -> out.append("\\\\")
                    '\n' -> out.append("\\n")
                    '\r' -> out.append("\\r")
                    '\t' -> out.append("\\t")
                    else -> if (c.code < 0x20) out.append(String.format("\\u%04x", c.code)) else out.append(c)
                }
            }
            return out.toString()
        }

        /** RMS level in 0..1 (dBFS mapped over -60..0) and the peak in dBFS. */
        internal fun levelOf(frame: ShortArray): Float {
            if (frame.isEmpty()) return 0f
            var sum = 0.0
            var peak = 0.0
            for (s in frame) {
                val v = s / 32768.0
                sum += v * v
                if (kotlin.math.abs(v) > peak) peak = kotlin.math.abs(v)
            }
            val rms = sqrt(sum / frame.size)
            val db = if (rms > 1e-6) 20 * log10(rms) else -60.0
            return ((db + 60) / 60).coerceIn(0.0, 1.0).toFloat()
        }

        internal fun peakDbOf(frame: ShortArray): Float {
            var peak = 0.0
            for (s in frame) {
                val v = kotlin.math.abs(s / 32768.0)
                if (v > peak) peak = v
            }
            return if (peak > 1e-6) (20 * log10(peak)).toFloat() else -60f
        }

        /** TLS context that trusts exactly one certificate fingerprint. */
        internal fun pinnedContext(fingerprint: String): SSLContext {
            val expected = fingerprint.lowercase()
            val trust = object : X509TrustManager {
                override fun checkClientTrusted(chain: Array<out X509Certificate>?, authType: String?) {}

                override fun checkServerTrusted(chain: Array<out X509Certificate>?, authType: String?) {
                    val cert = chain?.firstOrNull()
                        ?: throw CertificateException("the desktop sent no certificate")
                    val actual = sha256Hex(cert.encoded)
                    if (actual != expected) {
                        throw CertificateException("certificate fingerprint mismatch")
                    }
                }

                override fun getAcceptedIssuers(): Array<X509Certificate> = arrayOf()
            }
            val context = SSLContext.getInstance("TLS")
            context.init(null, arrayOf(trust), SecureRandom())
            return context
        }

        private fun sleep(ms: Long) {
            try {
                Thread.sleep(ms)
            } catch (_: InterruptedException) {
                Thread.currentThread().interrupt()
            }
        }
    }
}
