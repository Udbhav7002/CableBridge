package com.fastfiles.fs

import android.content.ContentResolver
import android.content.Context
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import com.fastfiles.protocol.XxHash64
import org.msgpack.core.MessagePack
import java.io.ByteArrayOutputStream
import java.io.File

data class FileEntry(
    val name: String,
    val path: String,
    val isDir: Boolean,
    val size: Long,
    val mtimeMs: Long,
    val mime: String,
    val thumbKey: String
)

object CleanTreeFilter {
    private val HIDDEN_SYSTEM_DIRS = setOf("Android/data", "Android/obb", ".thumbnails", ".Trash")
    private val RAW_EXTENSIONS = setOf("dng", "arw", "cr2", "cr3", "nef", "raf", "orf", "rw2")
    private val DOC_EXTENSIONS = setOf("pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "md", "csv")

    val storageRoot: File
        get() = Environment.getExternalStorageDirectory()

    fun shouldHide(file: File, rootPath: String, showHidden: Boolean): Boolean {
        if (showHidden) return false
        val name = file.name
        if (name.startsWith(".")) return true
        val rel = file.absolutePath.removePrefix(rootPath).trimStart('/')
        if (HIDDEN_SYSTEM_DIRS.any { rel == it || rel.startsWith("$it/") }) {
            return true
        }
        return false
    }

    fun listDirectory(
        path: String,
        sortBy: String = "name",
        sortDesc: Boolean = false,
        showHidden: Boolean = false
    ): List<FileEntry> {
        val rootPath = storageRoot.absolutePath
        val dir = File(path.ifBlank { rootPath })
        if (!dir.exists() || !dir.isDirectory) return emptyList()

        val children = dir.listFiles() ?: return emptyList()
        val entries = children.mapNotNull { file ->
            if (shouldHide(file, rootPath, showHidden)) return@mapNotNull null
            toEntry(file, rootPath)
        }
        return sortEntries(entries, sortBy, sortDesc)
    }

    fun listVirtual(context: Context, category: String, showHidden: Boolean = false): List<FileEntry> {
        val rootPath = storageRoot.absolutePath
        return when (category.lowercase()) {
            "camera" -> {
                val fast = queryMediaStoreByPrefix(context.contentResolver, rootPath, "DCIM/Camera/")
                if (fast.isNotEmpty()) fast
                else listDirectory(File(storageRoot, "DCIM/Camera").absolutePath, "mtime", true, showHidden)
            }
            "screenshots" -> {
                val p1 = File(storageRoot, "Pictures/Screenshots")
                val p2 = File(storageRoot, "DCIM/Screenshots")
                val combined = LinkedHashMap<String, FileEntry>()
                listOf(p1, p2).forEach { dir ->
                    if (dir.exists() && dir.isDirectory) {
                        listDirectory(dir.absolutePath, "mtime", true, showHidden).forEach { entry ->
                            combined.putIfAbsent(File(entry.path).canonicalPath, entry)
                        }
                    }
                }
                sortEntries(combined.values.toList(), "mtime", true)
            }
            "downloads" -> listDirectory(File(storageRoot, "Download").absolutePath, "mtime", true, showHidden)
            "raw" -> queryMediaStoreByExtension(context.contentResolver, rootPath, RAW_EXTENSIONS)
            "docs" -> queryMediaStoreByExtension(context.contentResolver, rootPath, DOC_EXTENSIONS)
            "large" -> queryLargeFiles(context.contentResolver, rootPath, 100L * 1024L * 1024L)
            else -> emptyList()
        }
    }

    private fun queryMediaStoreByPrefix(
        resolver: ContentResolver,
        rootPath: String,
        relPrefix: String
    ): List<FileEntry> {
        val results = mutableListOf<FileEntry>()
        val absPrefix = "${rootPath.trimEnd('/')}/$relPrefix"
        val uri = MediaStore.Files.getContentUri("external")
        val projection = arrayOf(
            MediaStore.Files.FileColumns.DATA,
            MediaStore.Files.FileColumns.DISPLAY_NAME,
            MediaStore.Files.FileColumns.SIZE,
            MediaStore.Files.FileColumns.DATE_MODIFIED,
            MediaStore.Files.FileColumns.MIME_TYPE
        )
        val selection = "${MediaStore.Files.FileColumns.DATA} LIKE ? AND ${MediaStore.Files.FileColumns.SIZE} > 0"
        val args = arrayOf("$absPrefix%")
        resolver.query(uri, projection, selection, args, "${MediaStore.Files.FileColumns.DATE_MODIFIED} DESC")?.use { cursor ->
            val dataCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.DATA)
            val nameCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.DISPLAY_NAME)
            val sizeCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.SIZE)
            val mtimeCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.DATE_MODIFIED)
            val mimeCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.MIME_TYPE)
            while (cursor.moveToNext() && results.size < 3000) {
                val filePath = cursor.getString(dataCol) ?: continue
                val name = cursor.getString(nameCol) ?: filePath.substringAfterLast('/')
                if (name.startsWith(".")) continue
                val size = cursor.getLong(sizeCol)
                val mtimeMs = cursor.getLong(mtimeCol) * 1000L
                val mime = cursor.getString(mimeCol)?.takeIf { it.isNotBlank() } ?: guessMime(name)
                val rel = filePath.removePrefix(rootPath)
                val thumbKey = java.lang.Long.toUnsignedString(XxHash64.hashString("$rel:$size:$mtimeMs"), 16)
                results.add(FileEntry(name, filePath, false, size, mtimeMs, mime, thumbKey))
            }
        }
        return results
    }

    private fun queryMediaStoreByExtension(
        resolver: ContentResolver,
        rootPath: String,
        extensions: Set<String>
    ): List<FileEntry> {
        val results = mutableListOf<FileEntry>()
        val uri = MediaStore.Files.getContentUri("external")
        val projection = arrayOf(MediaStore.Files.FileColumns.DATA)
        val sortedExts = extensions.sorted()
        val selection = sortedExts.joinToString(" OR ") { "LOWER(${MediaStore.Files.FileColumns.DATA}) LIKE ?" }
        val args = sortedExts.map { "%.$it" }.toTypedArray()
        resolver.query(uri, projection, selection, args, "${MediaStore.Files.FileColumns.DATE_MODIFIED} DESC")?.use { cursor ->
            val dataCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.DATA)
            while (cursor.moveToNext() && results.size < 2000) {
                val filePath = cursor.getString(dataCol) ?: continue
                val file = File(filePath)
                if (file.exists() && file.isFile) {
                    results.add(toEntry(file, rootPath))
                }
            }
        }
        return results
    }

    private fun queryLargeFiles(
        resolver: ContentResolver,
        rootPath: String,
        minBytes: Long
    ): List<FileEntry> {
        val results = mutableListOf<FileEntry>()
        val uri = MediaStore.Files.getContentUri("external")
        val projection = arrayOf(MediaStore.Files.FileColumns.DATA)
        val selection = "${MediaStore.Files.FileColumns.SIZE} >= ?"
        val args = arrayOf(minBytes.toString())
        resolver.query(uri, projection, selection, args, "${MediaStore.Files.FileColumns.SIZE} DESC")?.use { cursor ->
            val dataCol = cursor.getColumnIndexOrThrow(MediaStore.Files.FileColumns.DATA)
            while (cursor.moveToNext() && results.size < 500) {
                val filePath = cursor.getString(dataCol) ?: continue
                val file = File(filePath)
                if (file.exists() && file.isFile) {
                    results.add(toEntry(file, rootPath))
                }
            }
        }
        return results
    }

    fun toEntry(file: File, rootPath: String): FileEntry {
        val isDir = file.isDirectory
        val size = if (isDir) 0L else file.length()
        val mtimeMs = file.lastModified()
        val rel = file.absolutePath.removePrefix(rootPath)
        val thumbKeyLong = XxHash64.hashString("$rel:$size:$mtimeMs")
        val thumbKey = java.lang.Long.toUnsignedString(thumbKeyLong, 16)
        val mime = if (isDir) "inode/directory" else guessMime(file.name)
        return FileEntry(
            name = file.name,
            path = file.absolutePath,
            isDir = isDir,
            size = size,
            mtimeMs = mtimeMs,
            mime = mime,
            thumbKey = thumbKey
        )
    }

    fun sortEntries(entries: List<FileEntry>, sortBy: String, sortDesc: Boolean): List<FileEntry> {
        val comparator = when (sortBy.lowercase()) {
            "size" -> compareBy<FileEntry> { !it.isDir }.thenBy { it.size }.thenBy { it.name.lowercase() }
            "mtime" -> compareBy<FileEntry> { !it.isDir }.thenBy { it.mtimeMs }.thenBy { it.name.lowercase() }
            "type" -> compareBy<FileEntry> { !it.isDir }.thenBy { it.mime }.thenBy { it.name.lowercase() }
            else -> compareBy<FileEntry> { !it.isDir }.thenBy { it.name.lowercase() }
        }
        val sorted = entries.sortedWith(comparator)
        return if (sortDesc) {
            val dirs = sorted.filter { it.isDir }
            val files = sorted.filter { !it.isDir }.reversed()
            dirs + files
        } else {
            sorted
        }
    }

    fun encodeEntries(entries: List<FileEntry>): ByteArray {
        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packArrayHeader(entries.size)
        for (e in entries) {
            packer.packMapHeader(7)
            packer.packString("name").packString(e.name)
            packer.packString("path").packString(e.path)
            packer.packString("isDir").packBoolean(e.isDir)
            packer.packString("size").packLong(e.size)
            packer.packString("mtimeMs").packLong(e.mtimeMs)
            packer.packString("mime").packString(e.mime)
            packer.packString("thumbKey").packString(e.thumbKey)
        }
        packer.close()
        return out.toByteArray()
    }

    private fun guessMime(name: String): String {
        val ext = name.substringAfterLast('.', "").lowercase()
        return when (ext) {
            "jpg", "jpeg" -> "image/jpeg"
            "png" -> "image/png"
            "webp" -> "image/webp"
            "heic", "heif" -> "image/heic"
            "gif" -> "image/gif"
            "mp4", "m4v" -> "video/mp4"
            "mov" -> "video/quicktime"
            "mkv" -> "video/x-matroska"
            "webm" -> "video/webm"
            "pdf" -> "application/pdf"
            "apk" -> "application/vnd.android.package-archive"
            "zip" -> "application/zip"
            "docx" -> "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
            "xlsx" -> "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet"
            "pptx" -> "application/vnd.openxmlformats-officedocument.presentationml.presentation"
            in RAW_EXTENSIONS -> "image/x-raw-$ext"
            else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream"
        }
    }
}
