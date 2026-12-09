package com.fastfiles.protocol

import java.io.EOFException
import java.io.InputStream
import java.io.OutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

object ProtocolConst {
    const val MAGIC: Byte = 0xFA.toByte()
    const val HEADER_SIZE = 8

    const val OP_PING: Byte = 0x00
    const val OP_GET_INFO: Byte = 0x01
    const val OP_LIST_DIR: Byte = 0x02
    const val OP_LIST_VIRTUAL: Byte = 0x03
    const val OP_GET_THUMB: Byte = 0x04
    const val OP_STREAM_RANGE: Byte = 0x05
    const val OP_BATCH_PULL: Byte = 0x10
    const val OP_BATCH_PUSH: Byte = 0x11
    const val OP_FILE_OPS: Byte = 0x20
    const val OP_FS_EVENTS: Byte = 0x30

    const val FLAG_RESPONSE: Int = 0x0001
    const val FLAG_ERROR: Int = 0x0002
    const val FLAG_END_OF_STREAM: Int = 0x0004
    const val FLAG_HEARTBEAT: Int = 0x0008
}

data class Frame(
    val opCode: Byte,
    val flags: Int,
    val payload: ByteArray
)

object BinaryCodec {
    private const val MAX_PAYLOAD_BYTES = 64 * 1024 * 1024 // 64 MB safety cap

    fun readFrame(input: InputStream): Frame? {
        val header = ByteArray(ProtocolConst.HEADER_SIZE)
        val firstRead = input.read(header, 0, 1)
        if (firstRead == -1) return null
        readFully(input, header, 1, ProtocolConst.HEADER_SIZE - 1)

        if (header[0] != ProtocolConst.MAGIC) {
            throw IllegalStateException("Invalid frame magic: 0x${(header[0].toInt() and 0xFF).toString(16)}")
        }

        val opCode = header[1]
        val flags = ((header[2].toInt() and 0xFF) shl 8) or (header[3].toInt() and 0xFF)
        val payloadLen = ((header[4].toInt() and 0xFF) shl 24) or
            ((header[5].toInt() and 0xFF) shl 16) or
            ((header[6].toInt() and 0xFF) shl 8) or
            (header[7].toInt() and 0xFF)

        if (payloadLen < 0 || payloadLen > MAX_PAYLOAD_BYTES) {
            throw IllegalStateException("Invalid payload length: $payloadLen")
        }

        val payload = ByteArray(payloadLen)
        if (payloadLen > 0) {
            readFully(input, payload, 0, payloadLen)
        }
        return Frame(opCode, flags, payload)
    }

    fun writeFrame(output: OutputStream, opCode: Byte, flags: Int, payload: ByteArray) {
        val header = encodeHeader(opCode, flags, payload.size)
        synchronized(output) {
            output.write(header)
            if (payload.isNotEmpty()) {
                output.write(payload)
            }
            output.flush()
        }
    }

    fun encodeHeader(opCode: Byte, flags: Int, payloadLen: Int): ByteArray {
        val buf = ByteBuffer.allocate(ProtocolConst.HEADER_SIZE).order(ByteOrder.BIG_ENDIAN)
        buf.put(ProtocolConst.MAGIC)
        buf.put(opCode)
        buf.putShort(flags.toShort())
        buf.putInt(payloadLen)
        return buf.array()
    }

    fun writeError(output: OutputStream, opCode: Byte, message: String) {
        val bytes = message.toByteArray(Charsets.UTF_8)
        writeFrame(output, opCode, ProtocolConst.FLAG_RESPONSE or ProtocolConst.FLAG_ERROR, bytes)
    }

    fun readFully(input: InputStream, buf: ByteArray, offset: Int, len: Int) {
        var read = 0
        while (read < len) {
            val n = input.read(buf, offset + read, len - read)
            if (n < 0) throw EOFException("Unexpected EOF while reading frame")
            read += n
        }
    }
}
