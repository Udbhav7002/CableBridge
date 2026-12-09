package com.fastfiles.io

import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer
import java.nio.channels.FileChannel
import java.nio.file.StandardOpenOption
import java.util.concurrent.ArrayBlockingQueue

/**
 * Reusable pool of 1 MB off-heap direct ByteBuffers and FileChannel helpers
 * to avoid JVM heap allocations and GC pauses during high-speed USB transfers.
 */
object DirectFileIo {
    const val BUFFER_SIZE = 1024 * 1024 // 1 MB
    private const val POOL_SIZE = 8

    private val pool = ArrayBlockingQueue<ByteBuffer>(POOL_SIZE).apply {
        repeat(POOL_SIZE) {
            offer(ByteBuffer.allocateDirect(BUFFER_SIZE))
        }
    }

    fun acquireBuffer(): ByteBuffer {
        val buf = pool.poll() ?: ByteBuffer.allocateDirect(BUFFER_SIZE)
        buf.clear()
        return buf
    }

    fun releaseBuffer(buf: ByteBuffer) {
        if (buf.isDirect && buf.capacity() == BUFFER_SIZE) {
            buf.clear()
            pool.offer(buf)
        }
    }

    inline fun <T> withBuffer(block: (ByteBuffer) -> T): T {
        val buf = acquireBuffer()
        return try {
            block(buf)
        } finally {
            releaseBuffer(buf)
        }
    }

    fun readRange(file: File, offset: Long, length: Int): ByteArray {
        if (!file.exists() || !file.isFile) return ByteArray(0)
        val fileLen = file.length()
        if (offset >= fileLen || length <= 0) return ByteArray(0)
        val toRead = minOf(length.toLong(), fileLen - offset).toInt()
        val out = ByteArray(toRead)
        RandomAccessFile(file, "r").use { raf ->
            raf.seek(offset)
            raf.readFully(out)
        }
        return out
    }

    fun copyFileTransferTo(src: File, dst: File) {
        dst.parentFile?.mkdirs()
        FileChannel.open(src.toPath(), StandardOpenOption.READ).use { inCh ->
            FileChannel.open(
                dst.toPath(),
                StandardOpenOption.CREATE,
                StandardOpenOption.WRITE,
                StandardOpenOption.TRUNCATE_EXISTING
            ).use { outCh ->
                var pos = 0L
                val size = inCh.size()
                while (pos < size) {
                    val transferred = inCh.transferTo(pos, minOf(BUFFER_SIZE.toLong(), size - pos), outCh)
                    if (transferred <= 0) break
                    pos += transferred
                }
            }
        }
        dst.setLastModified(src.lastModified())
    }
}
