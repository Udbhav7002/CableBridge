package com.fastfiles.io

import android.content.Context
import android.media.MediaScannerConnection
import com.fastfiles.fs.PathGuard
import org.msgpack.core.MessagePack
import java.io.ByteArrayOutputStream
import java.io.File
import java.nio.file.AtomicMoveNotSupportedException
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
        val resultPaths = mutableListOf<String>()

        try {
            when (req.action.uppercase()) {
                "MKDIR" -> {
                    val target = req.dest ?: req.sources.firstOrNull()
                        ?: throw IllegalArgumentException("Missing directory path")
                    val dir = PathGuard.resolveInsideRoot(target, allowRoot = false)
                    if (!dir.exists() && !dir.mkdirs()) {
                        throw IllegalStateException("Failed to create directory: ${dir.name}")
                    }
                    affected = 1
                    resultPaths.add(dir.absolutePath)
                }
                "RENAME" -> {
                    val srcPath = req.sources.firstOrNull() ?: throw IllegalArgumentException("Missing source")
                    val safeName = PathGuard.validateSingleName(
                        req.newName ?: throw IllegalArgumentException("Missing newName")
                    )
                    val src = PathGuard.resolveInsideRoot(srcPath, allowRoot = false)
                    val dst = PathGuard.resolveInsideRoot(File(src.parentFile, safeName).path, allowRoot = false)
                    if (dst.exists()) throw IllegalStateException("Target already exists: ${dst.name}")
                    if (!src.renameTo(dst)) throw IllegalStateException("Rename failed")
                    affected = 1
                    scanPaths.add(src.absolutePath)
                    scanPaths.add(dst.absolutePath)
                    resultPaths.add(dst.absolutePath)
                }
                "MOVE" -> {
                    val destDir = PathGuard.resolveInsideRoot(
                        req.dest ?: throw IllegalArgumentException("Missing dest"),
                        allowRoot = true
                    )
                    if (!destDir.exists()) destDir.mkdirs()
                    for (srcPath in req.sources) {
                        val src = PathGuard.resolveInsideRoot(srcPath, allowRoot = false)
                        if (!src.exists()) continue
                        val dst = resolveUniqueOrTarget(destDir, src.name, allowOverwrite = false)
                        if (PathGuard.isSelfOrDescendant(src, dst)) {
                            throw IllegalArgumentException("Cannot move folder into itself")
                        }
                        moveWithCrossVolumeFallback(src, dst, scanPaths)
                        affected++
                        scanPaths.add(src.absolutePath)
                        scanPaths.add(dst.absolutePath)
                        resultPaths.add("${src.absolutePath}=>${dst.absolutePath}")
                    }
                }
                "COPY" -> {
                    val destDir = PathGuard.resolveInsideRoot(
                        req.dest ?: throw IllegalArgumentException("Missing dest"),
                        allowRoot = true
                    )
                    if (!destDir.exists()) destDir.mkdirs()
                    for (srcPath in req.sources) {
                        val src = PathGuard.resolveInsideRoot(srcPath, allowRoot = false)
                        if (!src.exists()) continue
                        val dst = if (src.parentFile?.canonicalPath == destDir.canonicalPath) {
                            buildCopyName(destDir, src.name)
                        } else {
                            resolveUniqueOrTarget(destDir, src.name, allowOverwrite = false)
                        }
                        if (PathGuard.isSelfOrDescendant(src, dst)) {
                            throw IllegalArgumentException("Cannot copy folder into itself")
                        }
                        copyRecursive(src, dst, scanPaths)
                        affected++
                        resultPaths.add(dst.absolutePath)
                    }
                }
                "DELETE" -> {
                    for (srcPath in req.sources) {
                        val src = PathGuard.resolveInsideRoot(srcPath, allowRoot = false)
                        if (src.exists()) {
                            if (!src.deleteRecursively()) {
                                throw IllegalStateException("Failed to delete: ${src.name}")
                            }
                            affected++
                            scanPaths.add(src.absolutePath)
                        }
                    }
                }
                "EXISTS" -> {
                    for (srcPath in req.sources) {
                        val src = PathGuard.resolveInsideRoot(srcPath, allowRoot = true)
                        if (src.exists()) {
                            resultPaths.add(src.absolutePath)
                            affected++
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

        return encodeResult(errorMsg == null, affected, errorMsg, resultPaths)
    }

    private fun moveWithCrossVolumeFallback(src: File, dst: File, scanPaths: MutableList<String>) {
        if (src.renameTo(dst)) return
        try {
            Files.move(src.toPath(), dst.toPath(), StandardCopyOption.ATOMIC_MOVE)
            return
        } catch (_: AtomicMoveNotSupportedException) {
            // Fall through to non-atomic move / copy-verify-delete
        } catch (_: Exception) {
            // Fall through to copy-verify-delete for cross-volume moves
        }
        try {
            Files.move(src.toPath(), dst.toPath())
        } catch (_: Exception) {
            copyRecursive(src, dst, scanPaths)
            if (!verifyCopyMatches(src, dst)) {
                dst.deleteRecursively()
                throw IllegalStateException("Cross-volume move verification failed for ${src.name}")
            }
            if (!src.deleteRecursively()) {
                throw IllegalStateException("Copied ${src.name}, but failed to remove source")
            }
        }
    }

    private fun verifyCopyMatches(src: File, dst: File): Boolean {
        if (src.isDirectory) {
            if (!dst.isDirectory) return false
            val srcChildren = src.listFiles() ?: return false
            return srcChildren.all { child -> verifyCopyMatches(child, File(dst, child.name)) }
        }
        return dst.exists() && dst.isFile && dst.length() == src.length()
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

    private fun encodeResult(ok: Boolean, affected: Int, error: String?, entries: List<String> = emptyList()): ByteArray {
        val out = ByteArrayOutputStream()
        val packer = MessagePack.newDefaultPacker(out)
        packer.packMapHeader(4)
        packer.packString("ok").packBoolean(ok)
        packer.packString("affected").packInt(affected)
        packer.packString("error")
        if (error == null) packer.packNil() else packer.packString(error)
        packer.packString("entries").packArrayHeader(entries.size)
        for (entry in entries) {
            packer.packString(entry)
        }
        packer.close()
        return out.toByteArray()
    }
}
