package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounded, read-only PE metadata reader.
 * Reads the PE header, section table and import-name strings only.
 * It never maps, loads, executes, extracts or writes the executable.
 */
object PeMetadataInspector {
    private data class Section(val virtualAddress: Long, val virtualSize: Long, val rawOffset: Long, val rawSize: Long)

    fun inspect(resolver: ContentResolver, uri: Uri): String {
        return try {
            resolver.openFileDescriptor(uri, "r")?.use { pfd ->
                FileInputStream(pfd.fileDescriptor).channel.use { channel ->
                    fun readAt(offset: Long, size: Int): ByteBuffer {
                        require(offset >= 0 && size >= 0 && (pfd.statSize < 0 || offset + size <= pfd.statSize)) {
                            "Offset fuera del archivo"
                        }
                        val buffer = ByteBuffer.allocate(size).order(ByteOrder.LITTLE_ENDIAN)
                        channel.position(offset)
                        while (buffer.hasRemaining()) {
                            val read = channel.read(buffer)
                            if (read <= 0) error("No se pudo leer el encabezado PE completo")
                        }
                        buffer.flip()
                        return buffer
                    }
                    fun u16(offset: Long) = readAt(offset, 2).short.toInt() and 0xffff
                    fun u32(offset: Long) = readAt(offset, 4).int.toLong() and 0xffffffffL
                    fun ascii(offset: Long, max: Int = 260): String {
                        val out = StringBuilder()
                        for (i in 0 until max) {
                            val b = readAt(offset + i, 1).get().toInt() and 0xff
                            if (b == 0) break
                            if (b !in 32..126) break
                            out.append(b.toChar())
                        }
                        return out.toString()
                    }

                    require((readAt(0, 2).short.toInt() and 0xffff) == 0x5a4d) { "No es un ejecutable MZ/PE" }
                    val peOffset = u32(0x3c)
                    require(peOffset < 16L * 1024 * 1024) { "Cabecera PE fuera del rango permitido" }
                    require(u32(peOffset) == 0x00004550L) { "Firma PE no encontrada" }
                    val coff = peOffset + 4
                    val machine = u16(coff)
                    val sectionCount = u16(coff + 2)
                    val optionalSize = u16(coff + 16)
                    require(sectionCount in 1..96) { "Número de secciones PE no válido" }
                    val optional = coff + 20
                    val magic = u16(optional)
                    require(magic == 0x20b || magic == 0x10b) { "Formato PE opcional no reconocido" }
                    val is64 = magic == 0x20b
                    val subsystem = u16(optional + 68)
                    val directoryBase = optional + if (is64) 112 else 96
                    val importRva = if (optionalSize >= (if (is64) 128 else 112)) u32(directoryBase + 8) else 0L
                    val sectionTable = optional + optionalSize
                    val sections = ArrayList<Section>()
                    for (index in 0 until sectionCount) {
                        val base = sectionTable + index * 40L
                        sections.add(Section(
                            virtualAddress = u32(base + 12),
                            virtualSize = u32(base + 8),
                            rawOffset = u32(base + 20),
                            rawSize = u32(base + 16)
                        ))
                    }
                    fun rvaToOffset(rva: Long): Long {
                        val section = sections.firstOrNull {
                            rva >= it.virtualAddress && rva < it.virtualAddress + maxOf(it.virtualSize, it.rawSize)
                        } ?: error("RVA no pertenece a ninguna sección")
                        val delta = rva - section.virtualAddress
                        require(delta < section.rawSize) { "RVA no tiene datos en disco" }
                        return section.rawOffset + delta
                    }
                    val imports = linkedSetOf<String>()
                    if (importRva != 0L) {
                        val importOffset = rvaToOffset(importRva)
                        for (index in 0 until 128) {
                            val descriptor = importOffset + index * 20L
                            val originalThunk = u32(descriptor)
                            val nameRva = u32(descriptor + 12)
                            val firstThunk = u32(descriptor + 16)
                            if (originalThunk == 0L && nameRva == 0L && firstThunk == 0L) break
                            if (nameRva != 0L) imports.add(ascii(rvaToOffset(nameRva)))
                        }
                    }
                    val machineName = when (machine) {
                        0x8664 -> "x86-64 (AMD64)"
                        0x14c -> "x86 (32-bit)"
                        0xaa64 -> "ARM64"
                        0x1c4 -> "ARM Thumb-2"
                        else -> "desconocida (0x%04x)".format(machine)
                    }
                    val subsystemName = when (subsystem) {
                        2 -> "Windows GUI"
                        3 -> "Windows Console"
                        1 -> "Native"
                        else -> "otro ($subsystem)"
                    }
                    buildString {
                        appendLine("PE: $machineName")
                        appendLine("Formato: ${if (is64) "PE32+" else "PE32"}")
                        appendLine("Subsistema: $subsystemName")
                        appendLine("Secciones: $sectionCount")
                        appendLine("DLL importadas (tabla normal):")
                        if (imports.isEmpty()) appendLine("No encontradas / tabla ausente.")
                        imports.take(80).forEach { appendLine("  $it") }
                        if (imports.size > 80) appendLine("  ... y más")
                        append("Nota: inspección estática de cabeceras; no prueba compatibilidad ni ejecuta el archivo.")
                    }
                }
            } ?: "No se pudo abrir el ejecutable para lectura."
        } catch (error: Exception) {
            "No se pudo leer metadatos PE: ${error.message ?: error.javaClass.simpleName}"
        }
    }
}
