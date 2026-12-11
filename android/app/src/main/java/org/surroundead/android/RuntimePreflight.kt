package org.surroundead.android.probe

import android.system.Os
import java.io.FileNotFoundException
import java.nio.ByteBuffer
import java.nio.ByteOrder

/**
 * Read-only, SAF-backed PE dependency preflight.
 *
 * It discovers the real executable/DLL closure in the user's extracted folder.
 * It does NOT map images, bind imports, execute Windows code, or claim that
 * missing Windows system DLLs are implemented.
 */
object RuntimePreflight {
    private const val MAX_FILES = 40000
    private const val MAX_DEPTH = 32
    private const val MAX_IMPORTS = 8192
    private const val MAX_DESCRIPTORS = 4096
    private const val MAX_STRING = 512
    private const val MAX_THUNK_COUNT = 16384
    private const val MAX_TOTAL_SYMBOLS_PER_MODULE = 65536
    private const val MAX_READ = 1024 * 1024

    data class Import(val name: String, val symbols: List<String>, val ordinals: List<Int>)
    data class PeModule(
        val path: String,
        val machine: Int,
        val imageBase: Long,
        val imageSize: Long,
        val entryRva: Long,
        val imports: List<Import>,
        val delayImports: List<Import>
    )
    data class Result(
        val root: PeModule?,
        val modules: List<PeModule>,
        val unresolved: List<Pair<String, String>>,
        val errors: List<String>,
        val filesVisited: Int,
        val directoriesVisited: Int
    )

    private data class Section(val va: Long, val virtualSize: Long, val raw: Long, val rawSize: Long)

    fun inspect(folder: GameFolderAccess): String {
        val result = scan(folder)
        return format(result)
    }

    fun scan(folder: GameFolderAccess): Result {
        val paths = LinkedHashMap<String, Long?>()
        val errors = ArrayList<String>()
        val queue = ArrayDeque<Pair<String, Int>>()
        queue.add("" to 0)
        var filesVisited = 0
        var directoriesVisited = 0

        while (queue.isNotEmpty() && filesVisited < MAX_FILES) {
            val (directory, depth) = queue.removeFirst()
            if (depth > MAX_DEPTH) {
                errors += "Profundidad máxima superada: $directory"
                continue
            }
            try {
                directoriesVisited++
                for (entry in folder.list(directory)) {
                    val path = if (directory.isEmpty()) entry.name else "$directory/${entry.name}"
                    if (entry.isDirectory) queue.add(path to depth + 1)
                    else {
                        filesVisited++
                        val lower = entry.name.lowercase()
                        if (lower.endsWith(".exe") || lower.endsWith(".dll")) {
                            paths[path] = entry.sizeBytes
                        }
                    }
                    if (filesVisited >= MAX_FILES) break
                }
            } catch (error: Exception) {
                errors += "No se pudo listar '$directory': ${error.javaClass.simpleName}: ${error.message}"
            }
        }
        if (queue.isNotEmpty()) errors += "Inventario truncado al límite de $MAX_FILES archivos."

        val modules = LinkedHashMap<String, PeModule>()
        for (path in paths.keys) {
            try {
                val module = parseModule(folder, path)
                val key = module.path.substringAfterLast('/').lowercase()
                if (modules.containsKey(key)) {
                    errors += "Nombre DLL/EXE duplicado (resolución ambigua): $path"
                } else {
                    modules[key] = module
                }
            } catch (error: Exception) {
                errors += "PE no válido '$path': ${error.javaClass.simpleName}: ${error.message}"
            }
        }

        val root = modules.values.firstOrNull {
            it.path.substringAfterLast('/').equals("SurrounDead.exe", true)
        } ?: modules.values.firstOrNull {
            it.path.substringAfterLast('/').contains("surroundead", true) &&
                it.path.substringAfterLast('/').endsWith(".exe", true)
        } ?: modules.values.singleOrNull { it.path.endsWith(".exe", true) }

        val reachable = LinkedHashMap<String, PeModule>()
        val unresolved = sortedSetOf<Pair<String, String>>(compareBy<Pair<String, String>>({it.first}, {it.second}))
        if (root != null) {
            val pending = ArrayDeque<PeModule>()
            pending.add(root)
            while (pending.isNotEmpty() && reachable.size < MAX_FILES) {
                val current = pending.removeFirst()
                val currentKey = current.path.substringAfterLast('/').lowercase()
                if (reachable.putIfAbsent(currentKey, current) != null) continue
                for (dependency in current.imports + current.delayImports) {
                    val depName = dependency.name.lowercase()
                    val found = modules[depName]
                    if (found != null) pending.add(found)
                    else unresolved += current.path to dependency.name
                }
            }
        }
        return Result(root, reachable.values.toList(), unresolved.toList(), errors, filesVisited, directoriesVisited)
    }

