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
        val file = entries[key] ?: return null
        if (!file.exists()) {
            entries.remove(key)
            return null
        }
        file.setLastModified(System.currentTimeMillis())
        return file.readBytes()
    }

    fun put(key: String, bytes: ByteArray) = lock.withLock {
        val file = File(dir, key)
        val oldLen = if (file.exists()) file.length() else 0L
        file.writeBytes(bytes)
        totalBytes = totalBytes - oldLen + bytes.size.toLong()
        entries[key] = file
        evictIfNeeded()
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
