package com.fastfiles.io

import android.content.Context
import android.media.MediaScannerConnection
import com.fastfiles.fs.CleanTreeFilter
import com.fastfiles.protocol.XxHash64
import org.msgpack.core.MessagePack
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.Files
import java.nio.file.StandardCopyOption

data class FileOpRequest(
    val action: String,
    val sources: List<String>,
    val dest: String?,
    val newName: String?
)

class FileOpsHandler(private val context: Context) {

    fun handle(payload: ByteArray): ByteArray {
        val req = decodeRequest(payload)
        var affected = 0
        var errorMsg: String? = null
        val scanPaths = mutableListOf<String>()

        try {
            when (req.action.uppercase()) {
                "MKDIR" -> {
                    val target = req.dest ?: req.sources.firstOrNull()
                        ?: throw IllegalArgumentException("Missing directory path")
                    val dir = File(target)
                    if (!dir.exists() && !dir.mkdirs()) {
                        throw IllegalStateException("Failed to create directory: $target")
                    }
                    affected = 1
                }
                "RENAME" -> {
                    val srcPath = req.sources.firstOrNull() ?: throw IllegalArgumentException("Missing source")
                    val newName = req.newName ?: throw IllegalArgumentException("Missing newName")
                    val src = File(srcPath)
                    val dst = File(src.parentFile, newName)
                    if (dst.exists()) throw IllegalStateException("Target already exists: ${dst.name}")
                    if (!src.renameTo(dst)) throw IllegalStateException("Rename failed")
                    affected = 1
                    scanPaths.add(src.absolutePath)
                    scanPaths.add(dst.absolutePath)
                }
                "MOVE" -> {
                    val destDir = File(req.dest ?: throw IllegalArgumentException("Missing dest"))
                    if (!destDir.exists()) destDir.mkdirs()
                    for (srcPath in req.sources) {
                        val src = File(srcPath)
                        if (!src.exists()) continue
                        val dst = resolveUniqueOrTarget(destDir, src.name, allowOverwrite = false)
                        if (dst.absolutePath.startsWith(src.absolutePath + File.separator)) {
                            throw IllegalArgumentException("Cannot move folder into itself")
                        }
                        if (!src.renameTo(dst)) {
                            Files.move(src.toPath(), dst.toPath(), StandardCopyOption.ATOMIC_MOVE)
                        }
                        affected++
                        scanPaths.add(src.absolutePath)
                        scanPaths.add(dst.absolutePath)
                    }
                }
                "COPY" -> {
                    val destDir = File(req.dest ?: throw IllegalArgumentException("Missing dest"))
                    if (!destDir.exists()) destDir.mkdirs()
                    for (srcPath in req.sources) {
                        val src = File(srcPath)
                        if (!src.exists()) continue
                        val dst = if (src.parentFile?.absolutePath == destDir.absolutePath) {
                            buildCopyName(destDir, src.name)
                        } else {
                            File(destDir, src.name)
                        }
                        if (dst.absolutePath.startsWith(src.absolutePath + File.separator)) {
                            throw IllegalArgumentException("Cannot copy folder into itself")
                        }
                        copyRecursive(src, dst, scanPaths)
                        affected++
                    }
                }
                "DELETE" -> {
                    for (srcPath in req.sources) {
                        val src = File(srcPath)
                        if (src.exists()) {
                            if (src.deleteRecursively()) {
                                affected++
                                scanPaths.add(src.absolutePath)
                            }
                        }
                    }
                }
                else -> throw IllegalArgumentException("Unknown action: ${req.action}")
            }
        } catch (e: Exception) {
            errorMsg = e.message ?: e.javaClass.simpleName
        }

        if (scanPaths.isNotEmpty()) {
            triggerBatchMediaScan(scanPaths)
        }

        return encodeResult(errorMsg == null, affected, errorMsg)
    }

    fun triggerBatchMediaScan(paths: List<String>) {
        if (paths.isEmpty()) return
        MediaScannerConnection.scanFile(context, paths.toTypedArray(), null, null)
    }

    private fun copyRecursive(src: File, dst: File, scanPaths: MutableList<String>) {
        if (src.isDirectory) {
            if (!dst.exists()) dst.mkdirs()
            src.listFiles()?.forEach { child ->
                copyRecursive(child, File(dst, child.name), scanPaths)
            }
        } else {
            DirectFileIo.copyFileTransferTo(src, dst)
            scanPaths.add(dst.absolutePath)
        }
    }

    private fun resolveUniqueOrTarget(dir: File, name: String, allowOverwrite: Boolean): File {
        val candidate = File(dir, name)
        if (allowOverwrite || !candidate.exists()) return candidate
        return buildCopyName(dir, name)
    }

    private fun buildCopyName(dir: File, originalName: String): File {
        val dot = originalName.lastIndexOf('.')
        val base = if (dot > 0) originalName.substring(0, dot) else originalName
        val ext = if (dot > 0) originalName.substring(dot) else ""
        var candidate = File(dir, "$base - Copy$ext")
        var idx = 2
        while (candidate.exists()) {
            candidate = File(dir, "$base - Copy ($idx)$ext")
            idx++
        }
        return candidate
    }

    private fun decodeRequest(payload: ByteArray): FileOpRequest {
        val unpacker = MessagePack.newDefaultUnpacker(payload)
        var action = ""
        val sources = mutableListOf<String>()
        var dest: String? = null
        var newName: String? = null

        val mapSize = unpacker.unpackMapHeader()
        repeat(mapSize) {
            when (unpacker.unpackString()) {
                "action" -> action = unpacker.unpackString()
                "sources" -> {
                    val arrLen = unpacker.unpackArrayHeader()
                    repeat(arrLen) { sources.add(unpacker.unpackString()) }
                }
                "dest" -> dest = if (unpacker.tryUnpackNil()) null else unpacker.unpackString()
                "newName" -> newName = if (unpacker.tryUnpackNil()) null else unpacker.unpackString()
                else -> unpacker.skipValue()
            }
        }
        return FileOpRequest(action, sources, dest, newName)
    }

    private fun encodeResult(ok: Boolean, affected: Int, error: String?): ByteArray {
        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packMapHeader(3)
        packer.packString("ok").packBoolean(ok)
        packer.packString("affected").packInt(affected)
        packer.packString("error")
        if (error == null) packer.packNil() else packer.packString(error)
        packer.close()
        return out.toByteArray()
    }
}