    private fun parseModule(folder: GameFolderAccess, path: String): PeModule {
        folder.openReadOnly(path).use { pfd ->
            val size = pfd.statSize
            require(size >= 0x100) { "Archivo demasiado pequeño." }
            fun read(offset: Long, length: Int): ByteArray {
                require(offset >= 0 && length in 0..MAX_READ && offset <= size && length.toLong() <= size - offset) {
                    "Lectura PE fuera del archivo."
                }
                val out = ByteArray(length)
                var done = 0
                while (done < length) {
                    val count = Os.pread(pfd.fileDescriptor, out, done, length - done, offset + done)
                    if (count <= 0) throw FileNotFoundException("Lectura PE incompleta en $offset.")
                    done += count
                }
                return out
            }
            fun u16(offset: Long) = ByteBuffer.wrap(read(offset, 2)).order(ByteOrder.LITTLE_ENDIAN).short.toInt() and 0xffff
            fun u32(offset: Long) = ByteBuffer.wrap(read(offset, 4)).order(ByteOrder.LITTLE_ENDIAN).int.toLong() and 0xffff_ffffL
            fun u64(offset: Long) = ByteBuffer.wrap(read(offset, 8)).order(ByteOrder.LITTLE_ENDIAN).long

            require(u16(0) == 0x5a4d) { "Firma MZ ausente." }
            val pe = u32(0x3c)
            require(pe <= 16L * 1024 * 1024 && u32(pe) == 0x4550L) { "Firma PE ausente o fuera de límites." }
            val coff = pe + 4
            val machine = u16(coff)
            val sectionsCount = u16(coff + 2)
            val optionalSize = u16(coff + 16)
            require(sectionsCount in 1..96) { "Número de secciones inválido." }
            val optional = coff + 20
            val magic = u16(optional)
            require(magic == 0x20b) { "El módulo no es PE32+." }
            require(optionalSize >= 112) { "Cabecera opcional truncada." }
            val entryRva = u32(optional + 16)
            val imageBase = u64(optional + 24)
            val imageSize = u32(optional + 56)
            val sizeHeaders = u32(optional + 60)
            val directoryCount = minOf(u32(optional + 108), 16L, ((optionalSize - 112) / 8).toLong())
            val dirs = optional + 112
            val sections = ArrayList<Section>()
            for (i in 0 until sectionsCount) {
                val base = optional + optionalSize + i * 40L
                sections += Section(u32(base + 12), u32(base + 8), u32(base + 20), u32(base + 16))
            }
            fun rvaOffset(rva: Long): Long {
                require(rva >= 0 && rva < imageSize) { "RVA fuera de SizeOfImage." }
                if (rva < sizeHeaders) return rva
                val section = sections.firstOrNull {
                    rva >= it.va && rva - it.va < maxOf(it.virtualSize, it.rawSize)
                } ?: error("RVA no pertenece a sección.")
                val delta = rva - section.va
                require(delta < section.rawSize) { "RVA sin datos en disco." }
                return section.raw + delta
            }
            fun cString(rva: Long): String {
                val offset = rvaOffset(rva)
                val available = minOf(MAX_STRING.toLong(), size - offset).toInt()
                val bytes = read(offset, available)
                val terminator = bytes.indexOf(0)
                require(terminator in 1 until MAX_STRING) { "Cadena PE vacía o demasiado larga." }
                require(bytes.take(terminator).all { (it.toInt() and 0xff) in 32..126 }) {
                    "Cadena PE no ASCII."
                }
                return String(bytes, 0, terminator, Charsets.US_ASCII)
            }
            fun imports(directoryIndex: Int, delay: Boolean): List<Import> {
                if (directoryCount <= directoryIndex) return emptyList()
                val directory = dirs + directoryIndex * 8L
                val tableRva = u32(directory)
                val tableSize = u32(directory + 4)
                if (tableRva == 0L || tableSize == 0L) return emptyList()
                val descriptorBytes = if (delay) 32L else 20L
                val countLimit = minOf(tableSize / descriptorBytes, MAX_DESCRIPTORS.toLong()).toInt()
                val result = ArrayList<Import>()
                var totalSymbols = 0
                var terminated = false
                for (index in 0 until countLimit) {
                    val d = rvaOffset(tableRva + index * descriptorBytes)
                    val fields = if (delay) LongArray(8) { u32(d + it * 4L) } else LongArray(5) { u32(d + it * 4L) }
                    if (fields.all { it == 0L }) { terminated = true; break }
                    val nameRva = if (delay) {
                        require(fields[0] and 1L == 1L) { "Delay import usa VA legacy no soportada." }
                        fields[1]
                    } else fields[3]
                    val lookupRva = if (delay) {
                        if (fields[4] != 0L) fields[4] else fields[3]
                    } else if (fields[0] != 0L) fields[0] else fields[4]
                    require(nameRva != 0L && lookupRva != 0L) { "Descriptor de importación sin nombre o tabla thunk." }
                    val dllName = cString(nameRva)
                    val thunkStart = rvaOffset(lookupRva)
                    val symbolNames = ArrayList<String>()
                    val ordinalValues = ArrayList<Int>()
                    var thunkIndex = 0
                    while (thunkIndex < MAX_THUNK_COUNT) {
                        val value = u64(thunkStart + thunkIndex * 8L)
                        if (value == 0L) break
                        if (value < 0L) {
                            ordinalValues += (value and 0xffffL).toInt()
                        } else {
                            symbolNames += cString(value + 2L)
                        }
                        thunkIndex++
                    }
                    require(thunkIndex < MAX_THUNK_COUNT) { "Tabla thunk no terminada o demasiado grande." }
                    totalSymbols = Math.addExact(totalSymbols, thunkIndex)
                    require(totalSymbols <= MAX_TOTAL_SYMBOLS_PER_MODULE) { "Demasiados símbolos importados en un módulo." }
                    result += Import(dllName, symbolNames, ordinalValues)
                    require(result.size <= MAX_IMPORTS) { "Demasiadas DLL importadas." }
                }
                require(terminated || countLimit == 0) { "Tabla de importación sin descriptor final." }
                return result
            }
            require(machine == 0x8664) { "La arquitectura PE no es AMD64 (0x8664)." }
            return PeModule(path, machine, imageBase, imageSize, entryRva,
                imports(1, false), imports(13, true))
        }
    }

