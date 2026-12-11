package org.surroundead.android.probe

import org.junit.Assert.assertEquals
import org.junit.Test

class IoStorePartitionLayoutTest {
    @Test fun mapsSingleFileOffsets() {
        assertEquals(listOf(IoStorePartitionLayout.Segment(0, 9L, 4)),
            IoStorePartitionLayout.segments(9L, 4, Long.MAX_VALUE, 1))
    }
    @Test fun splitsReadsAtPartitionBoundary() {
        assertEquals(listOf(
            IoStorePartitionLayout.Segment(0, 6L, 2),
            IoStorePartitionLayout.Segment(1, 0L, 3)
        ), IoStorePartitionLayout.segments(6L, 5, 8L, 3))
    }
    @Test fun splitsLargeReadsIntoSafePositionalChunks() {
        val parts = IoStorePartitionLayout.segments(0L, 1024 * 1024 + 7, Long.MAX_VALUE, 1)
        assertEquals(2, parts.size)
        assertEquals(1024 * 1024, parts[0].length)
        assertEquals(7, parts[1].length)
    }
    @Test(expected = IllegalArgumentException::class) fun rejectsMissingPartition() {
        IoStorePartitionLayout.segments(8L, 1, 8L, 1)
    }
    @Test(expected = IllegalArgumentException::class) fun rejectsOffsetOverflow() {
        IoStorePartitionLayout.segments(Long.MAX_VALUE, 1, Long.MAX_VALUE, 1)
    }
    @Test(expected = IllegalArgumentException::class) fun rejectsInvalidPartitionCount() {
        IoStorePartitionLayout.segments(0L, 1, 1L, 1025)
    }
}
