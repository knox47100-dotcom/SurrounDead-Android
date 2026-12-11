package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import android.system.Os
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.Charset
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

/**
 * Bounded metadata-only reader for the classic Unreal Pak full-directory index.
 * It lists paths and encoded-entry offsets, then validates a bounded sample of FPakEntry
 * metadata records; it never reads/decompresses payloads or extracts game assets.
 */
object PakDirectoryIndexProbe {
    private const val MAX_DIRECTORY_INDEX_BYTES = 8 * 1024 * 1024
    private const val MAX_DIRECTORIES = 200_000
    private const val MAX_FILES = 5_000_000
    private const val MAX_STRING_BYTES = 16 * 1024
    private const val MAX_SAMPLE_PATHS = 12

    data class Result(
        val directoryCount: Int,
        val fileCount: Int,
        val encodedEntryCount: Int,
        val deletedEntryCount: Int,
        val samplePaths: List<String>,
        val sampleEntryRefs: List<EntryRef>,
        val bytesConsumed: Int
    )

    data class EntryRef(val path: String, val encodedOffset: Int)

    private class Reader(private val data: ByteArray) {
        var position = 0
            private set

        fun int32(): Int {
            require(position <= data.size - 4)
            val value = ByteBuffer.wrap(data, position, 4).slice()
                .order(ByteOrder.LITTLE_ENDIAN).int
            position += 4
            return value
        }

        fun fString(): String {
            val length = int32()
            require(length != 0 && length != Int.MIN_VALUE)
            val units = kotlin.math.abs(length)
            val byteCount = if (length > 0) units else Math.multiplyExact(units, 2)
            require(byteCount in 1..MAX_STRING_BYTES)
            require(position <= data.size - byteCount)
            val end = position + byteCount
            val value = if (length > 0) {
                require(data[end - 1].toInt() == 0)
                String(data, position, byteCount - 1, StandardCharsets.UTF_8)
            } else {
                require(byteCount >= 2 && data[end - 1].toInt() == 0 && data[end - 2].toInt() == 0)
                String(data, position, byteCount - 2, StandardCharsets.UTF_16LE)
            }
            position = end
            return value
        }

        fun remaining() = data.size - position
    }

    /** Parses the classic v11 directory map: directory -> (filename, encoded-entry offset). */
    fun parse(
        bytes: ByteArray,
        expectedSha1: ByteArray,
        expectedEncodedEntriesSize: Int? = null,
        expectedEntryCount: Int? = null,
        encodedEntries: ByteArray? = null,
        compressionMethodCount: Int = 0,
        expectedArchiveSize: Long? = null
    ): Result? {
        if (bytes.isEmpty() || bytes.size > MAX_DIRECTORY_INDEX_BYTES || expectedSha1.size != 20) return null
        if (!MessageDigest.getInstance("SHA-1").digest(bytes).contentEquals(expectedSha1)) return null
        return try {
            val reader = Reader(bytes)
            val directories = reader.int32()
            require(directories in 0..MAX_DIRECTORIES)
            var totalFiles = 0L
            var encodedEntryCount = 0
            var deletedEntryCount = 0
            val samples = ArrayList<String>(MAX_SAMPLE_PATHS)
            val sampleRefs = ArrayList<EntryRef>(MAX_SAMPLE_PATHS)
            repeat(directories) {
                val directory = reader.fString()
                val count = reader.int32()
                require(count >= 0)
                totalFiles = Math.addExact(totalFiles, count.toLong())
                require(totalFiles <= MAX_FILES)
                repeat(count) {
                    val filename = reader.fString()
                    val entryOffset = reader.int32()
                    // Int.MIN_VALUE is Unreal's deleted-entry sentinel. Other negative
                    // offsets refer to non-encoded records, which this reader does not support.
                    require(entryOffset >= 0 || entryOffset == Int.MIN_VALUE)
                    if (entryOffset == Int.MIN_VALUE) {
                        deletedEntryCount++
                    } else {
                        if (expectedEncodedEntriesSize != null) {
                            require(expectedEncodedEntriesSize >= 0 && entryOffset < expectedEncodedEntriesSize)
                        }
                        encodedEntryCount++
                        if (samples.size < MAX_SAMPLE_PATHS) {
                            val path = if (directory.isEmpty()) filename else "$directory/$filename"
                            samples.add(path)
                            sampleRefs.add(EntryRef(path, entryOffset))
                        }
                    }
                }
            }
            require(reader.remaining() == 0)
            if (expectedEntryCount != null) require(encodedEntryCount == expectedEntryCount)
            if (encodedEntries != null) {
                require(expectedEncodedEntriesSize == encodedEntries.size)
                require(compressionMethodCount in 0..5)
                sampleRefs.forEach { ref ->
                    require(PakEncodedEntryProbe.parse(encodedEntries, ref.encodedOffset,
                        compressionMethodCount, expectedArchiveSize) != null)
                }
            }
            Result(directories, totalFiles.toInt(), encodedEntryCount, deletedEntryCount, samples, sampleRefs, bytes.size)
        } catch (_: Exception) {
            null
        }
    }

