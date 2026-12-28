package com.safimic.app

import android.content.Context
import java.io.File
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/**
 * Small structured log with size-based rotation. No analytics, no network.
 */
object AppLog {
    private const val FILE_NAME = "safimic.log"
    private const val OLD_NAME = "safimic.log.1"
    private const val MAX_BYTES = 256 * 1024L
    private val lock = Any()

    fun i(context: Context, tag: String, message: String) = write(context, "INFO", tag, message)
    fun w(context: Context, tag: String, message: String) = write(context, "WARN", tag, message)
    fun e(context: Context, tag: String, message: String, err: Throwable? = null) {
        val detail = if (err == null) message else "$message: ${err.javaClass.simpleName}: ${err.message}"
        write(context, "ERROR", tag, detail)
    }

    fun write(context: Context, level: String, tag: String, message: String) {
        val ts = timestamp()
        val line = "$ts $level $tag: ${message.replace('\n', ' ')}\n"
        synchronized(lock) {
            try {
                val dir = context.filesDir ?: return
                val file = File(dir, FILE_NAME)
                if (file.exists() && file.length() > MAX_BYTES) {
                    val old = File(dir, OLD_NAME)
                    if (old.exists()) old.delete()
                    file.renameTo(old)
                }
                file.appendText(line)
            } catch (_: Exception) {
                // logging must never crash the app
            }
        }
    }

    fun read(context: Context): String {
        synchronized(lock) {
            return try {
                val dir = context.filesDir ?: return ""
                val old = File(dir, OLD_NAME)
                val current = File(dir, FILE_NAME)
                val sb = StringBuilder()
                if (old.exists()) sb.append(old.readText())
                if (current.exists()) sb.append(current.readText())
                sb.toString()
            } catch (_: Exception) {
                ""
            }
        }
    }

    fun fileForShare(context: Context): File? {
        synchronized(lock) {
            return try {
                val dir = context.filesDir ?: return null
                val out = File(dir, "safimic-diagnostics-log.txt")
                out.writeText(read(context).ifEmpty { "(no logs)\n" })
                out
            } catch (_: Exception) {
                null
            }
        }
    }

    fun timestamp(): String {
        val fmt = SimpleDateFormat("yyyy-MM-dd'T'HH:mm:ss'Z'", Locale.US)
        fmt.timeZone = TimeZone.getTimeZone("UTC")
        return fmt.format(Date())
    }
}
