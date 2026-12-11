package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import android.system.Os
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets
import java.security.MessageDigest

/** Bounded, read-only parser for the Unreal Pak v11 primary index header. */
object PakPrimaryIndexProbe {
    private const val MAX_INDEX_BYTES = 1024 * 1024
    private const val MAX_MOUNT_POINT_BYTES = 8192
    private const val MAX_ENTRIES = 5_000_000

    data class Result(
        val mountPoint: String,
        val entryCount: Int,
        val pathHashSeed: Long,
        val pathHashIndexOffset: Long?,
        val pathHashIndexSize: Long?,
        val fullDirectoryIndexOffset: Long?,
        val fullDirectoryIndexSize: Long?,
        val fullDirectoryIndexSha1: ByteArray?,
        val encodedEntriesSize: Int,
        val encodedEntries: ByteArray,
        val nonEncodedFiles: Int,
        val bytesConsumed: Int
    )

    private class Reader(private val bytes: ByteArray) {
        var position: Int = 0
            private set

        fun int32(): Int {
            requireRemaining(4)
            val value = ByteBuffer.wrap(bytes, position, 4).slice().order(ByteOrder.LITTLE_ENDIAN).int
            position += 4
            return value
        }

        fun int64(): Long {
            requireRemaining(8)
            val value = ByteBuffer.wrap(bytes, position, 8).slice().order(ByteOrder.LITTLE_ENDIAN).long
            position += 8
            return value
        }

        fun skip(length: Int) {
            require(length >= 0)
            requireRemaining(length)
            position += length
        }

        fun fString(): String {
            val length = int32()
            require(length != Int.MIN_VALUE && length != 0)
            val unitsOrBytes = kotlin.math.abs(length)
            val byteCount = if (length > 0) unitsOrBytes else Math.multiplyExact(unitsOrBytes, 2)
            require(byteCount in 1..MAX_MOUNT_POINT_BYTES)
            requireRemaining(byteCount)
            val end = position + byteCount
            val value = if (length > 0) {
                require(bytes[end - 1].toInt() == 0)
                String(bytes, position, byteCount - 1, StandardCharsets.US_ASCII)
            } else {
                require(bytes[end - 1].toInt() == 0 && bytes[end - 2].toInt() == 0)
                String(bytes, position, byteCount - 2, StandardCharsets.UTF_16LE)
            }
            position = end
            return value
        }

        fun byte(): Byte {
            requireRemaining(1)
            return bytes[position++]
        }

        fun bytes(length: Int): ByteArray {
            requireRemaining(length)
            return bytes.copyOfRange(position, position + length).also { position += length }
        }

        fun remaining(): Int = bytes.size - position

        private fun requireRemaining(length: Int) {
            require(length >= 0 && position <= bytes.size - length)
        }
    }

    /** Returns null on malformed input or a footer SHA-1 mismatch. */
    fun parse(indexBytes: ByteArray, fileSize: Long, footerOffset: Long, expectedSha1: ByteArray): Result? {
        if (indexBytes.isEmpty() || indexBytes.size > MAX_INDEX_BYTES || expectedSha1.size != 20) return null
        if (!MessageDigest.getInstance("SHA-1").digest(indexBytes).contentEquals(expectedSha1)) return null
        return try {
            val reader = Reader(indexBytes)
            val mountPoint = reader.fString()
            val entryCount = reader.int32()
            require(entryCount in 0..MAX_ENTRIES)
            val seed = reader.int64()

            val hasPathHash = readBool(reader)
            var pathOffset: Long? = null
            var pathSize: Long? = null
            if (hasPathHash) {
                pathOffset = reader.int64()
                pathSize = reader.int64()
                reader.skip(20)
                validateRegion(pathOffset, pathSize, fileSize, footerOffset)
            }

            val hasFullDirectory = readBool(reader)
            var directoryOffset: Long? = null
            var directorySize: Long? = null
            var directoryHash: ByteArray? = null
            if (hasFullDirectory) {
                directoryOffset = reader.int64()
                directorySize = reader.int64()
                directoryHash = ByteArray(20)
                for (i in directoryHash.indices) directoryHash[i] = reader.byte()
                validateRegion(directoryOffset, directorySize, fileSize, footerOffset)
            }

            val encodedSize = reader.int32()
            require(encodedSize >= 0 && encodedSize <= reader.remaining() - 4)
            val encodedEntries = reader.bytes(encodedSize)
            val nonEncodedFiles = reader.int32()
            require(nonEncodedFiles == 0) { "Non-encoded file table is not supported yet." }
            require(reader.remaining() == 0) { "Trailing bytes in primary index." }

            Result(mountPoint, entryCount, seed, pathOffset, pathSize,
                directoryOffset, directorySize, directoryHash, encodedSize, encodedEntries,
                nonEncodedFiles, indexBytes.size)
        } catch (_: Exception) {
            null
        }
    }