    fun format(result: Result): String = buildString {
        appendLine("PREPARACIÓN DEL RUNTIME — LECTURA SOLAMENTE")
        appendLine("Archivos examinados: ${result.filesVisited}")
        appendLine("Carpetas examinadas: ${result.directoriesVisited}")
        appendLine("Módulos PE32+ AMD64 válidos: ${result.modules.size}")
        appendLine("Ejecutable principal: ${result.root?.path ?: "NO ENCONTRADO"}")
        if (result.root != null) {
            appendLine("Base preferida: 0x${result.root.imageBase.toULong().toString(16)}")
            appendLine("SizeOfImage: ${result.root.imageSize}")
            appendLine("Entry RVA: 0x${result.root.entryRva.toString(16)}")
        }
        appendLine()
        appendLine("CIERRE DE DEPENDENCIAS ALCANZABLE")
        result.modules.take(128).forEach { module ->
            appendLine("${module.path}: imports=${module.imports.size}, delay=${module.delayImports.size}")
            (module.imports + module.delayImports).take(64).forEach { dependency ->
                appendLine("  ${dependency.name}: ${dependency.symbols.size} names, ${dependency.ordinals.size} ordinals")
                dependency.symbols.take(20).forEach { appendLine("    $it") }
                if (dependency.symbols.size > 20) appendLine("    ... nombres truncados")
                dependency.ordinals.take(10).forEach { appendLine("    ordinal #$it") }
                if (dependency.ordinals.size > 10) appendLine("    ... ordinales truncados")
            }
        }
        if (result.modules.size > 128) appendLine("... módulos omitidos por límite de informe")
        appendLine()
        appendLine("DLL NO ENCONTRADAS EN LA CARPETA (${result.unresolved.size})")
        result.unresolved.take(300).forEach { (from, dependency) -> appendLine("$from -> $dependency") }
        if (result.unresolved.size > 300) appendLine("... lista truncada")
        appendLine()
        appendLine("ERRORES DE INVENTARIO/PE (${result.errors.size})")
        result.errors.take(100).forEach(::appendLine)
        if (result.errors.size > 100) appendLine("... lista truncada")
        appendLine()
        appendLine("IMPORTANTE: este análisis descubre dependencias reales, pero no carga DLL, no resuelve APIs de Windows, no traduce instrucciones ni ejecuta el juego. Las DLL del sistema que falten requieren servicios compatibles implementados en el runtime.")
    }
}
