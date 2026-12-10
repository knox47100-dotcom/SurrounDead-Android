package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import android.system.Os
import java.nio.ByteBuffer
import java.nio.ByteOrder
import java.nio.charset.StandardCharsets

/** Read-only parser for known Unreal Pak footer layouts (versions 1-11). */
object PakFooterProbe {
    private const val PAK_MAGIC = 0x5A6F12E1
    private const val MAX_TAIL_BYTES = 1024 * 1024
    private const val COMMON_FIELDS_BYTES = 44

    data class Result(
        val footerOffset: Long,
        val version: Long,
        val indexOffset: Long,
        val indexSize: Long,
        val encryptedIndex: Boolean?,
        val encryptionKeyGuid: ByteArray?,
        val frozenIndex: Boolean?,
        val compressionMethods: List<String>
    )

    private data class Layout(
        val totalBytes: Int,
        val prefixBytes: Int,
        val methodCount: Int,
        val hasFrozenFlag: Boolean
    )

    private val layouts = listOf(
        Layout(222, 17, 5, true),  // v9
        Layout(221, 17, 5, false), // v8B, v10, v11
        Layout(189, 17, 4, false), // v8A
        Layout(61, 17, 0, false),  // v7
        Layout(45, 1, 0, false),   // v4-v6
        Layout(44, 0, 0, false)    // v1-v3
    )

    fun inspect(resolver: ContentResolver, uri: Uri, fileSize: Long?): String {
        if (fileSize == null || fileSize < 44L) return "Tamaño desconocido o PAK demasiado pequeño."
        val tailLength = minOf(fileSize, MAX_TAIL_BYTES.toLong()).toInt()
        val tailOffset = fileSize - tailLength
        val bytes = ByteArray(tailLength)
        try {
            resolver.openFileDescriptor(uri, "r")?.use { pfd ->
                var completed = 0
                while (completed < bytes.size) {
                    val count = Os.pread(pfd.fileDescriptor, bytes, completed,
                        bytes.size - completed, tailOffset + completed.toLong())
                    if (count <= 0) break
                    completed += count
                }
                if (completed != bytes.size) return "Lectura incompleta: " + completed + "/" + bytes.size + " bytes."
            } ?: return "El proveedor no pudo abrir el PAK."
        } catch (error: Exception) {
            return "Error de lectura: " + error.javaClass.simpleName + ": " + (error.message ?: "sin detalle")
        }
        val footer = parse(fileSize, tailOffset, bytes)
            ?: return "No se encontró un footer Pak conocido y estructuralmente válido (versiones 1-11)."
        return buildString {
            appendLine("PAK FOOTER")
            appendLine("Magic: 0x%08X".format(PAK_MAGIC))
            appendLine("Versión declarada: " + footer.version)
            appendLine("Posición inicial del footer: " + footer.footerOffset)
            appendLine("Índice: offset=" + footer.indexOffset + ", tamaño=" + footer.indexSize)
            appendLine("Índice cifrado: " + (footer.encryptedIndex?.toString() ?: "desconocido"))
            appendLine("GUID de clave: " + (footer.encryptionKeyGuid?.joinToString("") { "%02X".format(it) } ?: "no presente"))
            appendLine("Índice congelado: " + (footer.frozenIndex?.toString() ?: "no aplica"))
            appendLine("Métodos declarados: " + footer.compressionMethods.joinToString().ifEmpty { "ninguno declarado" })
            appendLine("El índice no se analizó, descifró ni extrajo; los nombres de métodos no prueban que exista su códec.")
        }.trimEnd()
    }

    internal fun parse(fileSize: Long, tailOffset: Long, tail: ByteArray): Result? {
        if (fileSize < 0L || tailOffset < 0L || tailOffset > fileSize) return null
        if (tail.size.toLong() > fileSize - tailOffset) return null
        if (tailOffset + tail.size.toLong() != fileSize || tail.size < 44) return null

        for (layout in layouts) {
            if (tail.size < layout.totalBytes) continue
            // FPakInfo must occupy the physical end of the archive. Scanning
            // earlier offsets can mistake stale payload bytes for a real footer.
            val position = tail.size - layout.totalBytes
            run {
                val magicPosition = position + layout.prefixBytes
                if (magicPosition + 4 > tail.size || readInt(tail, magicPosition) != PAK_MAGIC) continue
                val version = readInt(tail, magicPosition + 4).toLong() and 0xFFFF_FFFFL
                val expected = when (version) {
                    in 1L..3L -> Layout(44, 0, 0, false)
                    in 4L..6L -> Layout(45, 1, 0, false)
                    7L -> Layout(61, 17, 0, false)
                    8L -> if (layout.totalBytes == 189) Layout(189, 17, 4, false)
                          else Layout(221, 17, 5, false)
                    9L -> Layout(222, 17, 5, true)
                    in 10L..11L -> Layout(221, 17, 5, false)
                    else -> continue
                }
                if (layout != expected) continue

                val footerOffset = tailOffset + position.toLong()
                val encrypted = if (version >= 4L) {
                    val flagOffset = position + if (version >= 7L) 16 else 0
                    when (tail[flagOffset].toInt() and 0xFF) {
                        0 -> false
                        1 -> true
                        else -> continue
                    }
                } else false
                val guid = if (version >= 7L) tail.copyOfRange(position, position + 16) else null
                val indexOffset = readLong(tail, magicPosition + 8)
                val indexSize = readLong(tail, magicPosition + 16)
                if (indexOffset < 0L || indexSize <= 0L) continue
                val indexEnd = try { Math.addExact(indexOffset, indexSize) }
                    catch (_: ArithmeticException) { continue }
                if (indexEnd > footerOffset || indexEnd > fileSize) continue

                var cursor = magicPosition + COMMON_FIELDS_BYTES
                val frozen = if (layout.hasFrozenFlag) {
                    val value = tail[cursor++].toInt() and 0xFF
                    when (value) {
                        0 -> false
                        1 -> true
                        else -> continue
                    }
                } else null

                val methods = if (version < 8L) {
                    listOf("Zlib", "Gzip", "Oodle")
                } else {
                    val parsed = mutableListOf<String>()
                    var valid = true
                    repeat(layout.methodCount) { slot ->
                        val start = cursor + slot * 32
                        val raw = tail.copyOfRange(start, start + 32)
                        val end = raw.indexOf(0)
                        val length = if (end < 0) raw.size else end
                        if (length == 0) {
                            if (raw.any { it.toInt() != 0 }) valid = false
                        } else {
                            if (raw.take(length).any { (it.toInt() and 0xFF) !in 0x20..0x7E } ||
                                raw.drop(length).any { it.toInt() != 0 }) {
                                valid = false
                            } else {
                                parsed.add(String(raw, 0, length, StandardCharsets.US_ASCII))
                            }
                        }
                    }
                    if (!valid) continue
                    parsed
                }

                return Result(footerOffset, version, indexOffset, indexSize, encrypted, guid, frozen, methods)
            }
        }
        return null
    }

    private fun readInt(bytes: ByteArray, offset: Int): Int =
        ByteBuffer.wrap(bytes, offset, 4).slice().order(ByteOrder.LITTLE_ENDIAN).int

    private fun readLong(bytes: ByteArray, offset: Int): Long =
        ByteBuffer.wrap(bytes, offset, 8).slice().order(ByteOrder.LITTLE_ENDIAN).long
}
