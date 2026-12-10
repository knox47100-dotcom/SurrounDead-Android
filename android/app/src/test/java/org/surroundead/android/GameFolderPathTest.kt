package org.surroundead.android.probe

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import java.io.FileNotFoundException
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
    fun resolvesOneExactDisplayName() {
        val selected = selectUniqueDocumentCandidate(
            listOf(
                DocumentCandidate("other.pak", "id-1", false),
                DocumentCandidate("wanted.pak", "id-2", false)
            ),
            "wanted.pak"
        )
        assertEquals("id-2", selected.documentId)
        assertFalse(selected.isDirectory)
    }

    @Test
    fun rejectsDuplicateDisplayNamesInsteadOfChoosingFirst() {
        try {
            selectUniqueDocumentCandidate(
                listOf(
                    DocumentCandidate("same.pak", "id-1", false),
                    DocumentCandidate("same.pak", "id-2", false)
                ),
                "same.pak"
            )
            fail("Expected ambiguous provider name to be rejected")
        } catch (expected: FileNotFoundException) {
            assertTrue(expected.message!!.contains("ambiguo"))
        }
    }

    @Test
    fun reportsMissingDisplayNameAsNotFound() {
        try {
            selectUniqueDocumentCandidate(emptyList(), "missing.pak")
            fail("Expected missing document to be rejected")
        } catch (expected: FileNotFoundException) {
            assertTrue(expected.message!!.contains("No existe"))
        }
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
