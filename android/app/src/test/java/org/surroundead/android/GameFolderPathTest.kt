package org.surroundead.android.probe

import org.junit.Assert.assertEquals
import org.junit.Test

class GameFolderPathTest {
    @Test
    fun acceptsNestedRelativePathsAndNormalizesSeparators() {
        assertEquals(listOf("Content", "Paks", "pakchunk0-Windows.pak"),
            validatedRelativeSegments("/Content//Paks/pakchunk0-Windows.pak/"))
    }

    @Test
    fun acceptsEmptyPathForSelectedRootDirectory() {
        assertEquals(emptyList<String>(), validatedRelativeSegments(""))
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsParentTraversal() {
        validatedRelativeSegments("Content/../outside.pak")
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsCurrentDirectorySegments() {
        validatedRelativeSegments("Content/./Paks")
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsNullCharacters() {
        validatedRelativeSegments("Content/pa" + 0.toChar() + "k")
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsOversizedSegments() {
        validatedRelativeSegments("a".repeat(256))
    }

    @Test
    fun acceptsReadAtZeroLengthAndMaximumBoundedRange() {
        validateReadRange(0L, 0)
        validateReadRange(1024L, 1024, 1024)
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsNegativeReadOffset() {
        validateReadRange(-1L, 1)
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsReadLargerThanLimit() {
        validateReadRange(0L, 1025, 1024)
    }

    @Test(expected = IllegalArgumentException::class)
    fun rejectsReadRangeOverflow() {
        validateReadRange(Long.MAX_VALUE, 1)
    }
}
