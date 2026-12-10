package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import android.system.Os
import java.nio.ByteBuffer
import java.nio.ByteOrder

/** Read-only common Unreal Pak footer probe; no index parsing, decryption or mounting. */
object PakFooterProbe {
    private const val PAK_MAGIC = 0x5A6F12E1
    private const val MAX_TAIL_BYTES = 1024 * 1024
    private const val FOOTER_PREFIX_BYTES = 45

    data class Result(val footerOffset: Long, val version: Long, val indexOffset: Long,
                      val indexSize: Long, val encryptedIndex: Boolean?)

    fun inspect(resolver: ContentResolver, uri: Uri, fileSize: Long?): String {
        if (fileSize == null || fileSize < FOOTER_PREFIX_BYTES) return "Tamaño desconocido o PAK demasiado pequeño."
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
        val footer = parse(fileSize, tailOffset, bytes) ?: return "No se encontró un footer Pak común válido."
        return buildString {
            appendLine("PAK FOOTER")
            appendLine("Magic: 0x%08X".format(PAK_MAGIC))
            appendLine("Versión declarada: " + footer.version)
            appendLine("Posición de footer: " + footer.footerOffset)
            appendLine("Índice: offset=" + footer.indexOffset + ", tamaño=" + footer.indexSize)
            appendLine("Índice cifrado: " + (footer.encryptedIndex?.toString() ?: "bandera no canónica"))
            appendLine("Solo se leyó el footer; el índice no se analizó ni se extrajeron recursos.")
        }.trimEnd()
    }

    internal fun parse(fileSize: Long, tailOffset: Long, tail: ByteArray): Result? {
        // Validate the supplied window itself before trusting offsets found inside it.
        if (fileSize < 0L || tailOffset < 0L || tailOffset > fileSize) return null
        if (tail.size.toLong() > fileSize - tailOffset) return null
        if (tail.size < FOOTER_PREFIX_BYTES) return null
        for (position in tail.size - FOOTER_PREFIX_BYTES downTo 0) {
            val buffer = ByteBuffer.wrap(tail, position, FOOTER_PREFIX_BYTES)
                .slice().order(ByteOrder.LITTLE_ENDIAN)
            if (buffer.int != PAK_MAGIC) continue
            val version = buffer.int.toLong() and 0xFFFF_FFFFL
            val indexOffset = buffer.long
            val indexSize = buffer.long
            buffer.position(buffer.position() + 20)
            val flag = buffer.get().toInt() and 0xFF
            val footerOffset = tailOffset + position.toLong()
            val indexEnd = try { Math.addExact(indexOffset, indexSize) }
                catch (_: ArithmeticException) { continue }
            if (indexOffset < 0 || indexSize <= 0 || indexEnd > footerOffset || indexEnd > fileSize) continue
            return Result(footerOffset, version, indexOffset, indexSize, when (flag) {
                0 -> false
                1 -> true
                else -> null
            })
        }
        return null
    }
}
