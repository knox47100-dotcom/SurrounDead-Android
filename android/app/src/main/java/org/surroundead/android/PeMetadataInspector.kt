package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounded, read-only PE metadata reader.
 *
 * Reads PE headers, section metadata, normal imports, delay-load imports and
 * the exception-directory entry count. It never maps, loads, executes,
 * extracts or writes the executable.
 */
object PeMetadataInspector {
    private data class Section(
        val name: String,
        val virtualAddress: Long,
        val virtualSize: Long,
        val rawOffset: Long,
        val rawSize: Long
    )

    fun inspect(resolver: ContentResolver, uri: Uri): String {
        return try {
            resolver.openFileDescriptor(uri, "r")?.use { pfd ->
                FileInputStream(pfd.fileDescriptor).channel.use { channel ->
                    fun readAt(offset: Long, size: Int): ByteBuffer {
                        require(offset >= 0 && size >= 0) { "Offset PE negativo" }
                        if (pfd.statSize >= 0) {
                            require(offset <= pfd.statSize && size.toLong() <= pfd.statSize - offset) {
                                "Offset fuera del archivo"
                            }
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
                    fun u64(offset: Long) = readAt(offset, 8).long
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

                    require(u16(0) == 0x5a4d) { "No es un ejecutable MZ/PE" }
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
                    val minimumOptional = if (is64) 112 else 96
                    require(optionalSize >= minimumOptional) { "Cabecera opcional PE truncada" }
                    val subsystem = u16(optional + 68)
                    val entryRva = u32(optional + 16)
                    val imageBase = if (is64) u64(optional + 24) else u32(optional + 28)
                    val directoryBase = optional + minimumOptional
                    val numberOfDirectoriesOffset = optional + if (is64) 108 else 92
                    val directoryCount = u32(numberOfDirectoriesOffset)

                    fun directory(index: Int): Pair<Long, Long> {
                        val requiredSize = minimumOptional + (index + 1) * 8
                        if (directoryCount <= index || optionalSize < requiredSize) return 0L to 0L
                        val offset = directoryBase + index * 8L
                        return u32(offset) to u32(offset + 4)
                    }

                    val sectionTable = optional + optionalSize
                    val sections = ArrayList<Section>()
                    for (index in 0 until sectionCount) {
                        val base = sectionTable + index * 40L
                        val nameBytes = readAt(base, 8)
                        val name = buildString {
                            repeat(8) {
                                val value = nameBytes.get().toInt() and 0xff
                                if (value != 0) append(value.toChar())
                            }
                        }
                        sections.add(Section(
                            name = name,
                            virtualAddress = u32(base + 12),
                            virtualSize = u32(base + 8),
                            rawOffset = u32(base + 20),
                            rawSize = u32(base + 16)
                        ))
                    }

                    fun rvaToOffset(rva: Long): Long {
                        require(rva > 0) { "RVA nulo" }
                        val section = sections.firstOrNull {
                            rva >= it.virtualAddress &&
                                rva - it.virtualAddress < maxOf(it.virtualSize, it.rawSize)
                        } ?: error("RVA no pertenece a ninguna sección")
                        val delta = rva - section.virtualAddress
                        require(delta < section.rawSize) { "RVA no tiene datos en disco" }
                        return section.rawOffset + delta
                    }

                    fun importNames(rva: Long, descriptorSize: Int, nameOffset: Long): List<String> {
                        if (rva == 0L) return emptyList()
                        val start = rvaToOffset(rva)
                        val found = linkedSetOf<String>()
                        for (index in 0 until 256) {
                            val descriptor = start + index * descriptorSize
                            val nameRva = u32(descriptor + nameOffset)
                            val allZero = (0 until descriptorSize step 4).all { u32(descriptor + it) == 0L }
                            if (allZero) break
                            if (nameRva != 0L) {
                                val name = ascii(rvaToOffset(nameRva))
                                if (name.isNotBlank()) found.add(name)
                            }
                        }
                        return found.toList()
                    }

                    val normalImports = importNames(directory(1).first, 20, 12)
                    val delayDirectory = directory(13)
                    val delayImports = if (delayDirectory.first == 0L) {
                        emptyList()
                    } else {
                        val start = rvaToOffset(delayDirectory.first)
                        val found = linkedSetOf<String>()
                        for (index in 0 until 256) {
                            val descriptor = start + index * 32L
                            val fields = (0 until 8).map { u32(descriptor + it * 4L) }
                            if (fields.all { it == 0L }) break
                            val attrs = fields[0]
                            val rawName = fields[1]
                            val nameRva = if ((attrs and 1L) != 0L) rawName else rawName - imageBase
                            if (nameRva > 0) {
                                val name = ascii(rvaToOffset(nameRva))
                                if (name.isNotBlank()) found.add(name)
                            }
                        }
                        found.toList()
                    }

                    val exceptionDirectory = directory(3)
                    val runtimeFunctionCount = if (exceptionDirectory.first != 0L) {
                        (exceptionDirectory.second / 12L).coerceAtMost(1_000_000L)
                    } else 0L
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
                        appendLine("ImageBase: 0x${java.lang.Long.toUnsignedString(imageBase, 16)}")
                        appendLine("Entry point RVA: 0x${entryRva.toString(16)}")
                        appendLine("Secciones: $sectionCount")
                        sections.forEach {
                            appendLine("  ${it.name}: RVA=0x${it.virtualAddress.toString(16)}, virtual=${it.virtualSize}, raw=${it.rawSize}")
                        }
                        appendLine("Entradas de excepción .pdata (estimación de rangos): $runtimeFunctionCount")
                        appendLine("DLL importadas (tabla normal): ${normalImports.size}")
                        if (normalImports.isEmpty()) appendLine("  No encontradas / tabla ausente.")
                        normalImports.take(100).forEach { appendLine("  $it") }
                        appendLine("DLL de carga retardada (delay-load): ${delayImports.size}")
                        if (delayImports.isEmpty()) appendLine("  No encontradas / tabla ausente.")
                        delayImports.take(100).forEach { appendLine("  $it") }
                        append("Nota: esto no detecta todas las llamadas LoadLibrary/GetProcAddress ni prueba compatibilidad o ejecución.")
                    }
                }
            } ?: "No se pudo abrir el ejecutable para lectura."
        } catch (error: Exception) {
            "No se pudo leer metadatos PE: ${error.message ?: error.javaClass.simpleName}"
        }
    }
}
