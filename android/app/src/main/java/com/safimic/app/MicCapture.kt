package com.safimic.app

import android.Manifest
import android.content.Context
import android.content.pm.PackageManager
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import kotlin.math.max
import kotlin.math.min

/**
 * Microphone capture: 16-bit mono, 48 kHz when the device allows it.
 *
 * If 48 kHz is refused, the record runs at 44.1 kHz (mandatory on every
 * Android device) and frames are linearly resampled to 48 kHz.
 */
class MicCapture(private val context: Context) {
    private var record: AudioRecord? = null
    private var thread: Thread? = null
    @Volatile
    private var running = false
    private var inputRate = LinkClient.SAMPLE_RATE

    /** Sample rate actually opened. */
    fun sampleRate(): Int = inputRate

    /** True when the microphone could be opened. */
    fun start(onFrame: (ShortArray) -> Unit): Boolean {
        if (running) return true
        val (rec, rate) = open() ?: return false
        record = rec
        inputRate = rate
        running = true
        rec.startRecording()
        thread = Thread({ loop(rec, rate, onFrame) }, "safimic-mic").apply {
            start()
        }
        return true
    }

    fun stop() {
        running = false
        thread?.join(1000)
        thread = null
        record?.let {
            try {
                it.stop()
            } catch (_: IllegalStateException) {
            }
            it.release()
        }
        record = null
    }

    private fun open(): Pair<AudioRecord, Int>? {
        val chosen = tryOpen(48000) ?: tryOpen(44100) ?: return null
        return chosen
    }

    private fun tryOpen(rate: Int): Pair<AudioRecord, Int>? {
        // The service can be restarted by the system after the user revoked
        // the permission; treat that exactly like an unavailable microphone.
        if (context.checkSelfPermission(Manifest.permission.RECORD_AUDIO) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            return null
        }
        val minBuffer = AudioRecord.getMinBufferSize(
            rate, AudioFormat.CHANNEL_IN_MONO, AudioFormat.ENCODING_PCM_16BIT
        )
        if (minBuffer <= 0) return null
        val record = try {
            AudioRecord(
                MediaRecorder.AudioSource.MIC,
                rate,
                AudioFormat.CHANNEL_IN_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                max(minBuffer, LinkClient.FRAME_SAMPLES * 2 * 4),
            )
        } catch (_: Exception) {
            null
        } ?: return null
        if (record.state != AudioRecord.STATE_INITIALIZED) {
            record.release()
            return null
        }
        return record to rate
    }

    private fun loop(record: AudioRecord, rate: Int, onFrame: (ShortArray) -> Unit) {
        val readSamples = if (rate == LinkClient.SAMPLE_RATE) LinkClient.FRAME_SAMPLES else rate / 50
        val buffer = ShortArray(readSamples)
        var carry = ShortArray(0)
        while (running) {
            val read = record.read(buffer, 0, buffer.size)
            if (read <= 0) continue
            val frame = if (rate == LinkClient.SAMPLE_RATE) {
                buffer.copyOf(read)
            } else {
                val resampled = resample(carry + buffer.copyOf(read), rate, LinkClient.SAMPLE_RATE)
                // Keep the unconsumed tail for the next round.
                val produced = (carry.size + read) * LinkClient.SAMPLE_RATE / rate
                carry = (carry + buffer.copyOf(read)).copyOfRange(produced, carry.size + read)
                resampled
            }
            if (frame.isNotEmpty()) onFrame(frame)
        }
    }

    companion object {
        /** Linear-interpolation resampler; the tail may be short. */
        internal fun resample(input: ShortArray, from: Int, to: Int): ShortArray {
            if (input.isEmpty() || from == to) return input
            val outLength = input.size * to / from
            val out = ShortArray(outLength)
            val step = from.toDouble() / to
            for (i in 0 until outLength) {
                val position = i * step
                val index = position.toInt()
                val fraction = position - index
                val a = input[min(index, input.size - 1)].toDouble()
                val b = input[min(index + 1, input.size - 1)].toDouble()
                out[i] = (a + (b - a) * fraction).toInt().toShort()
            }
            return out
        }
    }
}
