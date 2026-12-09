package com.fastfiles.protocol

/**
 * Pure Kotlin XXH64 implementation (bit-for-bit compatible with standard xxHash64).
 */
object XxHash64 {
    private const val PRIME1 = -7046029288634856825L // 0x9E3779B185EBCA87UL
    private const val PRIME2 = -4417276706812531889L // 0xC2B2AE3D27D4EB4FUL
    private const val PRIME3 = 1609587929392839161L  // 0x165667B19E3779F9UL
    private const val PRIME4 = -8796714831421723037L // 0x85EBCA77C2B2AE63UL
    private const val PRIME5 = 2870177450012600261L  // 0x27D4EB2F165667C5UL

    fun hash(data: ByteArray, length: Int = data.size, seed: Long = 0L): Long {
        val state = StreamingState(seed)
        state.update(data, 0, length)
        return state.digest()
    }

    fun hashString(input: String, seed: Long = 0L): Long {
        val bytes = input.toByteArray(Charsets.UTF_8)
        return hash(bytes, bytes.size, seed)
    }

    class StreamingState(private val seed: Long = 0L) {
        private var v1 = seed + PRIME1 + PRIME2
        private var v2 = seed + PRIME2
        private var v3 = seed
        private var v4 = seed - PRIME1
        private var totalLen = 0L
        private val mem = ByteArray(32)
        private var memSize = 0

        fun update(input: ByteArray, offset: Int = 0, len: Int = input.size) {
            if (len <= 0) return
            totalLen += len
            var pos = offset
            val end = offset + len

            if (memSize + len < 32) {
                System.arraycopy(input, pos, mem, memSize, len)
                memSize += len
                return
            }

            if (memSize > 0) {
                val fill = 32 - memSize
                System.arraycopy(input, pos, mem, memSize, fill)
                v1 = round(v1, getLongLE(mem, 0))
                v2 = round(v2, getLongLE(mem, 8))
                v3 = round(v3, getLongLE(mem, 16))
                v4 = round(v4, getLongLE(mem, 24))
                pos += fill
                memSize = 0
            }

            while (pos + 32 <= end) {
                v1 = round(v1, getLongLE(input, pos))
                v2 = round(v2, getLongLE(input, pos + 8))
                v3 = round(v3, getLongLE(input, pos + 16))
                v4 = round(v4, getLongLE(input, pos + 24))
                pos += 32
            }

            if (pos < end) {
                val rem = end - pos
                System.arraycopy(input, pos, mem, 0, rem)
                memSize = rem
            }
        }

        fun digest(): Long {
            var h64: Long = if (totalLen >= 32) {
                var h = java.lang.Long.rotateLeft(v1, 1) +
                    java.lang.Long.rotateLeft(v2, 7) +
                    java.lang.Long.rotateLeft(v3, 12) +
                    java.lang.Long.rotateLeft(v4, 18)
                h = mergeRound(h, v1)
                h = mergeRound(h, v2)
                h = mergeRound(h, v3)
                h = mergeRound(h, v4)
                h
            } else {
                seed + PRIME5
            }

            h64 += totalLen

            var pos = 0
            while (pos + 8 <= memSize) {
                val k1 = round(0L, getLongLE(mem, pos))
                h64 = h64 xor k1
                h64 = java.lang.Long.rotateLeft(h64, 27) * PRIME1 + PRIME4
                pos += 8
            }

            if (pos + 4 <= memSize) {
                h64 = h64 xor ((getIntLE(mem, pos).toLong() and 0xFFFFFFFFL) * PRIME1)
                h64 = java.lang.Long.rotateLeft(h64, 23) * PRIME2 + PRIME3
                pos += 4
            }

            while (pos < memSize) {
                h64 = h64 xor ((mem[pos].toLong() and 0xFFL) * PRIME5)
                h64 = java.lang.Long.rotateLeft(h64, 11) * PRIME1
                pos++
            }

            h64 = h64 xor (h64 ushr 33)
            h64 *= PRIME2
            h64 = h64 xor (h64 ushr 29)
            h64 *= PRIME3
            h64 = h64 xor (h64 ushr 32)
            return h64
        }

        private fun round(acc: Long, input: Long): Long {
            var a = acc + input * PRIME2
            a = java.lang.Long.rotateLeft(a, 31)
            return a * PRIME1
        }

        private fun mergeRound(acc: Long, valLong: Long): Long {
            val k = round(0L, valLong)
            var a = acc xor k
            return a * PRIME1 + PRIME4
        }

        private fun getLongLE(b: ByteArray, i: Int): Long {
            return (b[i].toLong() and 0xFFL) or
                ((b[i + 1].toLong() and 0xFFL) shl 8) or
                ((b[i + 2].toLong() and 0xFFL) shl 16) or
                ((b[i + 3].toLong() and 0xFFL) shl 24) or
                ((b[i + 4].toLong() and 0xFFL) shl 32) or
                ((b[i + 5].toLong() and 0xFFL) shl 40) or
                ((b[i + 6].toLong() and 0xFFL) shl 48) or
                ((b[i + 7].toLong() and 0xFFL) shl 56)
        }

        private fun getIntLE(b: ByteArray, i: Int): Int {
            return (b[i].toInt() and 0xFF) or
                ((b[i + 1].toInt() and 0xFF) shl 8) or
                ((b[i + 2].toInt() and 0xFF) shl 16) or
                ((b[i + 3].toInt() and 0xFF) shl 24)
        }
    }
}