    fun inspect(
        resolver: ContentResolver,
        uri: Uri,
        footer: PakFooterProbe.Result,
        indexOffset: Long?,
        indexSize: Long?,
        indexSha1: ByteArray?,
        encodedEntriesSize: Int,
        entryCount: Int,
        encodedEntries: ByteArray,
        compressionMethodCount: Int,
        archiveSize: Long
    ): String {
        if (footer.version != 11L) return "Índice de directorios: solo se admite inicialmente Pak v11."
        if (footer.encryptedIndex != false) return "Índice de directorios: bloqueado porque el índice está cifrado."
        if (indexOffset == null || indexSize == null || indexSha1 == null) {
            return "Índice de directorios: descriptor ausente en el índice principal."
        }
        if (indexSize <= 0L || indexSize > MAX_DIRECTORY_INDEX_BYTES) {
            return "Índice de directorios: tamaño fuera del límite seguro de 8 MiB."
        }
        val bytes = ByteArray(indexSize.toInt())
        try {
            resolver.openFileDescriptor(uri, "r")?.use { descriptor ->
                var completed = 0
                while (completed < bytes.size) {
                    val count = Os.pread(descriptor.fileDescriptor, bytes, completed,
                        minOf(bytes.size - completed, 1024 * 1024), indexOffset + completed.toLong())
                    if (count <= 0) break
                    completed += count
                }
                if (completed != bytes.size) return "Índice de directorios: lectura incompleta ($completed/${bytes.size})."
            } ?: return "Índice de directorios: no se pudo abrir el PAK."
        } catch (error: Exception) {
            return "Índice de directorios: error de lectura ${error.javaClass.simpleName}: ${error.message ?: "sin detalle"}"
        }
        val parsed = parse(bytes, indexSha1, expectedEncodedEntriesSize = encodedEntriesSize,
            expectedEntryCount = entryCount, encodedEntries = encodedEntries,
            compressionMethodCount = compressionMethodCount, expectedArchiveSize = archiveSize)
            ?: return "Índice de directorios: SHA-1, offsets de entradas o cantidad de registros no coinciden; no se listaron rutas."
        return buildString {
            appendLine("ÍNDICE DE DIRECTORIOS PAK (SOLO METADATOS)")
            appendLine("SHA-1: válido")
            appendLine("Directorios: ${parsed.directoryCount}")
            appendLine("Registros de archivo: ${parsed.fileCount}")
            appendLine("Entradas codificadas válidas: ${parsed.encodedEntryCount}")
            appendLine("Registros eliminados: ${parsed.deletedEntryCount}")
            appendLine("Bytes consumidos: ${parsed.bytesConsumed}/${bytes.size}")
            appendLine("Muestra de rutas y metadatos FPakEntry:")
            parsed.sampleEntryRefs.forEach { ref ->
                val entry = PakEncodedEntryProbe.parse(encodedEntries, ref.encodedOffset,
                    compressionMethodCount, archiveSize)
                if (entry == null) {
                    appendLine(" - ${ref.path}: registro FPakEntry no válido")
                } else {
                    appendLine(" - ${ref.path}: offset=${entry.offset}, almacenado=${entry.storedSize}, " +
                        "descomprimido=${entry.uncompressedSize}, método=${entry.compressionMethodIndex}, " +
                        "bloques=${entry.compressedBlockCount}, cifrado=${entry.encrypted}")
                }
            }
            append("Se decodificaron metadatos de hasta ${parsed.sampleEntryRefs.size} entradas; no se leyeron payloads ni se extrajeron o descomprimieron datos.")
        }
    }
}
