package com.fastfiles.protocol

import com.fastfiles.fs.CleanTreeFilter
import com.fastfiles.fs.PathGuard
import com.fastfiles.media.DiskThumbCache
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files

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
        val emptyHash = XxHash64.hash(ByteArray(0))
        assertEquals("ef46db3751d8e999", java.lang.Long.toUnsignedString(emptyHash, 16))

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

    @Test
    fun batchPullChunksFilesLargerThan4Mb() {
        assertFalse(BatchStreamer.shouldStreamInChunks(1024L))
        assertFalse(BatchStreamer.shouldStreamInChunks(BatchStreamer.SINGLE_FRAME_THRESHOLD))
        assertTrue(BatchStreamer.shouldStreamInChunks(BatchStreamer.SINGLE_FRAME_THRESHOLD + 1L))
        // Regression test for the old 64 MB - 2 GB failure window
        assertTrue(BatchStreamer.shouldStreamInChunks(100L * 1024L * 1024L))
        assertTrue(BatchStreamer.shouldStreamInChunks(5L * 1024L * 1024L * 1024L))
    }

    @Test
    fun atomicReplacePreservesOrUpdatesContentSafely() {
        val tmpDir = Files.createTempDirectory("cb_atomic").toFile()
        try {
            val dest = File(tmpDir, "video.mp4")
            val part = File(tmpDir, ".video.mp4.part")
            dest.writeText("old-data")
            part.writeText("new-verified-data")

            BatchStreamer.atomicReplace(part, dest)
            assertTrue(dest.exists())
            assertFalse(part.exists())
            assertEquals("new-verified-data", dest.readText())
        } finally {
            tmpDir.deleteRecursively()
        }
    }

    @Test
    fun pathGuardBlocksTraversalAndInvalidNames() {
        val root = Files.createTempDirectory("cb_root").toFile()
        try {
            val inside = PathGuard.resolveInsideRoot(File(root, "DCIM/photo.jpg").path, root, allowRoot = false)
            assertTrue(inside.path.startsWith(root.canonicalPath))

            var blocked = false
            try {
                PathGuard.resolveInsideRoot(File(root, "../secret.txt").path, root, allowRoot = false)
            } catch (_: SecurityException) {
                blocked = true
            }
            assertTrue("Traversal outside root must throw SecurityException", blocked)

            assertEquals("valid_name.jpg", PathGuard.validateSingleName("valid_name.jpg"))
            listOf("", "..", ".", "a/b", "a\\b").forEach { bad ->
                var threw = false
                try {
                    PathGuard.validateSingleName(bad)
                } catch (_: IllegalArgumentException) {
                    threw = true
                }
                assertTrue("Expected failure for invalid name '$bad'", threw)
            }
        } finally {
            root.deleteRecursively()
        }
    }

    @Test
    fun diskThumbCacheSanitizesTraversalKeys() {
        val sanitized = DiskThumbCache.sanitizeKey("../../etc/passwd")
        assertFalse(sanitized.contains("/"))
        assertFalse(sanitized.startsWith("."))
    }
}
