package org.surroundead.android.probe

import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounded decoder for UE4.25+ / Pak v11 bit-packed FPakEntry index records.
 * Metadata only: it never reads payloads or invokes compression codecs.
 */
object PakEncodedEntryProbe {
    private const val MAX_RECORDS = 300_000
    private const val MAX_BLOCKS_PER_ENTRY = 65_535

    data class Entry(
        val path: String,
        val offset: Long,
        val compressedSize: Long,
        val uncompressedSize: Long,
        val compressionMethod: String,
        val encrypted: Boolean,
        val compressionBlockCount: Int,
        val compressionBlockSize: Long
    )

    data class Result(val entries: List<Entry>, val rejected: Int, val samples: List<Entry>)

    private class Cursor(private val bytes: ByteArray, start: Int) {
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
            position += 8
            require(value >= 0L) { "Unsigned 64-bit value exceeds supported signed range." }
            return value
        }
    }

    /** Offsets are relative to the encoded-entry byte array in the primary index. */
    fun decode(
        encodedEntries: ByteArray,
        locations: List<PakDirectoryIndexProbe.Location>,
        compressionMethods: List<String>
    ): Result {
        require(locations.size <= MAX_RECORDS) { "Directory index exceeds decoder record limit." }
        val decoded = ArrayList<Entry>(locations.size)
        val seenOffsets = HashSet<Int>(locations.size)
        var rejected = 0

        for (location in locations) {
            try {
                require(location.encodedOffset >= 0 && location.encodedOffset < encodedEntries.size)
                require(seenOffsets.add(location.encodedOffset)) { "Duplicate encoded-entry offset." }
                val cursor = Cursor(encodedEntries, location.encodedOffset)
                val flags = cursor.u32()
                val offset32 = (flags and (1L shl 31)) != 0L
                val uncompressed32 = (flags and (1L shl 30)) != 0L
                val size32 = (flags and (1L shl 29)) != 0L
                val methodIndex = ((flags ushr 23) and 0x3f).toInt()
                val encrypted = (flags and (1L shl 22)) != 0L
                val blockCount = ((flags ushr 6) and 0xffff).toInt()
                require(blockCount <= MAX_BLOCKS_PER_ENTRY)

                val blockSizeCode = (flags and 0x3f).toInt()
                val blockSize = if (blockSizeCode == 0x3f) cursor.u32()
                    else blockSizeCode.toLong() shl 11

                val offset = if (offset32) cursor.u32() else cursor.u64()
                val uncompressedSize = if (uncompressed32) cursor.u32() else cursor.u64()
                val compressedSize = if (methodIndex == 0) uncompressedSize
                    else if (size32) cursor.u32() else cursor.u64()

                require(offset <= Long.MAX_VALUE - compressedSize)
                require(methodIndex == 0 || methodIndex <= compressionMethods.size)
                require(blockCount == 0 || (blockSize > 0L && blockSize <= 64L * 1024L * 1024L))

                if (blockCount > 0 && (blockCount > 1 || encrypted)) {
                    var totalCompressedBlocks = 0L
                    repeat(blockCount) {
                        val blockLength = cursor.u32()
                        require(blockLength > 0L)
                        totalCompressedBlocks = Math.addExact(totalCompressedBlocks, blockLength)
                    }
                    require(totalCompressedBlocks <= compressedSize)
                }

                val method = if (methodIndex == 0) "Sin compresión"
                    else compressionMethods[methodIndex - 1]
                decoded.add(Entry(location.path, offset, compressedSize, uncompressedSize,
                    method, encrypted, blockCount, blockSize))
            } catch (_: Exception) {
                rejected++
            }
        }
        return Result(decoded, rejected, decoded.take(12))
    }
}
