package com.fastfiles.service

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.net.LocalServerSocket
import android.net.LocalSocket
import android.os.BatteryManager
import android.os.Build
import android.os.IBinder
import android.os.PowerManager
import android.os.Process
import android.os.StatFs
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import com.fastfiles.R
import com.fastfiles.fs.CleanTreeFilter
import com.fastfiles.fs.PathGuard
import com.fastfiles.fs.StorageObserver
import com.fastfiles.io.DirectFileIo
import com.fastfiles.io.FileOpsHandler
import com.fastfiles.media.ThumbnailEngine
import com.fastfiles.protocol.BatchStreamer
import com.fastfiles.protocol.BinaryCodec
import com.fastfiles.protocol.Frame
import com.fastfiles.protocol.ProtocolConst
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.isActive
import kotlinx.coroutines.launch
import org.msgpack.core.MessagePack
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.OutputStream
import java.util.concurrent.atomic.AtomicInteger

class UsbFileService : Service() {

    private val serviceScope = CoroutineScope(SupervisorJob() + Dispatchers.IO)
    private var serverSocket: LocalServerSocket? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val activeTransfers = AtomicInteger(0)

    private lateinit var fileOpsHandler: FileOpsHandler
    private lateinit var thumbnailEngine: ThumbnailEngine
    private lateinit var batchStreamer: BatchStreamer
    private lateinit var storageObserver: StorageObserver

    override fun onCreate() {
        super.onCreate()
        isRunning = true

        fileOpsHandler = FileOpsHandler(applicationContext)
        thumbnailEngine = ThumbnailEngine(applicationContext)
        storageObserver = StorageObserver(applicationContext)
        batchStreamer = BatchStreamer(fileOpsHandler) { active ->
            updateWakeLock(active)
        }

        val pm = getSystemService(Context.POWER_SERVICE) as PowerManager
        wakeLock = pm.newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "FastFiles:UsbTransferLock").apply {
            setReferenceCounted(false)
        }

