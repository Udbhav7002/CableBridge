package com.fastfiles.protocol

import com.fastfiles.fs.CleanTreeFilter
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File

class ProtocolAndFilterTest {

    @Test
    fun frameRoundTripMatchesHeaderSpec() {
        val out = ByteArrayOutputStream()
        val payload = "hello-usb".toByteArray(Charsets.UTF_8)
        BinaryCodec.writeFrame(out, ProtocolConst.OP_LIST_DIR, ProtocolConst.FLAG_RESPONSE, payload)

        val bytes = out.toByteArray()
        assertEquals(ProtocolConst.HEADER_SIZE + payload.size, bytes.size)
        assertEquals(ProtocolConst.MAGIC, bytes[0])
        assertEquals(ProtocolConst.OP_LIST_DIR, bytes[1])

        val decoded = BinaryCodec.readFrame(ByteArrayInputStream(bytes))
        assertNotNull(decoded)
        assertEquals(ProtocolConst.OP_LIST_DIR, decoded!!.opCode)
        assertEquals(ProtocolConst.FLAG_RESPONSE, decoded.flags)
        assertArrayEquals(payload, decoded.payload)
    }

    @Test
    fun xxHash64MatchesKnownReferenceVectors() {
        // Empty string XXH64(seed=0) == 0xEF46DB3751D8E999UL
        val emptyHash = XxHash64.hash(ByteArray(0))
        assertEquals("ef46db3751d8e999", java.lang.Long.toUnsignedString(emptyHash, 16))

        // "abc" XXH64(seed=0) == 0x44BC2CF5AD770999UL
        val abcHash = XxHash64.hashString("abc")
        assertEquals("44bc2cf5ad770999", java.lang.Long.toUnsignedString(abcHash, 16))
    }

    @Test
    fun cleanTreeFilterHidesDotFilesAndSystemDirs() {
        val root = "/storage/emulated/0"
        assertTrue(CleanTreeFilter.shouldHide(File("$root/.nomedia"), root, showHidden = false))
        assertTrue(CleanTreeFilter.shouldHide(File("$root/Android/data"), root, showHidden = false))
        assertTrue(CleanTreeFilter.shouldHide(File("$root/Android/obb/com.game"), root, showHidden = false))
        assertFalse(CleanTreeFilter.shouldHide(File("$root/DCIM/Camera"), root, showHidden = false))
        assertFalse(CleanTreeFilter.shouldHide(File("$root/.nomedia"), root, showHidden = true))
    }
}
