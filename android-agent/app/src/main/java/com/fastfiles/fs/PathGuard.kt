package com.fastfiles.fs

import java.io.File

/**
 * Enforces strict canonical path containment within the Android shared storage root
 * to prevent path traversal and symlink escapes.
 */
object PathGuard {

    fun resolveInsideRoot(
        rawPath: String,
        root: File = CleanTreeFilter.storageRoot,
        allowRoot: Boolean = true
    ): File {
        require(rawPath.isNotBlank()) { "Path must not be empty" }
        require('\u0000' !in rawPath) { "Path contains invalid NUL byte" }

        val canonicalRoot = root.canonicalFile
        val rootPrefix = canonicalRoot.path.trimEnd(File.separatorChar) + File.separator
        val candidate = File(rawPath).canonicalFile

        val isRoot = candidate.path == canonicalRoot.path
        val isChild = candidate.path.startsWith(rootPrefix)

        if (!isChild && !(allowRoot && isRoot)) {
            throw SecurityException("Path outside storage root: $rawPath")
        }
        return candidate
    }

    fun validateSingleName(rawName: String): String {
        val trimmed = rawName.trim()
        require(trimmed.isNotEmpty()) { "Name must not be empty" }
        require('\u0000' !in trimmed) { "Name contains invalid NUL byte" }
        require(trimmed != "." && trimmed != "..") { "Invalid name: $trimmed" }
        require('/' !in trimmed && '\\' !in trimmed) { "Name must not contain path separators: $trimmed" }
        return trimmed
    }

    fun isSelfOrDescendant(ancestor: File, target: File): Boolean {
        val ancPath = ancestor.canonicalPath.trimEnd(File.separatorChar)
        val tgtPath = target.canonicalPath.trimEnd(File.separatorChar)
        return tgtPath == ancPath || tgtPath.startsWith(ancPath + File.separator)
    }
}
