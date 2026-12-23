package com.safimic.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.DataInputStream

/** Pure JVM tests for the wire helpers, pairing parser and level math. */
class LinkTest {
    private val fingerprint = "ab".repeat(32)

    @Test
    fun pairingUriRoundTrips() {
        val pairing = Pairing("192.168.1.24", 47820, fingerprint, "dG9rZW4", "Yassin PC")
        val parsed = Pairing.parse(pairing.toUri())
        assertEquals(pairing, parsed)
    }

    @Test
    fun pairingWithArabicNameAndSpecialChars() {
        val pairing = Pairing("fe80::1", 1, fingerprint, "abc-_", "مكتب ياسين & co")
        assertEquals(pairing, Pairing.parse(pairing.toUri()))
    }

    @Test
    fun pairingRejectsInvalidCodes() {
        assertNull(Pairing.parse("https://example.com"))
        assertNull(Pairing.parse("safimic://pair?v=1&host=h&port=0&fp=$fingerprint&token=t"))
        assertNull(Pairing.parse("safimic://pair?v=1&host=h&port=1&fp=xyz&token=t"))
        assertNull(Pairing.parse("safimic://pair?v=1&host=h&port=1&fp=$fingerprint"))
        assertNull(Pairing.parse("safimic://pair?v=2&host=h&port=1&fp=$fingerprint&token=t"))
        assertNotNull(
            Pairing.parse("safimic://pair?host=h&port=1&fp=$fingerprint&token=t")
        )
    }

    @Test
    fun displayAddress() {
        val pairing = Pairing("192.168.1.24", 47820, fingerprint, "t", "pc")
        assertEquals("192.168.1.24:47820", pairing.displayAddress(false))
        assertEquals("127.0.0.1:47820", pairing.displayAddress(true))
    }

    @Test
    fun uint32RoundTrips() {
        for (value in intArrayOf(0, 1, 255, 65536, Int.MAX_VALUE)) {
            val bytes = LinkClient.uint32(value)
            val read = LinkClient.readUint32(DataInputStream(ByteArrayInputStream(bytes)))
            assertEquals(value, read)
        }
    }

    @Test
    fun sha256MatchesTheRustFingerprint() {
        // SHA-256("abc"), the same vector as the Rust test.
        assertEquals(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            LinkClient.sha256Hex("abc".toByteArray()),
        )
    }

    @Test
    fun jsonEscaping() {
        assertEquals("a\\\"b\\\\c", LinkClient.jsonEscape("a\"b\\c"))
        assertEquals("\\n\\t", LinkClient.jsonEscape("\n\t"))
        assertTrue(LinkClient.jsonEscape("بكسل").contains("بكسل"))
    }

    @Test
    fun levelMapping() {
        assertEquals(0f, LinkClient.levelOf(ShortArray(0)))
        assertEquals(0f, LinkClient.levelOf(ShortArray(960)), 0.001f)
        val loud = ShortArray(960) { Short.MAX_VALUE }
        assertEquals(1f, LinkClient.levelOf(loud), 0.001f)
        assertEquals(-60f, LinkClient.peakDbOf(ShortArray(960)), 0.001f)
        assertTrue(LinkClient.peakDbOf(loud) > -1f)
    }

    @Test
    fun resamplerKeepsLengthAndRange() {
        val input = ShortArray(882) { (it * 30).toShort() }
        val out = MicCapture.resample(input, 44100, 48000)
        assertEquals(960, out.size)
        assertTrue(out.all { it >= 0 })
        val same = MicCapture.resample(input, 48000, 48000)
        assertEquals(input.size, same.size)
    }
}
