package org.surroundead.android

import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.security.MessageDigest
import org.junit.Assert.*
import org.junit.Test
import org.surroundead.android.probe.PakDirectoryIndexProbe

class PakDirectoryIndexProbeTest {
    private fun int32(out: ByteArrayOutputStream, value: Int) {
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(value).array())
    }

    private fun string(out: ByteArrayOutputStream, value: String) {
        val bytes = value.toByteArray(Charsets.UTF_8) + byteArrayOf(0)
        int32(out, bytes.size)
        out.write(bytes)
    }

    private fun fixture(secondOffset: Int = 16): ByteArray {
        val out = ByteArrayOutputStream()
        int32(out, 1)
        string(out, "Content")
        int32(out, 2)
        string(out, "a.uasset")
        int32(out, 0)
        string(out, "b.uexp")
        int32(out, secondOffset)
        return out.toByteArray()
    }

    private fun sha(bytes: ByteArray) = MessageDigest.getInstance("SHA-1").digest(bytes)

    @Test
    fun parsesClassicDirectoryIndexAndListsPaths() {
        val bytes = fixture()
        val result = PakDirectoryIndexProbe.parse(bytes, sha(bytes))
        assertNotNull(result)
        assertEquals(1, result!!.directoryCount)
        assertEquals(2, result.fileCount)
        assertEquals(listOf("Content/a.uasset", "Content/b.uexp"), result.samplePaths)
        assertEquals(bytes.size, result.bytesConsumed)
    }

    @Test
    fun rejectsWrongSha1() {
        val bytes = fixture()
        val wrong = sha(bytes).also { it[0] = (it[0].toInt() xor 1).toByte() }
        assertNull(PakDirectoryIndexProbe.parse(bytes, wrong))
    }

    @Test
    fun rejectsUnsupportedNegativeEntryOffsets() {
        assertNull(PakDirectoryIndexProbe.parse(fixture(-2), sha(fixture(-2))))
    }


    @Test
    fun validatesDirectoryOffsetsAgainstPrimaryEncodedEntries() {
        val valid = fixture(secondOffset = 15)
        assertNotNull(PakDirectoryIndexProbe.parse(valid, sha(valid),
            expectedEncodedEntriesSize = 16, expectedEntryCount = 2))

        val outside = fixture(secondOffset = 16)
        assertNull(PakDirectoryIndexProbe.parse(outside, sha(outside),
            expectedEncodedEntriesSize = 16, expectedEntryCount = 2))
    }

    @Test
    fun validatesLiveEntryCountAndTracksDeletedRecords() {
        val bytes = fixture(secondOffset = Int.MIN_VALUE)
        val parsed = PakDirectoryIndexProbe.parse(bytes, sha(bytes),
            expectedEncodedEntriesSize = 16, expectedEntryCount = 1)
        assertNotNull(parsed)
        assertEquals(1, parsed!!.encodedEntryCount)
        assertEquals(1, parsed.deletedEntryCount)

        assertNull(PakDirectoryIndexProbe.parse(bytes, sha(bytes),
            expectedEncodedEntriesSize = 16, expectedEntryCount = 2))
    }

    @Test
    fun rejectsTruncatedOrTrailingBytes() {
        val bytes = fixture()
        val short = bytes.copyOf(bytes.size - 1)
        assertNull(PakDirectoryIndexProbe.parse(short, sha(short)))
        val extra = bytes + byteArrayOf(0)
        assertNull(PakDirectoryIndexProbe.parse(extra, sha(extra)))
    }

    private fun encodedUncompressedEntry(offset: Long, size: Long): ByteArray {
        val out = ByteArrayOutputStream()
        int32(out, (1 shl 31) or (1 shl 30))
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(offset.toInt()).array())
        out.write(ByteBuffer.allocate(4).order(ByteOrder.LITTLE_ENDIAN).putInt(size.toInt()).array())
        return out.toByteArray()
    }

    @Test
    fun auditsDirectoryOffsetsAgainstEncodedEntryRecords() {
        val bytes = fixture(secondOffset = 12)
        val encoded = encodedUncompressedEntry(100, 32) + encodedUncompressedEntry(200, 64)
        val parsed = PakDirectoryIndexProbe.parse(bytes, sha(bytes),
            expectedEncodedEntriesSize = encoded.size, expectedEntryCount = 2,
            encodedEntries = encoded, compressionMethodCount = 0, expectedArchiveSize = 10_000)
        assertNotNull(parsed)
        assertEquals(listOf(0, 12), parsed!!.sampleEntryRefs.map { it.encodedOffset })
        assertEquals(listOf("Content/a.uasset", "Content/b.uexp"), parsed.sampleEntryRefs.map { it.path })
    }

    @Test
    fun rejectsDirectoryEntryWhoseEncodedRecordIsMalformed() {
        val bytes = fixture(secondOffset = 12)
        val encoded = encodedUncompressedEntry(100, 32) + byteArrayOf(1, 2, 3, 4)
        assertNull(PakDirectoryIndexProbe.parse(bytes, sha(bytes),
            expectedEncodedEntriesSize = encoded.size, expectedEntryCount = 2,
            encodedEntries = encoded, compressionMethodCount = 0, expectedArchiveSize = 10_000))
    }
}