        val fgsType = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC
        } else {
            0
        }
        ServiceCompat.startForeground(this, NOTIFICATION_ID, createNotification(), fgsType)
        startSocketServer()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }
        return START_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        isRunning = false
        activeClients.set(0)
        runCatching { serverSocket?.close() }
        storageObserver.release()
        releaseWakeLock()
        serviceScope.cancel()
        super.onDestroy()
    }

    private fun startSocketServer() {
        serviceScope.launch {
            val server = LocalServerSocket(SOCKET_NAME)
            serverSocket = server
            while (isActive) {
                val client = runCatching { server.accept() }.getOrNull() ?: break
                launch { handleClient(client) }
            }
        }
    }

    private suspend fun handleClient(socket: LocalSocket) {
        // Restrict abstract socket access to ADB shell (UID 2000), root (0), or self.
        // Blocks arbitrary third-party apps on the device from accessing shared storage.
        val peerUid = runCatching { socket.peerCredentials.uid }.getOrDefault(-1)
        if (peerUid != Process.SHELL_UID && peerUid != 0 && peerUid != Process.myUid()) {
            runCatching { socket.close() }
            return
        }

        activeClients.incrementAndGet()
        lastClientActivityMs = System.currentTimeMillis()
        try {
            val input = socket.inputStream
            val output = socket.outputStream

            while (serviceScope.isActive) {
                val frame = BinaryCodec.readFrame(input) ?: break
                lastClientActivityMs = System.currentTimeMillis()
                try {
                    when (frame.opCode) {
                        ProtocolConst.OP_PING -> {
                            BinaryCodec.writeFrame(
                                output,
                                ProtocolConst.OP_PING,
                                ProtocolConst.FLAG_RESPONSE or ProtocolConst.FLAG_HEARTBEAT,
                                ByteArray(0)
                            )
                        }
                        ProtocolConst.OP_GET_INFO -> {
                            val info = encodeDeviceInfo()
                            BinaryCodec.writeFrame(output, ProtocolConst.OP_GET_INFO, ProtocolConst.FLAG_RESPONSE, info)
                        }
                        ProtocolConst.OP_LIST_DIR -> {
                            handleListDir(frame, output)
                        }
                        ProtocolConst.OP_LIST_VIRTUAL -> {
                            handleListVirtual(frame, output)
                        }
                        ProtocolConst.OP_GET_THUMB -> {
                            handleGetThumb(frame, output)
                        }
                        ProtocolConst.OP_STREAM_RANGE -> {
                            handleStreamRange(frame, output)
                        }
                        ProtocolConst.OP_BATCH_PULL -> {
                            batchStreamer.handleBatchPull(frame.payload, output)
                        }
                        ProtocolConst.OP_BATCH_PUSH -> {
                            batchStreamer.handleBatchPush(frame.payload, input, output)
                        }
                        ProtocolConst.OP_FILE_OPS -> {
                            val res = fileOpsHandler.handle(frame.payload)
                            BinaryCodec.writeFrame(output, ProtocolConst.OP_FILE_OPS, ProtocolConst.FLAG_RESPONSE, res)
                        }
                        ProtocolConst.OP_FS_EVENTS -> {
                            // Unsolicited frames must not share a synchronous RPC stream.
                            BinaryCodec.writeError(
                                output,
                                ProtocolConst.OP_FS_EVENTS,
                                "FS_EVENTS requires a dedicated event channel"
                            )
                        }
                        else -> {
                            BinaryCodec.writeError(output, frame.opCode, "Unsupported opcode: ${frame.opCode}")
                        }
                    }
                } catch (e: Exception) {
                    BinaryCodec.writeError(output, frame.opCode, e.message ?: e.javaClass.simpleName)
                }
            }
        } catch (_: Exception) {
            // Client disconnected or stream closed
        } finally {
            activeClients.updateAndGet { cur -> (cur - 1).coerceAtLeast(0) }
            runCatching { socket.close() }
        }
    }

    private fun handleListDir(frame: Frame, output: OutputStream) {
        val unpacker = MessagePack.newDefaultUnpacker(frame.payload)
        var path = CleanTreeFilter.storageRoot.absolutePath
        var sortBy = "name"
        var sortDesc = false
        var showHidden = false
        val mapLen = unpacker.unpackMapHeader()
        repeat(mapLen) {
            when (unpacker.unpackString()) {
                "path" -> path = unpacker.unpackString()
                "sortBy" -> sortBy = unpacker.unpackString()
                "sortDesc" -> sortDesc = unpacker.unpackBoolean()
                "showHidden" -> showHidden = unpacker.unpackBoolean()
                else -> unpacker.skipValue()
            }
        }
        val safeDir = PathGuard.resolveInsideRoot(path.ifBlank { CleanTreeFilter.storageRoot.absolutePath }, allowRoot = true)
        val entries = CleanTreeFilter.listDirectory(safeDir.absolutePath, sortBy, sortDesc, showHidden)
        val encoded = CleanTreeFilter.encodeEntries(entries)
        BinaryCodec.writeFrame(output, ProtocolConst.OP_LIST_DIR, ProtocolConst.FLAG_RESPONSE, encoded)
    }

    private fun handleListVirtual(frame: Frame, output: OutputStream) {
        val unpacker = MessagePack.newDefaultUnpacker(frame.payload)
        var category = "camera"
        var showHidden = false
        val mapLen = unpacker.unpackMapHeader()
        repeat(mapLen) {
            when (unpacker.unpackString()) {
                "category" -> category = unpacker.unpackString()
                "showHidden" -> showHidden = unpacker.unpackBoolean()
                else -> unpacker.skipValue()
            }
        }
        val entries = CleanTreeFilter.listVirtual(applicationContext, category, showHidden)
        val encoded = CleanTreeFilter.encodeEntries(entries)
        BinaryCodec.writeFrame(output, ProtocolConst.OP_LIST_VIRTUAL, ProtocolConst.FLAG_RESPONSE, encoded)
    }

    private suspend fun handleGetThumb(frame: Frame, output: OutputStream) {
        val unpacker = MessagePack.newDefaultUnpacker(frame.payload)
        var thumbKey = ""
        var path = ""
        var maxDim = 320
        val mapLen = unpacker.unpackMapHeader()
        repeat(mapLen) {
            when (unpacker.unpackString()) {
                "thumbKey" -> thumbKey = unpacker.unpackString()
                "path" -> path = unpacker.unpackString()
                "maxDim" -> maxDim = unpacker.unpackInt()
                else -> unpacker.skipValue()
            }
        }
        val safeFile = PathGuard.resolveInsideRoot(path, allowRoot = false)
        val bytes = thumbnailEngine.getThumbnail(thumbKey, safeFile.absolutePath, maxDim)
        if (bytes != null) {
            BinaryCodec.writeFrame(output, ProtocolConst.OP_GET_THUMB, ProtocolConst.FLAG_RESPONSE, bytes)
        } else {
            BinaryCodec.writeError(output, ProtocolConst.OP_GET_THUMB, "Thumbnail unavailable")
        }
    }

    private fun handleStreamRange(frame: Frame, output: OutputStream) {
        val unpacker = MessagePack.newDefaultUnpacker(frame.payload)
        var path = ""
        var offset = 0L
        var length = 0
        val mapLen = unpacker.unpackMapHeader()
        repeat(mapLen) {
            when (unpacker.unpackString()) {
                "path" -> path = unpacker.unpackString()
                "offset" -> offset = unpacker.unpackLong()
                "length" -> length = unpacker.unpackInt()
                else -> unpacker.skipValue()
            }
        }
        val safeFile = PathGuard.resolveInsideRoot(path, allowRoot = false)
        val slice = DirectFileIo.readRange(safeFile, offset.coerceAtLeast(0L), length.coerceIn(0, 4 * 1024 * 1024))
        BinaryCodec.writeFrame(output, ProtocolConst.OP_STREAM_RANGE, ProtocolConst.FLAG_RESPONSE, slice)
    }

    private fun encodeDeviceInfo(): ByteArray {
        val root = CleanTreeFilter.storageRoot
        val stat = StatFs(root.absolutePath)
        val totalBytes = stat.totalBytes
        val freeBytes = stat.availableBytes
        val bm = getSystemService(Context.BATTERY_SERVICE) as BatteryManager
        val battery = bm.getIntProperty(BatteryManager.BATTERY_PROPERTY_CAPACITY)

        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packMapHeader(9)
        packer.packString("model").packString("${Build.MANUFACTURER} ${Build.MODEL}")
        packer.packString("androidVersion").packString(Build.VERSION.RELEASE)
        packer.packString("sdkInt").packInt(Build.VERSION.SDK_INT)
        packer.packString("batteryLevel").packInt(battery)
        packer.packString("totalBytes").packLong(totalBytes)
        packer.packString("freeBytes").packLong(freeBytes)
        packer.packString("rootPath").packString(root.absolutePath)
        packer.packString("protocolVersion").packInt(2)
        packer.packString("appVersion").packString("1.0.0")
        packer.close()
        return out.toByteArray()
    }

    private fun encodeFsEvent(kind: String, path: String): ByteArray {
        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packMapHeader(2)
        packer.packString("kind").packString(kind)
        packer.packString("path").packString(path)
        packer.close()
        return out.toByteArray()
    }

    private fun decodeBoolField(payload: ByteArray, key: String, defaultVal: Boolean): Boolean {
        val unpacker = MessagePack.newDefaultUnpacker(payload)
        var result = defaultVal
        val mapLen = unpacker.unpackMapHeader()
        repeat(mapLen) {
            if (unpacker.unpackString() == key) {
                result = unpacker.unpackBoolean()
            } else {
                unpacker.skipValue()
            }
        }
        return result
    }

    @Synchronized
    private fun updateWakeLock(active: Boolean) {
        if (active) {
            if (activeTransfers.incrementAndGet() == 1) {
                wakeLock?.let { if (!it.isHeld) it.acquire(30 * 60 * 1000L) }
            }
        } else {
            if (activeTransfers.decrementAndGet() <= 0) {
                activeTransfers.set(0)
                releaseWakeLock()
            }
        }
    }

    private fun releaseWakeLock() {
        wakeLock?.let { if (it.isHeld) it.release() }
    }

    private fun createNotification(): Notification {
        val mgr = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        val channel = NotificationChannel(
            CHANNEL_ID,
            getString(R.string.service_channel_name),
            NotificationManager.IMPORTANCE_LOW
        )
        mgr.createNotificationChannel(channel)

        return NotificationCompat.Builder(this, CHANNEL_ID)
            .setContentTitle(getString(R.string.service_notification_title))
            .setContentText(getString(R.string.service_notification_text))
            .setSmallIcon(R.drawable.ic_usb_notification)
            .setOngoing(true)
            .build()
    }

    companion object {
        const val SOCKET_NAME = "cablebridge"
        const val ACTION_STOP = "com.cablebridge.agent.ACTION_STOP"
        private const val CHANNEL_ID = "cablebridge_usb_channel"
        private const val NOTIFICATION_ID = 1001

        @Volatile
        var isRunning: Boolean = false
            private set

        val activeClients = AtomicInteger(0)

        @Volatile
        var lastClientActivityMs: Long = 0L
            private set

        fun isMacConnected(): Boolean =
            isRunning && (activeClients.get() > 0 || (System.currentTimeMillis() - lastClientActivityMs) < 8_000L)
    }
}