    fun inspect(resolver: ContentResolver, uri: Uri, fileSize: Long, footer: PakFooterProbe.Result): String {
        if (footer.version != 11L) return "Índice principal: parser inicial limitado a Pak v11."
        if (footer.encryptedIndex != false) return "Índice principal: no se lee porque el footer indica cifrado."
        if (footer.indexSize <= 0L || footer.indexSize > MAX_INDEX_BYTES || footer.indexSize > Int.MAX_VALUE) {
            return "Índice principal: tamaño fuera del límite seguro de 1 MiB."
        }
        val bytes = ByteArray(footer.indexSize.toInt())
        try {
            resolver.openFileDescriptor(uri, "r")?.use { descriptor ->
                var completed = 0
                while (completed < bytes.size) {
                    val count = Os.pread(descriptor.fileDescriptor, bytes, completed,
                        bytes.size - completed, footer.indexOffset + completed.toLong())
                    if (count <= 0) break
                    completed += count
                }
                if (completed != bytes.size) {
                    return "Índice principal: lectura incompleta (" + completed + "/" + bytes.size + " bytes)."
                }
            } ?: return "Índice principal: el proveedor no pudo abrir el PAK."
        } catch (error: Exception) {
            return "Índice principal: error de lectura " + error.javaClass.simpleName + ": " + (error.message ?: "sin detalle")
        }

        val parsed = parse(bytes, fileSize, footer.footerOffset, footer.indexHashSha1)
            ?: return "Índice principal: SHA-1 incorrecto o estructura v11 no reconocida; no se decodificó."
        return buildString {
            appendLine("ÍNDICE PRINCIPAL PAK v11 (SOLO LECTURA)")
            appendLine("SHA-1 del índice: válido")
            appendLine("Mount point: " + parsed.mountPoint)
            appendLine("Entradas declaradas: " + parsed.entryCount)
            appendLine("Path hash seed: 0x" + java.lang.Long.toUnsignedString(parsed.pathHashSeed, 16).uppercase())
            appendLine("Path-hash index: " + (parsed.pathHashIndexOffset?.let {
                "offset=" + it + ", tamaño=" + parsed.pathHashIndexSize
            } ?: "ausente"))
            appendLine("Full-directory index: " + (parsed.fullDirectoryIndexOffset?.let {
                "offset=" + it + ", tamaño=" + parsed.fullDirectoryIndexSize
            } ?: "ausente"))
            appendLine("Encoded entries: " + parsed.encodedEntriesSize + " bytes")
            appendLine("Non-encoded files: " + parsed.nonEncodedFiles)
            appendLine("Bytes consumidos: " + parsed.bytesConsumed + "/" + bytes.size)
            appendLine("Bytes de registros codificados: ${parsed.encodedEntries.size}")
            val directory = PakDirectoryIndexProbe.parseSecondary(resolver, uri, footer,
                parsed.fullDirectoryIndexOffset, parsed.fullDirectoryIndexSize, parsed.fullDirectoryIndexSha1)
            if (directory == null) {
                appendLine("Índice secundario: no validado.")
            } else {
                appendLine("Índice secundario SHA-1: válido; rutas: ${directory.locations.size}")
                val decoded = PakEncodedEntryProbe.decode(parsed.encodedEntries, directory.locations, footer.compressionMethods)
                appendLine("FPakEntry codificados decodificados: ${decoded.entries.size}/${directory.locations.size}")
                appendLine("Entradas no compatibles o malformadas: ${decoded.rejected}")
                decoded.samples.forEach { appendLine(" - ${it.path}: ${it.uncompressedSize} bytes, ${it.compressionMethod}") }
                append("No se han descomprimido ni extraído los payloads.")
            }
        }
    }

    private fun readBool(reader: Reader): Boolean = when (reader.int32()) {
        0 -> false
        1 -> true
        else -> throw IllegalArgumentException("Non-canonical boolean.")
    }

    private fun validateRegion(offset: Long, size: Long, fileSize: Long, footerOffset: Long) {
        require(offset >= 0L && size > 0L)
        val end = Math.addExact(offset, size)
        require(end <= footerOffset && end <= fileSize)
    }
}
