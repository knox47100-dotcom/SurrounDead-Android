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
 * It lists paths and encoded-entry offsets. Encoded FPakEntry decoding is handled
 * by PakEncodedEntryProbe; payload decompression and extraction remain separate.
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
        val samplePaths: List<String>,
        val locations: List<Location>,
        val bytesConsumed: Int
    )

    data class Location(val path: String, val encodedOffset: Int)
    )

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
    fun parse(bytes: ByteArray, expectedSha1: ByteArray): Result? {
        if (bytes.isEmpty() || bytes.size > MAX_DIRECTORY_INDEX_BYTES || expectedSha1.size != 20) return null
        if (!MessageDigest.getInstance("SHA-1").digest(bytes).contentEquals(expectedSha1)) return null
        return try {
            val reader = Reader(bytes)
            val directories = reader.int32()
            require(directories in 0..MAX_DIRECTORIES)
            var totalFiles = 0L
            val samples = ArrayList<String>(MAX_SAMPLE_PATHS)
            val locations = ArrayList<Location>()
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
                    if (entryOffset != Int.MIN_VALUE) {
                        val path = if (directory.isEmpty()) filename else "$directory/$filename"
                        if (samples.size < MAX_SAMPLE_PATHS) samples.add(path)
                        locations.add(Location(path, entryOffset))
                    }
                }
            }
            require(reader.remaining() == 0)
            Result(directories, totalFiles.toInt(), samples, locations, bytes.size)
        } catch (_: Exception) {
            null
        }
    }

    fun parseSecondary(
        resolver: ContentResolver,
        uri: Uri,
        footer: PakFooterProbe.Result,
        indexOffset: Long?,
        indexSize: Long?,
        indexSha1: ByteArray?
    ): Result? {
        if (footer.version != 11L || footer.encryptedIndex != false) return null
        if (indexOffset == null || indexSize == null || indexSha1 == null ||
            indexSize <= 0L || indexSize > MAX_DIRECTORY_INDEX_BYTES) return null
        val bytes = ByteArray(indexSize.toInt())
        try {
            resolver.openFileDescriptor(uri, "r")?.use { descriptor ->
                var completed = 0
                while (completed < bytes.size) {
                    val count = Os.pread(descriptor.fileDescriptor, bytes, completed,
                        minOf(bytes.size - completed, 1024 * 1024), indexOffset + completed.toLong())
                    if (count <= 0) return null
                    completed += count
                }
            } ?: return null
        } catch (_: Exception) {
            return null
        }
        return parse(bytes, indexSha1)
    }

    fun inspect(
        resolver: ContentResolver,
        uri: Uri,
        footer: PakFooterProbe.Result,
        indexOffset: Long?,
        indexSize: Long?,
        indexSha1: ByteArray?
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
        val parsed = parse(bytes, indexSha1)
            ?: return "Índice de directorios: SHA-1 incorrecto o estructura clásica no reconocida; no se listaron rutas."
        return buildString {
            appendLine("ÍNDICE DE DIRECTORIOS PAK (SOLO METADATOS)")
            appendLine("SHA-1: válido")
            appendLine("Directorios: ${parsed.directoryCount}")
            appendLine("Registros de archivo: ${parsed.fileCount}")
            appendLine("Bytes consumidos: ${parsed.bytesConsumed}/${bytes.size}")
            appendLine("Muestra de rutas:")
            parsed.samplePaths.forEach { appendLine(" - $it") }
            append("Se localizaron offsets de registros codificados; la decodificación se ejecuta en la etapa siguiente.")
        }
    }
}
