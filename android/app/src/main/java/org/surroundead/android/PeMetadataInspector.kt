package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import java.io.FileInputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Bounded, read-only PE metadata reader.
 *
 * Reads PE headers, sections, imported DLLs and imported symbols from the
 * normal and delay-load tables. It never maps, loads, executes, extracts or
 * writes the executable.
 */
object PeMetadataInspector {
    private data class Section(
        val name: String,
        val virtualAddress: Long,
        val virtualSize: Long,
        val rawOffset: Long,
        val rawSize: Long
    )

    private data class ImportedSymbol(val name: String, val iatRva: Long)
    private data class ImportedLibrary(val name: String, val symbols: List<ImportedSymbol>)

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
                            val count = channel.read(buffer)
                            if (count <= 0) error("No se pudo leer el encabezado PE completo")
                        }
                        buffer.flip()
                        return buffer
                    }

                    fun u16(offset: Long) = readAt(offset, 2).short.toInt() and 0xffff
                    fun u32(offset: Long) = readAt(offset, 4).int.toLong() and 0xffffffffL
                    fun u64(offset: Long) = readAt(offset, 8).long
                    fun ascii(offset: Long, max: Int = 260): String {
                        val result = StringBuilder()
                        for (index in 0 until max) {
                            val value = readAt(offset + index, 1).get().toInt() and 0xff
                            if (value == 0) break
                            if (value !in 32..126) break
                            result.append(value.toChar())
                        }
                        return result.toString()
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
                    val dllCharacteristics = u16(optional + 70)
                    val fileCharacteristics = u16(coff + 18)
                    val timestamp = u32(coff + 4)
                    val entryRva = u32(optional + 16)
                    val sizeOfImage = u32(optional + 56)
                    val sizeOfHeaders = u32(optional + 60)
                    val imageBase = if (is64) u64(optional + 24) else u32(optional + 28)
                    val directoryBase = optional + minimumOptional
                    val directoryCount = u32(optional + if (is64) 108 else 92)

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
                        sections.add(
                            Section(
                                name = name,
                                virtualAddress = u32(base + 12),
                                virtualSize = u32(base + 8),
                                rawOffset = u32(base + 20),
                                rawSize = u32(base + 16)
                            )
                        )
                    }

                    fun rvaToOffset(rva: Long): Long {
                        require(rva >= 0) { "RVA negativo" }
                        if (rva < sizeOfHeaders) return rva
                        val section = sections.firstOrNull {
                            rva >= it.virtualAddress &&
                                rva - it.virtualAddress < maxOf(it.virtualSize, it.rawSize)
                        } ?: error("RVA 0x${rva.toString(16)} no pertenece a una sección")
                        val delta = rva - section.virtualAddress
                        require(delta < section.rawSize) { "RVA sin datos en disco" }
                        return section.rawOffset + delta
                    }

                    fun importTable(
                        tableRva: Long,
                        tableSize: Long,
                        descriptorSize: Int,
                        nameFieldOffset: Long,
                        thunkFieldOffset: Long,
                        iatFieldOffset: Long,
                        isDelayTable: Boolean
                    ): List<ImportedLibrary> {
                        if (tableRva == 0L || tableSize < descriptorSize.toLong()) return emptyList()
                        val tableOffset = rvaToOffset(tableRva)
                        val descriptorLimit = minOf(256L, tableSize / descriptorSize).toInt()
                        val libraries = ArrayList<ImportedLibrary>()
                        val thunkSize = if (is64) 8L else 4L
                        val ordinalFlag = if (is64) Long.MIN_VALUE else 0x80000000L
                        val ordinalMask = 0xffffL

                        for (descriptorIndex in 0 until descriptorLimit) {
                            val descriptor = tableOffset + descriptorIndex * descriptorSize
                            val fields = (0 until descriptorSize step 4).map { u32(descriptor + it) }
                            if (fields.all { it == 0L }) break

                            val rawName = u32(descriptor + nameFieldOffset)
                            if (rawName == 0L) continue
                            val nameRva = if (isDelayTable && (fields[0] and 1L) == 0L) {
                                rawName - imageBase
                            } else rawName
                            if (nameRva <= 0) continue
                            val libraryName = ascii(rvaToOffset(nameRva))
                            if (libraryName.isBlank()) continue

                            val rawThunk = u32(descriptor + thunkFieldOffset)
                            val fallbackThunk = if (!isDelayTable && rawThunk == 0L) {
                                u32(descriptor + 16)
                            } else rawThunk
                            val rawIat = u32(descriptor + iatFieldOffset)
                            val iatBaseRva = if (isDelayTable && (fields[0] and 1L) == 0L) {
                                rawIat - imageBase
                            } else rawIat
                            if (iatBaseRva <= 0L) {
                                libraries.add(ImportedLibrary(libraryName, emptyList()))
                                continue
                            }
                            if (fallbackThunk == 0L) {
                                libraries.add(ImportedLibrary(libraryName, emptyList()))
                                continue
                            }

                            // IMAGE_DELAYLOAD_DESCRIPTOR stores VAs when grAttrs.RvaBased is clear.
                            val thunkTableRva = if (isDelayTable && (fields[0] and 1L) == 0L) {
                                fallbackThunk - imageBase
                            } else fallbackThunk
                            if (thunkTableRva <= 0L) {
                                libraries.add(ImportedLibrary(libraryName, emptyList()))
                                continue
                            }
                            val thunkOffset = rvaToOffset(thunkTableRva)
                            val symbols = ArrayList<ImportedSymbol>()
                            for (thunkIndex in 0 until 4096) {
                                val entryOffset = thunkOffset + thunkIndex * thunkSize
                                val value = if (is64) u64(entryOffset) else u32(entryOffset)
                                if (value == 0L) break
                                if ((value and ordinalFlag) != 0L) {
                                    val slotRva = Math.addExact(iatBaseRva, Math.multiplyExact(thunkIndex.toLong(), thunkSize))
                                    rvaToOffset(slotRva)
                                    symbols.add(ImportedSymbol("ordinal #${value and ordinalMask}", slotRva))
                                } else {
                                    // Delay-load INT entries are also VAs in non-RVA-based descriptors.
                                    val importNameRva = if (isDelayTable && (fields[0] and 1L) == 0L) {
                                        value - imageBase
                                    } else value
                                    if (importNameRva <= 0L) continue
                                    val importName = try {
                                        ascii(rvaToOffset(importNameRva) + 2, 180)
                                    } catch (_: Exception) {
                                        val slotRva = Math.addExact(iatBaseRva, Math.multiplyExact(thunkIndex.toLong(), thunkSize))
                                        symbols.add(ImportedSymbol("nombre no disponible (IAT enlazada o RVA no válido)", slotRva))
                                        break
                                    }
                                    if (importName.isNotBlank()) {
                                        val slotRva = Math.addExact(iatBaseRva, Math.multiplyExact(thunkIndex.toLong(), thunkSize))
                                        rvaToOffset(slotRva)
                                        symbols.add(ImportedSymbol(importName, slotRva))
                                    }
                                }
                            }
                            libraries.add(ImportedLibrary(libraryName, symbols))
                        }
                        return libraries
                    }

                    val normalDirectory = directory(1)
                    val normal = importTable(
                        normalDirectory.first, normalDirectory.second, 20, 12, 0, 16, false
                    )
                    val delayDirectory = directory(13)
                    val delay = importTable(
                        delayDirectory.first, delayDirectory.second, 32, 4, 16, 12, true
                    )
                    val exceptionDirectory = directory(3)
                    val runtimeFunctionCount = if (exceptionDirectory.first != 0L) {
                        (exceptionDirectory.second / 12L).coerceAtMost(1_000_000L)
                    } else 0L

                    // Count base-relocation entries by type; this is inventory only, not relocation.
                    val relocationCounts = sortedMapOf<Int, Long>()
                    val relocationDirectory = directory(5)
                    if (relocationDirectory.first != 0L && relocationDirectory.second >= 8L) {
                        var cursor = rvaToOffset(relocationDirectory.first)
                        val end = cursor + relocationDirectory.second.coerceAtMost(64L * 1024 * 1024)
                        var blocks = 0
                        while (cursor + 8L <= end && blocks++ < 100_000) {
                            val pageRva = u32(cursor)
                            val blockSize = u32(cursor + 4)
                            if (pageRva == 0L && blockSize == 0L) break
                            require(blockSize >= 8L && blockSize % 2L == 0L && cursor + blockSize <= end) {
                                "Bloque de relocación PE no válido"
                            }
                            var entry = cursor + 8L
                            while (entry + 2L <= cursor + blockSize) {
                                val item = u16(entry)
                                val type = item ushr 12
                                relocationCounts[type] = (relocationCounts[type] ?: 0L) + 1L
                                entry += 2L
                            }
                            cursor += blockSize
                        }
                    }

                    // TLS directory contains VAs; enumerate only a bounded callback array.
                    val tlsDirectory = directory(9)
                    var tlsCallbackCount = 0
                    if (tlsDirectory.first != 0L) {
                        val tlsOffset = rvaToOffset(tlsDirectory.first)
                        val callbacksVa = if (is64) u64(tlsOffset + 24) else u32(tlsOffset + 12)
                        if (callbacksVa != 0L) {
                            val callbacksRva = callbacksVa - imageBase
                            if (callbacksRva > 0L) {
                                val callbacksOffset = rvaToOffset(callbacksRva)
                                val pointerSize = if (is64) 8L else 4L
                                for (index in 0 until 256) {
                                    val callback = if (is64) u64(callbacksOffset + index * pointerSize)
                                                   else u32(callbacksOffset + index * pointerSize)
                                    if (callback == 0L) break
                                    tlsCallbackCount++
                                }
                            }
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
                        appendLine("COFF characteristics: 0x${fileCharacteristics.toString(16)}")
                        appendLine("DLL characteristics: 0x${dllCharacteristics.toString(16)}")
                        appendLine("Timestamp PE: $timestamp")
                        appendLine("ImageBase: 0x${java.lang.Long.toUnsignedString(imageBase, 16)}")
                        appendLine("SizeOfImage: $sizeOfImage; SizeOfHeaders: $sizeOfHeaders")
                        appendLine("Entry point RVA: 0x${entryRva.toString(16)}")
                        appendLine("Secciones: $sectionCount")
                        sections.forEach {
                            appendLine("  ${it.name}: RVA=0x${it.virtualAddress.toString(16)}, virtual=${it.virtualSize}, raw=${it.rawSize}")
                        }
                        appendLine("Entradas .pdata (rangos de funciones aproximados): $runtimeFunctionCount")
                        appendLine("Callbacks TLS detectados (máx. 256): $tlsCallbackCount")
                        appendLine("Relocations por tipo: " + if (relocationCounts.isEmpty()) "no encontradas" else
                            relocationCounts.entries.joinToString { (type, count) -> "tipo $type=$count" })
                        appendLine("DLL importadas normalmente: ${normal.size}")
                        normal.forEach { library ->
                            appendLine("  ${library.name} (${library.symbols.size} símbolos)")
                        }
                        appendLine("DLL de carga retardada: ${delay.size}")
                        delay.forEach { library ->
                            appendLine("  ${library.name} (${library.symbols.size} símbolos)")
                        }
                        appendLine("INVENTARIO DE IMPORTACIONES TSV (máx. 20.000 registros)")
                        appendLine("kind\tdll\tsymbol_or_ordinal\tiat_rva")
                        var emitted = 0
                        var truncated = false
                        for ((kind, libraries) in listOf("NORMAL" to normal, "DELAY" to delay)) {
                            for (library in libraries) {
                                for (symbol in library.symbols) {
                                    if (emitted >= 20_000) {
                                        truncated = true
                                        break
                                    }
                                    appendLine("$kind\t${library.name}\t${symbol.name}\t0x${java.lang.Long.toUnsignedString(symbol.iatRva, 16)}")
                                    emitted++
                                }
                                if (truncated) break
                            }
                            if (truncated) break
                        }
                        appendLine("Registros emitidos: $emitted")
                        if (truncated) appendLine("AVISO: inventario truncado por el límite de 20.000 registros.")
                        append("Nota: no detecta todas las llamadas LoadLibrary/GetProcAddress ni prueba compatibilidad o ejecución.")
                    }
                }
            } ?: "No se pudo abrir el ejecutable para lectura."
        } catch (error: Exception) {
            "No se pudo leer metadatos PE: ${error.message ?: error.javaClass.simpleName}"
        }
    }
}
