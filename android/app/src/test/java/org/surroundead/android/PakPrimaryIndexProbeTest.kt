package org.surroundead.android

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import org.junit.Assert.*
import org.junit.Test
import org.surroundead.android.probe.PakPrimaryIndexProbe

class PakPrimaryIndexProbeTest {
    private fun int32(out: ByteArrayOutputStream, value: Int) {
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(value).array())
    }

    private fun int64(out: ByteArrayOutputStream, value: Long) {
        out.write(ByteBuffer.allocate(8).order(ByteOrder.LITTLE_ENDIAN).putLong(value).array())
    }

    private fun fixture(nonEncodedFiles: Int = 0, hasPathHash: Int = 1): ByteArray {
        val out = ByteArrayOutputStream()
        val mount = "../../../".toByteArray(Charsets.US_ASCII) + byteArrayOf(0)
        int32(out, mount.size)
        out.write(mount)
        int32(out, 2)
        int64(out, 0x12345678L)
        int32(out, hasPathHash)
        if (hasPathHash == 1) {
            int64(out, 400)
            int64(out, 100)
            out.write(ByteArray(20) { 0x11 })
        }
        int32(out, 1)
        int64(out, 500)
        int64(out, 100)
        out.write(ByteArray(20) { 0x22 })
        int32(out, 3)
        out.write(byteArrayOf(1, 2, 3))
        int32(out, nonEncodedFiles)
        return out.toByteArray()
    }

    private fun hash(bytes: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-1").digest(bytes)

    @Test
    fun parsesV11PrimaryHeaderAndChecksSha1() {
        val bytes = fixture()
        val result = PakPrimaryIndexProbe.parse(bytes, 1000, 900, hash(bytes))
        assertNotNull(result)
        assertEquals("../../../", result!!.mountPoint)
        assertEquals(2, result.entryCount)
        assertEquals(0x12345678L, result.pathHashSeed)
        assertEquals(400L, result.pathHashIndexOffset)
        assertEquals(100L, result.pathHashIndexSize)
        assertEquals(500L, result.fullDirectoryIndexOffset)
        assertEquals(100L, result.fullDirectoryIndexSize)
        assertEquals(3, result.encodedEntriesSize)
        assertArrayEquals(byteArrayOf(1, 2, 3), result.encodedEntries)
        assertEquals(0, result.nonEncodedFiles)
        assertEquals(bytes.size, result.bytesConsumed)
    }

    @Test
    fun rejectsPrimaryIndexSha1Mismatch() {
        val bytes = fixture()
        val wrong = hash(bytes).also { it[0] = (it[0].toInt() xor 0x7f).toByte() }
        assertNull(PakPrimaryIndexProbe.parse(bytes, 1000, 900, wrong))
    }

    @Test
    fun rejectsNonCanonicalBoolean() {
        val bytes = fixture().also {
            // Mount FString (4 + 10), entry count (4), seed (8), then path bool.
            it[26] = 2
        }
        assertNull(PakPrimaryIndexProbe.parse(bytes, 1000, 900, hash(bytes)))
    }

    @Test
    fun rejectsNonEncodedFileArrayUntilImplemented() {
        val bytes = fixture(nonEncodedFiles = 1)
        assertNull(PakPrimaryIndexProbe.parse(bytes, 1000, 900, hash(bytes)))
    }

    @Test
    fun acceptsAbsentPathHashIndex() {
        val bytes = fixture(hasPathHash = 0)
        val result = PakPrimaryIndexProbe.parse(bytes, 1000, 900, hash(bytes))
        assertNotNull(result)
        assertNull(result!!.pathHashIndexOffset)
        assertEquals(500L, result.fullDirectoryIndexOffset)
    }

    @Test
    fun rejectsSecondaryRegionOutsideArchive() {
        val bytes = fixture().also {
            // Locate path index offset: FString(14), entries(4), seed(8), bool(4).
            ByteBuffer.wrap(it, 30, 8).order(ByteOrder.LITTLE_ENDIAN).putLong(950L)
        }
        assertNull(PakPrimaryIndexProbe.parse(bytes, 1000, 900, hash(bytes)))
    }

    @Test
    fun rejectsTruncatedAndTrailingData() {
        val bytes = fixture()
        assertNull(PakPrimaryIndexProbe.parse(bytes.copyOf(bytes.size - 1), 1000, 900,
            hash(bytes.copyOf(bytes.size - 1))))
        val trailing = bytes + byteArrayOf(0)
        assertNull(PakPrimaryIndexProbe.parse(trailing, 1000, 900, hash(trailing)))
    }
}
