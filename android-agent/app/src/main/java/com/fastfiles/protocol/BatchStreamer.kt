package com.fastfiles.protocol

import com.fastfiles.io.DirectFileIo
import com.fastfiles.io.FileOpsHandler
import org.msgpack.core.MessagePack
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.channels.FileChannel
import java.nio.file.StandardOpenOption

data class PullItem(val path: String, val resumeOffset: Long)
data class PushItem(val destPath: String, val size: Long, val mtimeMs: Long)

/**
 * Handles continuous framed streaming for BATCH_PULL and BATCH_PUSH
 * using 1 MB direct off-heap ByteBuffers and xxHash64 integrity verification.
 */
class BatchStreamer(
    private val fileOpsHandler: FileOpsHandler,
    private val onTransferStateChanged: (active: Boolean) -> Unit
) {

    fun handleBatchPull(payload: ByteArray, output: OutputStream) {
        val items = decodePullItems(payload)
        onTransferStateChanged(true)
        try {
            val chunkBuf = ByteArray(DirectFileIo.BUFFER_SIZE)
            DirectFileIo.withBuffer { directBuf ->
                for ((index, item) in items.withIndex()) {
                    val file = File(item.path)
                    if (!file.exists() || !file.isFile) {
                        BinaryCodec.writeError(output, ProtocolConst.OP_BATCH_PULL, "Missing file: ${item.path}")
                        continue
                    }

                    val totalLen = file.length()
                    val startOffset = item.resumeOffset.coerceIn(0L, totalLen)
                    val remaining = totalLen - startOffset
                    val mtimeMs = file.lastModified()
                    val hasher = XxHash64.StreamingState(0L)

                    // Stream file in chunks: [u32 index][u64 totalLen][i64 mtimeMs][raw bytes][u64 xxhash64]
                    // First frame header announces the item payload size: 4 + 8 + 8 + remaining + 8
                    val itemFrameLen = 28L + remaining
                    if (itemFrameLen > Int.MAX_VALUE) {
                        // Stream in 1MB sub-frames for >2GB files
                        streamLargePullItem(index, file, startOffset, totalLen, mtimeMs, directBuf, chunkBuf, output)
                    } else {
                        val header = BinaryCodec.encodeHeader(
                            ProtocolConst.OP_BATCH_PULL,
                            ProtocolConst.FLAG_RESPONSE,
                            itemFrameLen.toInt()
                        )
                        val meta = ByteBuffer.allocate(20).order(ByteOrder.BIG_ENDIAN)
                        meta.putInt(index)
                        meta.putLong(totalLen)
                        meta.putLong(mtimeMs)

                        synchronized(output) {
                            output.write(header)
                            output.write(meta.array())

                            FileChannel.open(file.toPath(), StandardOpenOption.READ).use { ch ->
                                ch.position(startOffset)
                                var left = remaining
                                while (left > 0) {
                                    directBuf.clear()
                                    if (left < directBuf.capacity()) {
                                        directBuf.limit(left.toInt())
                                    }
                                    val n = ch.read(directBuf)
                                    if (n <= 0) break
                                    directBuf.flip()
                                    directBuf.get(chunkBuf, 0, n)
                                    hasher.update(chunkBuf, 0, n)
                                    output.write(chunkBuf, 0, n)
                                    left -= n
                                }
                            }

                            val digestBuf = ByteBuffer.allocate(8).order(ByteOrder.BIG_ENDIAN)
                            digestBuf.putLong(hasher.digest())
                            output.write(digestBuf.array())
                            output.flush()
                        }
                    }
                }
            }
            // End-of-stream marker
            BinaryCodec.writeFrame(
                output,
                ProtocolConst.OP_BATCH_PULL,
                ProtocolConst.FLAG_RESPONSE or ProtocolConst.FLAG_END_OF_STREAM,
                ByteArray(0)
            )
        } finally {
            onTransferStateChanged(false)
        }
    }

    private fun streamLargePullItem(
        index: Int,
        file: File,
        startOffset: Long,
        totalLen: Long,
        mtimeMs: Long,
        directBuf: ByteBuffer,
        chunkBuf: ByteArray,
        output: OutputStream
    ) {
        val hasher = XxHash64.StreamingState(0L)
        val meta = ByteBuffer.allocate(20).order(ByteOrder.BIG_ENDIAN)
        meta.putInt(index)
        meta.putLong(totalLen)
        meta.putLong(mtimeMs)
        BinaryCodec.writeFrame(output, ProtocolConst.OP_BATCH_PULL, ProtocolConst.FLAG_RESPONSE, meta.array())

        FileChannel.open(file.toPath(), StandardOpenOption.READ).use { ch ->
            ch.position(startOffset)
            var left = totalLen - startOffset
            while (left > 0) {
                directBuf.clear()
                if (left < directBuf.capacity()) {
                    directBuf.limit(left.toInt())
                }
                val n = ch.read(directBuf)
                if (n <= 0) break
                directBuf.flip()
                directBuf.get(chunkBuf, 0, n)
                hasher.update(chunkBuf, 0, n)

                val hdr = BinaryCodec.encodeHeader(ProtocolConst.OP_BATCH_PULL, ProtocolConst.FLAG_RESPONSE, n)
                synchronized(output) {
                    output.write(hdr)
                    output.write(chunkBuf, 0, n)
                }
                left -= n
            }
        }

        val digestBuf = ByteBuffer.allocate(8).order(ByteOrder.BIG_ENDIAN)
        digestBuf.putLong(hasher.digest())
        BinaryCodec.writeFrame(output, ProtocolConst.OP_BATCH_PULL, ProtocolConst.FLAG_RESPONSE, digestBuf.array())
    }

    fun handleBatchPush(manifestPayload: ByteArray, input: InputStream, output: OutputStream) {
        val items = decodePushItems(manifestPayload)
        val completedPaths = mutableListOf<String>()
        onTransferStateChanged(true)

        try {
            DirectFileIo.withBuffer { directBuf ->
                for ((index, item) in items.withIndex()) {
                    val destFile = File(item.destPath)
                    destFile.parentFile?.mkdirs()
                    val partFile = File(destFile.parentFile, ".${destFile.name}.part")

                    var remaining = item.size
                    val hasher = XxHash64.StreamingState(0L)
                    var expectedHash = 0L
                    var failedError: String? = null

                    try {
                        FileChannel.open(
                            partFile.toPath(),
                            StandardOpenOption.CREATE,
                            StandardOpenOption.WRITE,
                            StandardOpenOption.TRUNCATE_EXISTING
                        ).use { outCh ->
                            while (remaining > 0) {
                                val frame = BinaryCodec.readFrame(input)
                                    ?: throw IllegalStateException("Stream closed during BATCH_PUSH")
                                if (frame.opCode != ProtocolConst.OP_BATCH_PUSH) {
                                    throw IllegalStateException("Unexpected opcode ${frame.opCode} in BATCH_PUSH")
                                }
                                val chunk = frame.payload
                                hasher.update(chunk, 0, chunk.size)

                                var offset = 0
                                while (offset < chunk.size) {
                                    directBuf.clear()
                                    val sliceLen = minOf(directBuf.capacity(), chunk.size - offset)
                                    directBuf.put(chunk, offset, sliceLen)
                                    directBuf.flip()
                                    while (directBuf.hasRemaining()) {
                                        outCh.write(directBuf)
                                    }
                                    offset += sliceLen
                                }
                                remaining -= chunk.size
                            }
                            outCh.force(true)
                        }

                        // Read trailing 8-byte xxHash64 frame
                        val hashFrame = BinaryCodec.readFrame(input)
                            ?: throw IllegalStateException("Missing xxHash64 trailer")
                        if (hashFrame.payload.size != 8) {
                            throw IllegalStateException("Invalid xxHash64 trailer size: ${hashFrame.payload.size}")
                        }
                        expectedHash = ByteBuffer.wrap(hashFrame.payload).order(ByteOrder.BIG_ENDIAN).long
                        val actualHash = hasher.digest()

                        if (actualHash != expectedHash) {
                            partFile.delete()
                            failedError = "xxHash64 mismatch: expected=$expectedHash actual=$actualHash"
                        } else {
                            if (destFile.exists()) destFile.delete()
                            if (!partFile.renameTo(destFile)) {
                                throw IllegalStateException("Failed to rename .part to ${destFile.name}")
                            }
                            if (item.mtimeMs > 0) {
                                destFile.setLastModified(item.mtimeMs)
                            }
                            completedPaths.add(destFile.absolutePath)
                        }
                    } catch (e: Exception) {
                        partFile.delete()
                        failedError = e.message ?: e.javaClass.simpleName
                    }

                    val ackPayload = encodePushAck(
                        index = index,
                        status = if (failedError == null) 0 else 1,
                        verifiedSize = if (failedError == null) item.size else 0L,
                        xxhash64 = expectedHash,
                        error = failedError
                    )
                    BinaryCodec.writeFrame(output, ProtocolConst.OP_BATCH_PUSH, ProtocolConst.FLAG_RESPONSE, ackPayload)
                }
            }

            if (completedPaths.isNotEmpty()) {
                fileOpsHandler.triggerBatchMediaScan(completedPaths)
            }

            BinaryCodec.writeFrame(
                output,
                ProtocolConst.OP_BATCH_PUSH,
                ProtocolConst.FLAG_RESPONSE or ProtocolConst.FLAG_END_OF_STREAM,
                ByteArray(0)
            )
        } finally {
            onTransferStateChanged(false)
        }
    }

    private fun decodePullItems(payload: ByteArray): List<PullItem> {
        val unpacker = MessagePack.newDefaultUnpacker(payload)
        val result = mutableListOf<PullItem>()
        val mapSize = unpacker.unpackMapHeader()
        repeat(mapSize) {
            when (unpacker.unpackString()) {
                "items" -> {
                    val count = unpacker.unpackArrayHeader()
                    repeat(count) {
                        var path = ""
                        var resumeOffset = 0L
                        val itemFields = unpacker.unpackMapHeader()
                        repeat(itemFields) {
                            when (unpacker.unpackString()) {
                                "path" -> path = unpacker.unpackString()
                                "resumeOffset" -> resumeOffset = unpacker.unpackLong()
                                else -> unpacker.skipValue()
                            }
                        }
                        result.add(PullItem(path, resumeOffset))
                    }
                }
                else -> unpacker.skipValue()
            }
        }
        return result
    }

    private fun decodePushItems(payload: ByteArray): List<PushItem> {
        val unpacker = MessagePack.newDefaultUnpacker(payload)
        val result = mutableListOf<PushItem>()
        val mapSize = unpacker.unpackMapHeader()
        repeat(mapSize) {
            when (unpacker.unpackString()) {
                "items" -> {
                    val count = unpacker.unpackArrayHeader()
                    repeat(count) {
                        var destPath = ""
                        var size = 0L
                        var mtimeMs = 0L
                        val itemFields = unpacker.unpackMapHeader()
                        repeat(itemFields) {
                            when (unpacker.unpackString()) {
                                "destPath" -> destPath = unpacker.unpackString()
                                "size" -> size = unpacker.unpackLong()
                                "mtimeMs" -> mtimeMs = unpacker.unpackLong()
                                else -> unpacker.skipValue()
                            }
                        }
                        result.add(PushItem(destPath, size, mtimeMs))
                    }
                }
                else -> unpacker.skipValue()
            }
        }
        return result
    }

    private fun encodePushAck(
        index: Int,
        status: Int,
        verifiedSize: Long,
        xxhash64: Long,
        error: String?
    ): ByteArray {
        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packMapHeader(5)
        packer.packString("index").packInt(index)
        packer.packString("status").packInt(status)
        packer.packString("verifiedSize").packLong(verifiedSize)
        packer.packString("xxhash64").packLong(xxhash64)
        packer.packString("error")
        if (error == null) packer.packNil() else packer.packString(error)
        packer.close()
        return out.toByteArray()
    }
}
