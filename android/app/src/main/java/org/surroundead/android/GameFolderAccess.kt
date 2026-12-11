package org.surroundead.android.probe

import android.content.Context
import android.net.Uri
import android.os.ParcelFileDescriptor
import android.system.Os
import android.provider.DocumentsContract
import java.io.FileNotFoundException

/** Validates a SAF-relative path before any provider query is made.
 * Empty and repeated separators are normalized for compatibility; traversal,
 * NUL and oversized path segments are rejected.
 */
internal fun validatedRelativeSegments(path: String): List<String> {
    val segments = path.split('/').filter { it.isNotEmpty() }
    require(segments.none { it == "." || it == ".." }) { "Ruta relativa no válida." }
    require(segments.all { it.length <= 255 && !it.contains(0.toChar()) }) {
        "Nombre de archivo no válido."
    }
    return segments
}

/** A provider row needed to resolve one path segment. Kept pure for unit tests. */
internal data class DocumentCandidate(
    val displayName: String,
    val documentId: String,
    val isDirectory: Boolean
)

/**
 * Resolve a segment only when exactly one child has that display name.
 * SAF providers may expose duplicate display names; choosing the first row
 * could silently open a different file than the path requested.
 */
internal fun selectUniqueDocumentCandidate(
    candidates: List<DocumentCandidate>,
    segment: String
): DocumentCandidate {
    val matches = candidates.filter { it.displayName == segment }
    if (matches.isEmpty()) throw FileNotFoundException("No existe: $segment")
    if (matches.size > 1) throw FileNotFoundException("Nombre ambiguo en el proveedor: $segment")
    return matches.single()
}
/** Validates a positional read before allocating a buffer or opening a descriptor. */
internal fun validateReadRange(offset: Long, length: Int, maxBytes: Int = 1024 * 1024) {
    require(offset >= 0L) { "El desplazamiento no puede ser negativo." }
    require(maxBytes >= 0 && length in 0..maxBytes) { "La lectura supera el límite permitido." }
    require(offset <= Long.MAX_VALUE - length.toLong()) { "Rango de lectura fuera de límites." }
}

/**
 * Read-only access to the user's existing game directory through Android's
 * Storage Access Framework. Keeps game assets outside the APK and does not
 * copy, extract, rename, or modify them.
 *
 * This is a file-access foundation. The bounded IoStore partition adapter uses this class for read-only UCAS range reads; TOC parsing, decompression, VFS mounting and game runtime remain separate components.
 */
