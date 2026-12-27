package com.fastfiles.media

import java.io.File
import java.util.concurrent.locks.ReentrantLock
import kotlin.concurrent.withLock

/**
 * 250 MB Disk LRU Cache for generated WebP thumbnails under cacheDir/thumbs.
 */
class DiskThumbCache(
    cacheDir: File,
    private val maxBytes: Long = 250L * 1024L * 1024L
) {
    private val dir = File(cacheDir, "thumbs").apply { mkdirs() }
    private val lock = ReentrantLock()
    private val entries = LinkedHashMap<String, File>(256, 0.75f, true)
    private var totalBytes = 0L

    init {
        loadExisting()
    }

    private fun loadExisting() {
        val files = dir.listFiles() ?: return
        files.sortedBy { it.lastModified() }.forEach { f ->
            if (f.isFile) {
                entries[f.name] = f
                totalBytes += f.length()
            }
        }
        evictIfNeeded()
    }

    fun get(key: String): ByteArray? = lock.withLock {
        val safeKey = sanitizeKey(key)
        val file = entries[safeKey] ?: return null
        if (!file.exists()) {
            entries.remove(safeKey)
            return null
        }
        file.setLastModified(System.currentTimeMillis())
        return file.readBytes()
    }

    fun put(key: String, bytes: ByteArray) = lock.withLock {
        val safeKey = sanitizeKey(key)
        val file = File(dir, safeKey)
        val tmp = File(dir, "$safeKey.tmp")
        val oldLen = if (file.exists()) file.length() else 0L
        tmp.writeBytes(bytes)
        if (!tmp.renameTo(file)) {
            file.writeBytes(bytes)
            tmp.delete()
        }
        totalBytes = totalBytes - oldLen + bytes.size.toLong()
        entries[safeKey] = file
        evictIfNeeded()
    }

    companion object {
        fun sanitizeKey(key: String): String {
            val cleaned = key.replace(Regex("[^a-zA-Z0-9._-]"), "_").trimStart('.')
            return cleaned.ifEmpty { "thumb" }
        }
    }

    private fun evictIfNeeded() {
        val it = entries.entries.iterator()
        while (totalBytes > maxBytes && it.hasNext()) {
            val (_, file) = it.next()
            val len = file.length()
            if (file.delete()) {
                totalBytes -= len
            }
            it.remove()
        }
    }
}
