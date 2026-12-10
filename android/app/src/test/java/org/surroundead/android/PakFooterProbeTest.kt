package org.surroundead.android.probe

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PakFooterProbeTest {
    private fun footerFile(
        version: Int,
        encrypted: Int = 0,
        methodCount: Int = 0,
        frozen: Int? = null,
        indexOffset: Long = 16L,
        indexSize: Long = 64L
    ): ByteArray {
        val out = ByteArrayOutputStream()
        out.write(ByteArray(128) { 0xCC.toByte() })
        if (version >= 7) {
            out.write(ByteArray(16) { 0xA5.toByte() })
            out.write(encrypted)
        } else if (version >= 4) {
            out.write(encrypted)
        }
        val common = ByteBuffer.allocate(44).order(ByteOrder.LITTLE_ENDIAN)
        common.putInt(0x5A6F12E1)
        common.putInt(version)
        common.putLong(indexOffset)
        common.putLong(indexSize)
        common.put(ByteArray(20) { 0x5A.toByte() })
        out.write(common.array())
        if (frozen != null) out.write(frozen)
        listOf("Zlib", "Oodle", "LZ4", "Zstd", "Extra").take(methodCount).forEach { name ->
            val slot = ByteArray(32)
            val bytes = name.toByteArray(Charsets.US_ASCII)
            bytes.copyInto(slot)
            out.write(slot)
        }
        return out.toByteArray()
    }

    @Test
    fun parsesLegacyFooterWithoutSerializedEncryptionFlag() {
        val bytes = footerFile(version = 3)
        val result = requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
        assertEquals(128L, result.footerOffset)
        assertEquals(3L, result.version)
        assertEquals(false, result.encryptedIndex)
        assertEquals(listOf("Zlib", "Gzip", "Oodle"), result.compressionMethods)
    }

    @Test
    fun parsesVersionSixEncryptionFlagBeforeMagic() {
        val bytes = footerFile(version = 6, encrypted = 1)
        val result = requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
        assertEquals(128L, result.footerOffset)
        assertEquals(true, result.encryptedIndex)
    }

    @Test
    fun parsesVersionSevenGuidAndEncryptionFlag() {
        val bytes = footerFile(version = 7, encrypted = 1)
        val result = requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
        assertEquals(ByteArray(16) { 0xA5.toByte() }.toList(), result.encryptionKeyGuid?.toList())
        assertEquals(true, result.encryptedIndex)
    }

    @Test
    fun parsesBothKnownVersionEightLayouts() {
        for (methodCount in listOf(4, 5)) {
            val bytes = footerFile(version = 8, methodCount = methodCount)
            val result = requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes))
            assertEquals(8L, result.version)
            assertEquals(listOf("Zlib", "Oodle", "LZ4", "Zstd", "Extra").take(methodCount), result.compressionMethods)
        }
    }

    @Test
    fun parsesVersionNineFrozenFlagAndVersionsTenEleven() {
        val v9 = footerFile(version = 9, methodCount = 5, frozen = 1)
        assertEquals(true, requireNotNull(PakFooterProbe.parse(v9.size.toLong(), 0L, v9)).frozenIndex)
        for (version in listOf(10, 11)) {
            val bytes = footerFile(version = version, methodCount = 5)
            assertEquals(version.toLong(), requireNotNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, bytes)).version)
        }
    }

    @Test
    fun rejectsIndexOutsideFooterBoundsAndOverflow() {
        val outside = footerFile(version = 11, methodCount = 5, indexOffset = Long.MAX_VALUE)
        assertNull(PakFooterProbe.parse(outside.size.toLong(), 0L, outside))
        val overflow = footerFile(version = 11, methodCount = 5, indexOffset = Long.MAX_VALUE - 4L, indexSize = 16L)
        assertNull(PakFooterProbe.parse(overflow.size.toLong(), 0L, overflow))
    }

    @Test
    fun rejectsUnknownVersionAndNonCanonicalFlags() {
        val unknown = footerFile(version = 11, methodCount = 5).also {
            val magic = 128 + 17
            ByteBuffer.wrap(it, magic + 4, 4).order(ByteOrder.LITTLE_ENDIAN).putInt(12)
        }
        assertNull(PakFooterProbe.parse(unknown.size.toLong(), 0L, unknown))
        val invalidFlag = footerFile(version = 6, encrypted = 7)
        assertNull(PakFooterProbe.parse(invalidFlag.size.toLong(), 0L, invalidFlag))
    }

    @Test
    fun rejectsFooterCandidateBeforePhysicalEndOfFile() {
        val valid = footerFile(version = 6)
        val withTrailingBytes = valid + ByteArray(32) { 0xEE.toByte() }
        assertNull(PakFooterProbe.parse(withTrailingBytes.size.toLong(), 0L, withTrailingBytes))
    }

    @Test
    fun rejectsTruncatedAndInvalidTailWindows() {
        assertNull(PakFooterProbe.parse(20L, 0L, ByteArray(20)))
        val bytes = footerFile(version = 11, methodCount = 5)
        assertNull(PakFooterProbe.parse(-1L, 0L, bytes))
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), -1L, bytes))
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), bytes.size.toLong() + 1L, bytes))
        assertNull(PakFooterProbe.parse(bytes.size.toLong(), 0L, ByteArray(bytes.size + 1)))
        assertNull(PakFooterProbe.parse(bytes.size.toLong() + 1L, 0L, bytes))
    }

    @Test
    fun rejectsFalseMagicAndMalformedCompressionNamePadding() {
        val falseMagic = ByteArray(128 + 44)
        ByteBuffer.wrap(falseMagic, 128, 44).order(ByteOrder.LITTLE_ENDIAN)
            .putInt(0x5A6F12E1).putInt(11).putLong(Long.MAX_VALUE).putLong(64L)
        assertNull(PakFooterProbe.parse(falseMagic.size.toLong(), 0L, falseMagic))

        val malformed = footerFile(version = 11, methodCount = 5)
        val methodStart = 128 + 17 + 44
        malformed[methodStart + 2] = 0
        assertNull(PakFooterProbe.parse(malformed.size.toLong(), 0L, malformed))
    }
}