class GameFolderAccess private constructor(
    private val context: Context,
    private val treeUri: Uri
) {
    data class Entry(val name: String, val isDirectory: Boolean, val sizeBytes: Long?)

    internal fun selectedTreeUri(): Uri = treeUri

    fun list(relativeDirectory: String = ""): List<Entry> {
        val parentId = resolveDocumentId(relativeDirectory, allowDirectory = true)
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, parentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE
        )
        val result = ArrayList<Entry>()
        context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
            val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
            val sizeCol = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
            while (cursor.moveToNext()) {
                val name = cursor.getString(nameCol) ?: continue
                val mime = cursor.getString(mimeCol) ?: ""
                val size = if (sizeCol >= 0 && !cursor.isNull(sizeCol)) cursor.getLong(sizeCol) else null
                result += Entry(name, mime == DIRECTORY_MIME, size)
            }
        } ?: throw FileNotFoundException("El proveedor no pudo listar la carpeta.")
        return result
    }

    /**
     * Opens an existing file as a read-only descriptor. The caller must close
     * the returned descriptor. Relative paths use '/' separators.
     */
    fun openReadOnly(relativeFile: String): ParcelFileDescriptor {
        val documentId = resolveDocumentId(relativeFile, allowDirectory = false)
        val documentUri = DocumentsContract.buildDocumentUriUsingTree(treeUri, documentId)
        return context.contentResolver.openFileDescriptor(documentUri, "r")
            ?: throw FileNotFoundException("No se pudo abrir: $relativeFile")
    }

    /**
     * Returns false only when the requested document is absent or its path
     * resolves to the wrong document type. Provider, permission and I/O
     * failures are allowed to propagate instead of being hidden as "missing".
     */
    fun contains(relativePath: String): Boolean = try {
        resolveDocumentId(relativePath, allowDirectory = null)
        true
    } catch (_: FileNotFoundException) {
        false
    }

    /**
     * Reads a bounded byte range without copying the whole game file.
     *
     * The document provider must expose a seekable file descriptor; providers
     * backed by pipes or virtual streams can reject positional reads. A short
     * result means EOF was reached before the requested length.
     */
    fun readAt(relativeFile: String, offset: Long, length: Int): ByteArray {
        validateReadRange(offset, length, MAX_READ_BYTES)
        if (length == 0) return ByteArray(0)

        openReadOnly(relativeFile).use { descriptor ->
            val buffer = ByteArray(length)
            var completed = 0
            while (completed < length) {
                val count = Os.pread(
                    descriptor.fileDescriptor,
                    buffer,
                    completed,
                    length - completed,
                    offset + completed.toLong()
                )
                if (count <= 0) break
                completed += count
            }
            return if (completed == buffer.size) buffer else buffer.copyOf(completed)
        }
    }

    private fun resolveDocumentId(path: String, allowDirectory: Boolean?): String {
        val segments = validatedRelativeSegments(path)
        var currentId = DocumentsContract.getTreeDocumentId(treeUri)
        var lastIsDirectory = true

        for (segment in segments) {
            val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(treeUri, currentId)
            val projection = arrayOf(
                DocumentsContract.Document.COLUMN_DOCUMENT_ID,
                DocumentsContract.Document.COLUMN_DISPLAY_NAME,
                DocumentsContract.Document.COLUMN_MIME_TYPE
            )
            val candidates = ArrayList<DocumentCandidate>()
            context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
                val idCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
                val nameCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
                val mimeCol = cursor.getColumnIndexOrThrow(DocumentsContract.Document.COLUMN_MIME_TYPE)
                while (cursor.moveToNext()) {
                    val displayName = cursor.getString(nameCol) ?: continue
                    val documentId = cursor.getString(idCol) ?: continue
                    candidates += DocumentCandidate(
                        displayName = displayName,
                        documentId = documentId,
                        isDirectory = cursor.getString(mimeCol) == DIRECTORY_MIME
                    )
                }
            } ?: throw FileNotFoundException("No se pudo consultar la carpeta.")
            val match = selectUniqueDocumentCandidate(candidates, segment)
            currentId = match.documentId
            lastIsDirectory = match.isDirectory
        }

        if (allowDirectory == true && !lastIsDirectory) {
            throw FileNotFoundException("La ruta no es una carpeta.")
        }
        if (allowDirectory == false && lastIsDirectory) {
            throw FileNotFoundException("La ruta no es un archivo.")
        }
        return currentId
    }

    companion object {
        private const val PREFS = "surroundead_game_folder"
        private const val TREE_URI = "tree_uri"
        private const val DIRECTORY_MIME = "vnd.android.document/directory"
        internal const val MAX_POSITIONAL_READ = 1024 * 1024
        private const val MAX_READ_BYTES = MAX_POSITIONAL_READ

        /** Call with the URI returned by ACTION_OPEN_DOCUMENT_TREE. */
        fun remember(context: Context, uri: Uri): GameFolderAccess {
            context.contentResolver.takePersistableUriPermission(
                uri,
                android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION
            )
            context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .edit()
                .putString(TREE_URI, uri.toString())
                .apply()
            return GameFolderAccess(context.applicationContext, uri)
        }

        /** Revokes this app's persisted read access and forgets the selected folder. */
        fun forget(context: Context) {
            val preferences = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val value = preferences.getString(TREE_URI, null)
            if (value != null) {
                val uri = Uri.parse(value)
                try {
                    context.contentResolver.releasePersistableUriPermission(
                        uri,
                        android.content.Intent.FLAG_GRANT_READ_URI_PERMISSION
                    )
                } catch (_: SecurityException) {
                    // Permission may already have been revoked by Android/provider.
                }
            }
            preferences.edit().remove(TREE_URI).apply()
        }

        /** Reopens the previously selected folder without asking again. */
        fun remembered(context: Context): GameFolderAccess? {
            val value = context.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
                .getString(TREE_URI, null) ?: return null
            val uri = Uri.parse(value)
            val permissionHeld = context.contentResolver.persistedUriPermissions.any {
                it.uri == uri && it.isReadPermission
            }
            return if (permissionHeld) GameFolderAccess(context.applicationContext, uri) else null
        }
    }
}
