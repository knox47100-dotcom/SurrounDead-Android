package org.surroundead.android.probe

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounded decoder for the bit-packed FPakEntry records in a classic Unreal Pak v11
 * primary index. This reads metadata only; it never reads payload bytes.
 */
object PakEncodedEntryProbe {
    const val MAX_COMPRESSED_BLOCKS = 65_535
    const val MAX_BLOCK_SIZE = 256 * 1024 * 1024

    data class Result(
        val offset: Long,
        val uncompressedSize: Long,
        val storedSize: Long,
        val compressionMethodIndex: Int,
        val encrypted: Boolean,
        val compressionBlockSize: Int,
        val compressedBlockCount: Int,
        val compressedBlockSizes: List<Long>,
        val bytesConsumed: Int
    )

    private class Reader(private val bytes: ByteArray, start: Int) {
        var position: Int = start
            private set

        fun u32(): Long {
            require(position >= 0 && position <= bytes.size - 4)
            val value = ByteBuffer.wrap(bytes, position, 4).slice()
                .order(ByteOrder.LITTLE_ENDIAN).int.toLong() and 0xffff_ffffL
            position += 4
            return value
        }

        fun u64(): Long {
            require(position >= 0 && position <= bytes.size - 8)
            val value = ByteBuffer.wrap(bytes, position, 8).slice()
                .order(ByteOrder.LITTLE_ENDIAN).long
            require(value >= 0L) { "Unsigned 64-bit value exceeds supported signed range." }
            position += 8
            return value
        }

        fun remaining() = bytes.size - position
    }

    /**
     * Decodes exactly one record at [entryOffset] in the primary index encoded-entry blob.
     * [compressionMethodCount] is the number of named methods serialized in the Pak footer;
     * index zero is the implicit uncompressed method.
     */
    fun parse(
        encodedEntries: ByteArray,
        entryOffset: Int,
        compressionMethodCount: Int,
        expectedArchiveSize: Long? = null
    ): Result? {
        if (encodedEntries.isEmpty() || entryOffset < 0 || entryOffset > encodedEntries.size - 4) return null
        if (compressionMethodCount !in 0..5 || expectedArchiveSize != null && expectedArchiveSize < 0L) return null
        return try {
            val reader = Reader(encodedEntries, entryOffset)
            val flags = reader.u32().toInt()
            val offset32 = (flags ushr 31) and 1 != 0
            val uncompressed32 = (flags ushr 30) and 1 != 0
            val stored32 = (flags ushr 29) and 1 != 0
            val method = (flags ushr 23) and 0x3f
            val encrypted = (flags ushr 22) and 1 != 0
            val blockCount = (flags ushr 6) and 0xffff
            val blockSizeCode = flags and 0x3f

            require(method in 0..compressionMethodCount)
            require(blockCount <= MAX_COMPRESSED_BLOCKS)
            var blockSize = if (blockSizeCode == 0x3f) {
                val explicit = reader.u32()
                require(explicit in 1..MAX_BLOCK_SIZE.toLong())
                explicit.toInt()
            } else {
                blockSizeCode * 2048
            }

            val offset = if (offset32) reader.u32() else reader.u64()
            val uncompressedSize = if (uncompressed32) reader.u32() else reader.u64()
            val storedSize = if (method == 0) uncompressedSize
                else if (stored32) reader.u32() else reader.u64()

            require(uncompressedSize > 0L)
            require(storedSize > 0L)
            require(offset >= 0L)
            if (expectedArchiveSize != null) {
                require(offset < expectedArchiveSize)
                require(storedSize <= expectedArchiveSize - offset)
            }

            val blockSizes = ArrayList<Long>()
            if (blockCount > 0 && (blockCount > 1 || encrypted)) {
                repeat(blockCount) {
                    val size = reader.u32()
                    require(size > 0L)
                    blockSizes.add(size)
                }
                require(blockSizes.fold(0L) { sum, value -> Math.addExact(sum, value) } == storedSize)
            }

            if (method == 0) {
                // The implicit uncompressed method has no compression-block size field.
                // Reject non-zero block-size bits instead of silently normalizing them.
                require(blockCount == 0 && !encrypted && blockSizeCode == 0)
                blockSize = 0
            } else {
                require(blockCount > 0)
                require(blockSize > 0)
                val roundedSize = Math.addExact(uncompressedSize, blockSize.toLong() - 1L)
                val expectedBlocks = roundedSize / blockSize.toLong()
                require(expectedBlocks == blockCount.toLong())
            }

            Result(offset, uncompressedSize, storedSize, method, encrypted, blockSize,
                blockCount, blockSizes, reader.position - entryOffset)
        } catch (_: Exception) {
            null
        }
    }
}
