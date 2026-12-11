package org.surroundead.android

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.*
import org.junit.Test
import org.surroundead.android.probe.PakEncodedEntryProbe

class PakEncodedEntryProbeTest {
    private fun u32(out: ByteArrayOutputStream, value: Long) {
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(value.toInt()).array())
    }

    private fun flags(
        offset32: Boolean = true,
        uncompressed32: Boolean = true,
        stored32: Boolean = true,
        method: Int = 1,
        encrypted: Boolean = false,
        blocks: Int = 1,
        blockSizeCode: Int = 32
    ): Long =
        (if (offset32) 1L shl 31 else 0L) or
        (if (uncompressed32) 1L shl 30 else 0L) or
        (if (stored32) 1L shl 29 else 0L) or
        (method.toLong() shl 23) or
        (if (encrypted) 1L shl 22 else 0L) or
        (blocks.toLong() shl 6) or blockSizeCode.toLong()

    @Test fun decodesBoundedSingleBlockCompressedEntry() {
        val out = ByteArrayOutputStream()
        u32(out, flags())
        u32(out, 100)
        u32(out, 65536)
        u32(out, 7000)
        val bytes = out.toByteArray()
        val parsed = PakEncodedEntryProbe.parse(bytes, 0, compressionMethodCount = 2, expectedArchiveSize = 1_000_000)
        assertNotNull(parsed)
        assertEquals(100L, parsed!!.offset)
        assertEquals(65536L, parsed.uncompressedSize)
        assertEquals(7000L, parsed.storedSize)
        assertEquals(1, parsed.compressionMethodIndex)
        assertEquals(1, parsed.compressedBlockCount)
        assertEquals(65536, parsed.compressionBlockSize)
        assertEquals(16, parsed.bytesConsumed)
    }

    @Test fun decodesEncryptedMultiBlockLengths() {
        val out = ByteArrayOutputStream()
        u32(out, flags(encrypted = true, blocks = 2))
        u32(out, 200)
        u32(out, 100000)
        u32(out, 2000)
        u32(out, 1000)
        u32(out, 1000)
        val parsed = PakEncodedEntryProbe.parse(out.toByteArray(), 0, 2, 1_000_000)
        assertNotNull(parsed)
        assertTrue(parsed!!.encrypted)
        assertEquals(listOf(1000L, 1000L), parsed.compressedBlockSizes)
        assertEquals(24, parsed.bytesConsumed)
    }

    @Test fun decodesUncompressedEntryWithoutSerializedStoredSize() {
        val out = ByteArrayOutputStream()
        u32(out, flags(method = 0, blocks = 0, blockSizeCode = 0))
        u32(out, 64)
        u32(out, 1234)
        val parsed = PakEncodedEntryProbe.parse(out.toByteArray(), 0, 0, 10000)
        assertNotNull(parsed)
        assertEquals(1234L, parsed!!.storedSize)
        assertEquals(0, parsed.compressionMethodIndex)
        assertEquals(0, parsed.compressedBlockCount)
    }

    @Test fun rejectsUncompressedEntryWithCompressionBlockSizeBits() {
        val out = ByteArrayOutputStream()
        u32(out, flags(method = 0, blocks = 0, blockSizeCode = 1))
        u32(out, 64)
        u32(out, 1234)
        assertNull(PakEncodedEntryProbe.parse(out.toByteArray(), 0, 0, 10_000))
    }

    @Test fun rejectsUnknownCodecAndOutOfArchiveRange() {
        val out = ByteArrayOutputStream()
        u32(out, flags(method = 3))
        u32(out, 100)
        u32(out, 65536)
        u32(out, 7000)
        val bytes = out.toByteArray()
        assertNull(PakEncodedEntryProbe.parse(bytes, 0, 2, 1_000_000))
        assertNull(PakEncodedEntryProbe.parse(bytes, 0, 2, 105))
    }

    @Test fun rejectsTruncatedRecordsAndInvalidBlockCount() {
        val out = ByteArrayOutputStream()
        u32(out, flags())
        u32(out, 100)
        val short = out.toByteArray()
        assertNull(PakEncodedEntryProbe.parse(short, 0, 2))
        assertNull(PakEncodedEntryProbe.parse(short, short.size, 2))
    }

    @Test fun decodesExplicitBlockSizeBeforeOffset() {
        val out = ByteArrayOutputStream()
        u32(out, flags(blockSizeCode = 63))
        u32(out, 131072)
        u32(out, 300)
        u32(out, 131072)
        u32(out, 9000)
        val parsed = PakEncodedEntryProbe.parse(out.toByteArray(), 0, 2, 1_000_000)
        assertNotNull(parsed)
        assertEquals(131072, parsed!!.compressionBlockSize)
        assertEquals(300L, parsed.offset)
    }
}
