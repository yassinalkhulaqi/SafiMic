package com.safimic.app

import android.content.Context

/**
 * Everything the phone needs to reach and authenticate the desktop.
 *
 * Mirrors `crates/safimic-net/src/pairing.rs`: a `safimic://pair?...` URI with
 * the desktop address, the SHA-256 fingerprint of its TLS certificate and the
 * shared token.
 */
data class Pairing(
    val host: String,
    val port: Int,
    val fingerprint: String,
    val token: String,
    val name: String,
) {
    /** Address used in USB mode (`adb reverse` forwards the port to localhost). */
    fun usbHost(): String = "127.0.0.1"

    fun toUri(): String = buildString {
        append("safimic://pair?v=1")
        append("&host=").append(percentEncode(host))
        append("&port=").append(port)
        append("&fp=").append(fingerprint)
        append("&token=").append(percentEncode(token))
        append("&name=").append(percentEncode(name))
    }

    companion object {
        private const val PREFS = "safimic"
        private const val KEY = "pairing"

        /** Parses a scanned or pasted URI; returns null when it is not valid. */
        fun parse(uri: String): Pairing? {
            val rest = when {
                uri.startsWith("safimic://pair?") -> uri.removePrefix("safimic://pair?")
                uri.startsWith("safimic://pair/?") -> uri.removePrefix("safimic://pair/?")
                else -> return null
            }
            val values = HashMap<String, String>()
            for (part in rest.split('&')) {
                val index = part.indexOf('=')
                val key = if (index < 0) part else part.substring(0, index)
                val value = if (index < 0) "" else percentDecode(part.substring(index + 1))
                values[key] = value
            }
            val version = values["v"]
            if (version != null && version != "1") return null
            val host = values["host"]?.takeIf { it.isNotEmpty() } ?: return null
            val port = values["port"]?.toIntOrNull()?.takeIf { it in 1..65535 } ?: return null
            val fp = values["fp"]?.lowercase()?.takeIf { isFingerprint(it) } ?: return null
            val token = values["token"]?.takeIf { it.isNotEmpty() } ?: return null
            return Pairing(host, port, fp, token, values["name"] ?: "")
        }

        private fun isFingerprint(text: String) =
            text.length == 64 && text.all { it.isDigit() || it in 'a'..'f' }

        fun load(context: Context): Pairing? {
            val text = prefs(context).getString(KEY, null) ?: return null
            return parse(text)
        }

        fun save(context: Context, pairing: Pairing) {
            prefs(context).edit().putString(KEY, pairing.toUri()).apply()
        }

        fun clear(context: Context) {
            prefs(context).edit().remove(KEY).apply()
        }

        private fun prefs(context: Context) =
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)

        internal fun percentEncode(text: String): String {
            val out = StringBuilder()
            for (byte in text.toByteArray(Charsets.UTF_8)) {
                val c = byte.toInt() and 0xff
                val unreserved = (c in 'A'.code..'Z'.code) || (c in 'a'.code..'z'.code) ||
                    (c in '0'.code..'9'.code) || c == '-'.code || c == '_'.code ||
                    c == '.'.code || c == '~'.code || c == ':'.code || c == '@'.code
                if (unreserved) out.append(c.toChar())
                else out.append('%').append(String.format("%02X", c))
            }
            return out.toString()
        }

        internal fun percentDecode(text: String): String {
            val out = java.io.ByteArrayOutputStream()
            var i = 0
            while (i < text.length) {
                val c = text[i]
                if (c == '%' && i + 2 < text.length) {
                    val value = text.substring(i + 1, i + 3).toIntOrNull(16)
                    if (value != null) {
                        out.write(value)
                        i += 3
                        continue
                    }
                }
                val literal = if (c == '+') " " else c.toString()
                out.write(literal.toByteArray(Charsets.UTF_8))
                i++
            }
            return out.toString("UTF-8")
        }
    }
}

/** The address shown in the UI (`192.168.1.5:47820`). */
fun Pairing.displayAddress(usb: Boolean): String = "${if (usb) usbHost() else host}:$port"
