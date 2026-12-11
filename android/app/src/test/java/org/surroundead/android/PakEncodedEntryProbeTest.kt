package org.surroundead.android

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.*
import org.junit.Test
import org.surroundead.android.probe.PakDirectoryIndexProbe
import org.surroundead.android.probe.PakEncodedEntryProbe

class PakEncodedEntryProbeTest {
    private fun u32(out: ByteArrayOutputStream, value: Long) {
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(value.toInt()).array())
    }

    @Test
    fun decodesStoredEntryWithCompact32BitFields() {
        val record = ByteArrayOutputStream()
        u32(record, 0xE0000000L) // 32-bit offset, uncompressed size and size flags
        u32(record, 0x1000)
        u32(record, 0x2400)
        val result = PakEncodedEntryProbe.decode(
            record.toByteArray(),
            listOf(PakDirectoryIndexProbe.Location("Content/test.uasset", 0)),
            listOf("Oodle")
        )
        assertEquals(1, result.entries.size)
        assertEquals(0, result.rejected)
        val entry = result.entries.single()
        assertEquals("Content/test.uasset", entry.path)
        assertEquals(0x1000L, entry.offset)
        assertEquals(0x2400L, entry.compressedSize)
        assertEquals(0x2400L, entry.uncompressedSize)
        assertEquals("Sin compresión", entry.compressionMethod)
    }

    @Test
    fun decodesCompressedEntryAndMethodTableIndex() {
        val record = ByteArrayOutputStream()
        val flags = 0xE0000000L or (1L shl 23) or 1L
        u32(record, flags)
        u32(record, 0x3000)
        u32(record, 0x8000)
        u32(record, 0x2000)
        val result = PakEncodedEntryProbe.decode(
            record.toByteArray(),
            listOf(PakDirectoryIndexProbe.Location("Content/texture.uasset", 0)),
            listOf("Oodle")
        )
        assertEquals(1, result.entries.size)
        val entry = result.entries.single()
        assertEquals("Oodle", entry.compressionMethod)
        assertEquals(0x2000L, entry.compressedSize)
        assertEquals(0x8000L, entry.uncompressedSize)
    }

    @Test
    fun rejectsOutOfRangeAndDuplicateOffsetsWithoutCrashing() {
        val record = ByteArray(12)
        val locations = listOf(
            PakDirectoryIndexProbe.Location("a", 0),
            PakDirectoryIndexProbe.Location("b", 0),
            PakDirectoryIndexProbe.Location("c", 99)
        )
        val result = PakEncodedEntryProbe.decode(record, locations, emptyList())
        assertTrue(result.rejected >= 2)
        assertTrue(result.entries.size <= 1)
    }

    @Test
    fun rejectsUnknownCompressionMethodIndex() {
        val record = ByteArrayOutputStream()
        u32(record, 0xE0000000L or (2L shl 23))
        u32(record, 0x1000)
        u32(record, 0x2000)
        u32(record, 0x1000)
        val result = PakEncodedEntryProbe.decode(
            record.toByteArray(),
            listOf(PakDirectoryIndexProbe.Location("bad.uasset", 0)),
            listOf("Oodle")
        )
        assertEquals(0, result.entries.size)
        assertEquals(1, result.rejected)
    }
}
