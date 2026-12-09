package com.fastfiles.fs

import android.content.Context
import android.database.ContentObserver
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.MediaStore
import java.util.concurrent.CopyOnWriteArraySet

/**
 * Watches MediaStore external URI for file changes and notifies subscribed clients
 * for FS_EVENTS (0x30).
 */
class StorageObserver(private val context: Context) {

    interface Listener {
        fun onFsEvent(kind: String, path: String)
    }

    private val listeners = CopyOnWriteArraySet<Listener>()
    private var registered = false

    private val observer = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean, uri: Uri?) {
            val path = uri?.toString() ?: "external"
            for (listener in listeners) {
                listener.onFsEvent("MODIFIED", path)
            }
        }
    }

    fun subscribe(listener: Listener) {
        listeners.add(listener)
        if (!registered) {
            context.contentResolver.registerContentObserver(
                MediaStore.Files.getContentUri("external"),
                true,
                observer
            )
            registered = true
        }
    }

    fun unsubscribe(listener: Listener) {
        listeners.remove(listener)
        if (listeners.isEmpty() && registered) {
            context.contentResolver.unregisterContentObserver(observer)
            registered = false
        }
    }

    fun release() {
        listeners.clear()
        if (registered) {
            context.contentResolver.unregisterContentObserver(observer)
            registered = false
        }
    }
}
