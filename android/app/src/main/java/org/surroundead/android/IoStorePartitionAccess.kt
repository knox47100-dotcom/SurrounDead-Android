package org.surroundead.android.probe

/**
 * Resolves IoStore logical offsets into the base .ucas and _sN.ucas files.
 * All reads go through GameFolderAccess, which opens game assets read-only.
 */
internal object IoStorePartitionLayout {
    data class Segment(val partition: Int, val offset: Long, val length: Int)

    fun segments(offset: Long, length: Int, partitionSize: Long, partitionCount: Int): List<Segment> {
        require(offset >= 0L && length >= 0) { "Rango UCAS no válido." }
        require(partitionCount in 1..1024 && partitionSize > 0L) { "Particiones UCAS no válidas." }
        require(offset <= Long.MAX_VALUE - length.toLong()) { "Desbordamiento de rango UCAS." }
        if (length == 0) return emptyList()
        val result = ArrayList<Segment>()
        var logical = offset
        var remaining = length
        while (remaining > 0) {
            val partition = if (partitionSize == Long.MAX_VALUE) 0L else logical / partitionSize
            require(partition < partitionCount.toLong()) { "El bloque supera las particiones declaradas." }
            val local = if (partitionSize == Long.MAX_VALUE) logical else logical % partitionSize
            val untilBoundary = if (partitionSize == Long.MAX_VALUE) remaining.toLong()
                else partitionSize - local
            val count = minOf(remaining.toLong(), untilBoundary, GameFolderAccess.MAX_POSITIONAL_READ.toLong()).toInt()
            require(count > 0) { "Segmento UCAS vacío." }
            result += Segment(partition.toInt(), local, count)
            logical = Math.addExact(logical, count.toLong())
            remaining -= count
        }
        return result
    }
}

/** Android SAF adapter for bounded reads of compressed IoStore blocks. */
internal class IoStorePartitionAccess(
    private val folder: GameFolderAccess,
    private val baseUcasPath: String,
    private val partitionSize: Long,
    private val partitionCount: Int
) {
    fun readCompressedBlock(offset: Long, compressedSize: Int): ByteArray {
        require(compressedSize in 1..0x00FF_FFFF) { "Tamaño de bloque comprimido no válido." }
        val segments = IoStorePartitionLayout.segments(offset, compressedSize, partitionSize, partitionCount)
        val output = ByteArray(compressedSize)
        var cursor = 0
        for (segment in segments) {
            val path = partitionPath(segment.partition)
            require(folder.contains(path)) { "Falta la partición UCAS: $path" }
            val bytes = folder.readAt(path, segment.offset, segment.length)
            require(bytes.size == segment.length) { "Lectura UCAS incompleta: $path" }
            bytes.copyInto(output, cursor)
            cursor += bytes.size
        }
        check(cursor == output.size)
        return output
    }

    private fun partitionPath(index: Int): String {
        if (index == 0) return baseUcasPath
        val suffix = ".ucas"
        require(baseUcasPath.endsWith(suffix, ignoreCase = true)) { "La ruta base debe terminar en .ucas." }
        val stem = baseUcasPath.dropLast(suffix.length)
        return "${stem}_s$index$suffix"
    }
}
