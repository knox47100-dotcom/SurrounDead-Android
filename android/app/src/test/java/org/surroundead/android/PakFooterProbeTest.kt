package org.surroundead.android.probe

import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PakFooterProbeTest {
    private fun footerFile(indexOffset: Long = 16L, indexSize: Long = 64L, flag: Int = 1): ByteArray {
        val bytes = ByteArray(128 + 45 + 32)
        val footer = ByteBuffer.wrap(bytes, 128, 45).order(ByteOrder.LITTLE_ENDIAN)
        footer.putInt(0x5A6F12E1)
        footer.putInt(11)
        footer.putLong(indexOffset)
        footer.putLong(indexSize)
        footer.put(ByteArray(20) { 0x5A.toByte() })
        footer.put(flag.toByte())
        return bytes
    }

    @Test
    fun parsesCommonFooterAndEncryptedFlag() {
        val bytes = footerFile()
        val result = PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes)
        requireNotNull(result)
        assertEquals(128L, result.footerOffset)
        assertEquals(11L, result.version)
        assertEquals(16L, result.indexOffset)
        assertEquals(64L, result.indexSize)
        assertEquals(true, result.encryptedIndex)
    }

    @Test
    fun rejectsIndexOutsideFooterBounds() {
        val bytes = footerFile(indexOffset = Long.MAX_VALUE, indexSize = 64L)
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
    }

    @Test
    fun rejectsTruncatedFooter() {
        assertNull(PakFooterProbe.parse(20L, 0L, ByteArray(20)))
    }

    @Test
    fun preservesNonCanonicalEncryptionFlagAsUnknown() {
        val bytes = footerFile(flag = 7)
        val result = requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
        assertNull(result.encryptedIndex)
    }
    @Test
    fun rejectsNegativeDeclaredFileSize() {
        val bytes = footerFile()
        assertNull(PakFooterProbe.parse(-1L, 0L, bytes))
    }

    @Test
    fun rejectsTailWindowOutsideDeclaredFile() {
        val bytes = footerFile()
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), -1L, bytes))
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), bytes.size.toLong() + 1L, bytes))
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, ByteArray(bytes.size + 1)))
    }

    @Test
    fun rejectsFalseMagicWithoutPlausibleIndex() {
        val bytes = ByteArray(128 + 45)
        val footer = ByteBuffer.wrap(bytes, 128, 45).order(ByteOrder.LITTLE_ENDIAN)
        footer.putInt(0x5A6F12E1)
        footer.putInt(11)
        footer.putLong(Long.MAX_VALUE)
        footer.putLong(64L)
        footer.put(ByteArray(20))
        footer.put(0)
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
    }

    @Test
    fun rejectsIndexRangeOverflow() {
        val bytes = footerFile(indexOffset = Long.MAX_VALUE - 4L, indexSize = 16L)
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
    }

}
