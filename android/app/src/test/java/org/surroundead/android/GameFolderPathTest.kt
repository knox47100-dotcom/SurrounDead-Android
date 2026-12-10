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
}
