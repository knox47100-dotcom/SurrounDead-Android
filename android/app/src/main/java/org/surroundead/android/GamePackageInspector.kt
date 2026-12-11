package org.surroundead.android.probe

import android.content.ContentResolver
import android.net.Uri
import android.provider.DocumentsContract
import java.util.Locale

/** Read-only inventory: queries document names/types and bounded PE metadata only. */
object GamePackageInspector {
    private const val MAX_DOCUMENTS = 40000
    private const val MAX_DEPTH = 32
    private const val MAX_EXE_CANDIDATES = 24
    private const val DIRECTORY_MIME = "vnd.android.document/directory"

    fun inspect(resolver: ContentResolver, treeUri: Uri): String {
        val counts = linkedMapOf<String, Int>()
        val examples = linkedMapOf<String, MutableList<String>>()
        val exeCandidates = mutableListOf<Pair<String, Uri>>()
        val pakCandidates = mutableListOf<Triple<String, Uri, Long?>>()
        var visited = 0
        var directories = 0
        var errors = 0
        var depthLimitReached = false
        var documentLimitReached = false
        var hasUproject = false
        var hasUplugin = false
        var hasBuildCs = false
        var hasTargetCs = false
        var hasWindowsExe = false
        var hasWindowsDll = false
        var hasPak = false
        var hasIoStore = false
        var hasAndroidSo = false
        var hasSource = false
        val queue = ArrayDeque<Pair<String, Int>>()
        queue.add(DocumentsContract.getTreeDocumentId(treeUri) to 0)

        while (queue.isNotEmpty() && visited < MAX_DOCUMENTS) {
            val (parentId, depth) = queue.removeFirst()
            if (depth > MAX_DEPTH) {
                depthLimitReached = true
                continue
            }
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentId)
            val projection = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE,
                DocumentsContract.Document.COLUMN_SIZE
            )
            try {
                resolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                    val idCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                    val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                    val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
                    val sizeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
                    while (cursor.moveToNext()) {
                        if (visited >= MAX_DOCUMENTS) {
                            // A further row exists in this directory, so the inventory
                            // is definitely truncated even if the BFS queue is empty.
                            documentLimitReached = true
                            break
                        }
                        visited++
                        val id = cursor.getString(idCol) ?: continue
                        val name = cursor.getString(nameCol) ?: ""
                        val mime = cursor.getString(mimeCol) ?: ""
                        if (mime == DIRECTORY_MIME) {
                            directories++
                            if (name.equals("Source", true)) hasSource = true
                            queue.add(id to depth + 1)
                        } else {
                            val lower = name.lowercase(Locale.ROOT)
                            val ext = lower.substringAfterLast('.', "")
                            if (ext.isNotEmpty()) counts[ext] = (counts[ext] ?: 0) + 1
                            fun sample(key: String) {
                                val list = examples.getOrPut(key) { mutableListOf() }
                                if (list.size < 5) list.add(name)
                            }
                            when {
                                lower.endsWith(".uproject") -> { hasUproject = true; sample("Proyectos Unreal") }
                                lower.endsWith(".uplugin") -> { hasUplugin = true; sample("Plugins Unreal") }
                                lower.endsWith(".build.cs") -> { hasBuildCs = true; sample("Build.cs") }
                                lower.endsWith(".target.cs") -> { hasTargetCs = true; sample("Target.cs") }
                                lower.endsWith(".exe") -> {
                                    hasWindowsExe = true
                                    sample("Ejecutables Windows")
                                    if (exeCandidates.size < MAX_EXE_CANDIDATES) {
                                        exeCandidates.add(name to DocumentsContract.buildDocumentUriUsingTree(treeUri, id))
                                    }
                                }
                                lower.endsWith(".dll") -> { hasWindowsDll = true; sample("DLL de Windows") }
                                lower.endsWith(".pak") -> {
                                    hasPak = true
                                    sample("Contenedores Pak")
                                    if (pakCandidates.size < 8) {
                                        val size = if (sizeCol >= 0 && !cursor.isNull(sizeCol)) cursor.getLong(sizeCol) else null
                                        pakCandidates.add(Triple(name, DocumentsContract.buildDocumentUriUsingTree(treeUri, id), size))
                                    }
                                }
                                lower.endsWith(".utoc") || lower.endsWith(".ucas") -> { hasIoStore = true; sample("Contenedores IoStore") }
                                lower.endsWith(".so") -> { hasAndroidSo = true; sample("Bibliotecas nativas") }
                            }
                        }
                    }
                } ?: run { errors++ }
            } catch (_: Exception) {
                errors++
            }
        }

        if (visited >= MAX_DOCUMENTS && queue.isNotEmpty()) documentLimitReached = true

        val peReports = exeCandidates
            .sortedByDescending { (name, _) ->
                when {
                    name.contains("surroundead", true) -> 3
                    name.contains("shipping", true) -> 2
                    else -> 1
                }
            }
            .take(2)
            .map { (name, uri) -> "$name\n" + PeMetadataInspector.inspect(resolver, uri) }
        val pakReports = pakCandidates.map { (name, uri, size) ->
            val sizeText = if (size != null) size.toString() + " bytes" else "tamaño no informado"
            name + " (" + sizeText + ")\n" + PakFooterProbe.inspect(resolver, uri, size)
        }
        val sourceIndicators = hasUproject || hasUplugin || hasBuildCs || hasTargetCs || hasSource
        val packagedWindows = hasWindowsExe && (hasPak || hasIoStore)

        return buildString {
            appendLine("INVENTARIO DEL JUEGO — SOLO LECTURA")
            appendLine("Documentos examinados: $visited")
            appendLine("Carpetas: $directories")
            appendLine("Errores de lectura: $errors")
            if (documentLimitReached) appendLine("AVISO: se alcanzó el límite de $MAX_DOCUMENTS documentos; el inventario puede estar incompleto.")
            if (depthLimitReached) appendLine("AVISO: se alcanzó la profundidad máxima de $MAX_DEPTH carpetas; el inventario puede estar incompleto.")
            appendLine()
            appendLine("INDICADORES UNREAL")
            appendLine("Proyecto .uproject: $hasUproject")
            appendLine("Plugin .uplugin: $hasUplugin")
            appendLine("Build.cs: $hasBuildCs")
            appendLine("Target.cs: $hasTargetCs")
            appendLine("Carpeta Source: $hasSource")
            appendLine("Ejecutable Windows .exe: $hasWindowsExe")
            appendLine("Contenedores .pak: $hasPak")
            appendLine("Contenedores IoStore: $hasIoStore")
            appendLine("Bibliotecas Android .so: $hasAndroidSo")
            appendLine("DLL de Windows .dll: $hasWindowsDll")
            appendLine()
            appendLine("CLASIFICACIÓN")
            appendLine(when {
                sourceIndicators -> "Hay indicadores de proyecto/código fuente. No demuestra que exista un proyecto Android compilable."
                packagedWindows -> "Se detectó un paquete Windows. No es un proyecto Android ni convierte automáticamente el EXE."
                else -> "Evidencia insuficiente; la carpeta puede estar incompleta o el proveedor puede ocultar archivos."
            })
            appendLine()
            appendLine("ARCHIVOS POR EXTENSIÓN")
            if (counts.isEmpty()) appendLine("No se detectaron archivos.")
            counts.entries.sortedByDescending { it.value }.take(30).forEach { (ext, count) ->
                appendLine(".$ext: $count")
            }
            if (pakReports.isNotEmpty()) {
                appendLine()
                appendLine("ANÁLISIS DE FOOTER PAK (SOLO LECTURA)")
                pakReports.forEach { appendLine(it); appendLine() }
            }
            if (peReports.isNotEmpty()) {
                appendLine()
                appendLine("METADATOS PE DE LOS EJECUTABLES PRINCIPALES")
                peReports.forEach { appendLine(it); appendLine() }
            }
            if (examples.isNotEmpty()) {
                appendLine()
                appendLine("EJEMPLOS")
                examples.forEach { (kind, names) -> appendLine("$kind: ${names.joinToString()}") }
            }
            appendLine()
            appendLine("SEGURIDAD: se consultaron nombres/tipos y se leyeron únicamente cabeceras PE, tablas de importación y nombres de símbolos de hasta dos EXE. No se ejecutaron, extrajeron, modificaron, renombraron ni eliminaron archivos.")
        }
    }
}
