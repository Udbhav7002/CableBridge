package com.fastfiles.media

import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Typeface
import android.graphics.drawable.BitmapDrawable
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.os.CancellationSignal
import android.os.ParcelFileDescriptor
import android.provider.MediaStore
import android.util.Size
import androidx.exifinterface.media.ExifInterface
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.util.zip.ZipFile
import android.graphics.pdf.PdfRenderer

/**
 * 4-lane bounded thumbnail extractor generating 320px or 1600px WebP thumbnails
 * backed by a 250 MB DiskThumbCache.
 */
class ThumbnailEngine(private val context: Context) {

    @OptIn(ExperimentalCoroutinesApi::class)
    private val thumbDispatcher = Dispatchers.IO.limitedParallelism(4)
    private val cache = DiskThumbCache(context.cacheDir)

    suspend fun getThumbnail(thumbKey: String, path: String, maxDim: Int): ByteArray? =
        withContext(thumbDispatcher) {
            val safeDim = if (maxDim >= 1000) 1600 else 320
            val cacheKey = "${thumbKey}_$safeDim.webp"

            cache.get(cacheKey)?.let { return@withContext it }

            val file = File(path)
            if (!file.exists() || !file.isFile) return@withContext null

            val ext = file.extension.lowercase()
            val bitmap: Bitmap? = when {
                ext in RAW_EXTENSIONS -> extractRawExifThumb(file, safeDim)
                ext == "pdf" -> renderPdfFirstPage(file, safeDim)
                ext in OFFICE_EXTENSIONS -> extractOfficeThumb(file, ext, safeDim)
                ext == "apk" -> extractApkIcon(file, safeDim)
                ext in VIDEO_EXTENSIONS -> extractVideoThumb(file, safeDim)
                else -> extractImageThumb(file, safeDim)
            }

            if (bitmap == null) return@withContext null
            try {
                val scaled = scaleDown(bitmap, safeDim)
                val webp = encodeWebP(scaled, quality = 75)
                if (scaled !== bitmap) scaled.recycle()
                cache.put(cacheKey, webp)
                webp
            } finally {
                if (!bitmap.isRecycled) bitmap.recycle()
            }
        }

    private fun extractImageThumb(file: File, maxDim: Int): Bitmap? {
        // Fast path: MediaStore hardware system cache for 320px
        if (maxDim <= 320) {
            queryMediaUri(file)?.let { uri ->
                runCatching {
                    return context.contentResolver.loadThumbnail(
                        uri,
                        Size(maxDim, maxDim),
                        CancellationSignal()
                    )
                }
            }
        }

        val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeFile(file.absolutePath, opts)
        if (opts.outWidth <= 0 || opts.outHeight <= 0) return null

        val decodeOpts = BitmapFactory.Options().apply {
            inSampleSize = calculateInSampleSize(opts.outWidth, opts.outHeight, maxDim)
        }
        return BitmapFactory.decodeFile(file.absolutePath, decodeOpts)
    }

    private fun extractRawExifThumb(file: File, maxDim: Int): Bitmap? {
        // 1. Fast path: Android MediaStore hardware thumbnail cache
        if (maxDim <= 320) {
            queryMediaUri(file)?.let { uri ->
                runCatching {
                    return context.contentResolver.loadThumbnail(
                        uri,
                        Size(maxDim, maxDim),
                        CancellationSignal()
                    )
                }
            }
        }

        // 2. Embedded EXIF JPEG preview slice
        runCatching {
            val exif = ExifInterface(file.absolutePath)
            val embedded = exif.thumbnailBytes
            if (embedded != null && embedded.isNotEmpty()) {
                val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
                BitmapFactory.decodeByteArray(embedded, 0, embedded.size, opts)
                val decodeOpts = BitmapFactory.Options().apply {
                    inSampleSize = calculateInSampleSize(opts.outWidth, opts.outHeight, maxDim)
                }
                BitmapFactory.decodeByteArray(embedded, 0, embedded.size, decodeOpts)?.let { return it }
            }
        }

        // 3. Fallback: ImageDecoder scaled directly to maxDim (avoids full-res allocation)
        return runCatching {
            val source = ImageDecoder.createSource(file)
            ImageDecoder.decodeBitmap(source) { decoder, info, _ ->
                val size = info.size
                val maxSide = maxOf(size.width, size.height).coerceAtLeast(1)
                if (maxSide > maxDim) {
                    val scale = maxDim.toFloat() / maxSide.toFloat()
                    decoder.setTargetSize(
                        (size.width * scale).toInt().coerceAtLeast(1),
                        (size.height * scale).toInt().coerceAtLeast(1)
                    )
                }
            }
        }.getOrNull()
    }

    private fun extractVideoThumb(file: File, maxDim: Int): Bitmap? {
        if (maxDim <= 320) {
            queryMediaUri(file, isVideo = true)?.let { uri ->
                runCatching {
                    return context.contentResolver.loadThumbnail(
                        uri,
                        Size(maxDim, maxDim),
                        CancellationSignal()
                    )
                }
            }
        }

        val retriever = MediaMetadataRetriever()
        return try {
            retriever.setDataSource(file.absolutePath)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O_MR1) {
                retriever.getScaledFrameAtTime(
                    1_000_000L,
                    MediaMetadataRetriever.OPTION_CLOSEST_SYNC,
                    maxDim,
                    maxDim
                )
            } else {
                retriever.getFrameAtTime(1_000_000L, MediaMetadataRetriever.OPTION_CLOSEST_SYNC)
            }
        } catch (_: Exception) {
            null
        } finally {
            runCatching { retriever.release() }
        }
    }

    private fun extractOfficeThumb(file: File, ext: String, maxDim: Int): Bitmap? {
        return runCatching {
            ZipFile(file).use { zip ->
                // 1. Check embedded Office thumbnail
                val thumbEntry = zip.getEntry("docProps/thumbnail.jpeg")
                    ?: zip.getEntry("docProps/thumbnail.jpg")
                    ?: zip.getEntry("docProps/thumbnail.png")
                if (thumbEntry != null) {
                    zip.getInputStream(thumbEntry).use { stream ->
                        BitmapFactory.decodeStream(stream)?.let { return it }
                    }
                }

                // 2. Extract short text snippet from OOXML content and render a clean preview card
                val xmlPath = when (ext) {
                    "docx" -> "word/document.xml"
                    "pptx" -> "ppt/slides/slide1.xml"
                    "xlsx" -> "xl/sharedStrings.xml"
                    else -> null
                }
                val snippet = xmlPath?.let { zip.getEntry(it) }?.let { entry ->
                    zip.getInputStream(entry).bufferedReader().use { reader ->
                        val buf = CharArray(8192)
                        val n = reader.read(buf)
                        if (n > 0) {
                            String(buf, 0, n)
                                .replace(Regex("<[^>]+>"), " ")
                                .replace(Regex("\\s+"), " ")
                                .trim()
                                .take(240)
                        } else ""
                    }
                } ?: ""

                renderOfficeCard(ext, file.name, snippet, maxDim.coerceAtMost(320))
            }
        }.getOrNull()
    }

    private fun renderOfficeCard(ext: String, fileName: String, snippet: String, size: Int): Bitmap {
        val w = size
        val h = (size * 0.72f).toInt().coerceAtLeast(160)
        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        canvas.drawColor(Color.parseColor("#FAFAFA"))

        val accent = when (ext) {
            "docx", "doc" -> Color.parseColor("#2563EB")
            "pptx", "ppt" -> Color.parseColor("#EA580C")
            "xlsx", "xls" -> Color.parseColor("#16A34A")
            else -> Color.parseColor("#52525B")
        }

        val headerPaint = Paint().apply { color = accent }
        val headerH = (h * 0.24f)
        canvas.drawRect(0f, 0f, w.toFloat(), headerH, headerPaint)

        val badgePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.WHITE
            textSize = headerH * 0.48f
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
        }
        canvas.drawText(ext.uppercase(), 14f, headerH * 0.68f, badgePaint)

        val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = Color.parseColor("#27272A")
            textSize = (h * 0.075f).coerceAtLeast(11f)
        }

        val bodyText = snippet.ifBlank { fileName }
        var y = headerH + textPaint.textSize + 10f
        val maxW = w - 28f
        var idx = 0
        while (idx < bodyText.length && y < h - 10f) {
            val count = textPaint.breakText(bodyText, idx, bodyText.length, true, maxW, null)
            if (count <= 0) break
            canvas.drawText(bodyText, idx, idx + count, 14f, y, textPaint)
            idx += count
            y += textPaint.textSize * 1.35f
        }
        return bmp
    }

    private fun renderPdfFirstPage(file: File, maxDim: Int): Bitmap? {
        return runCatching {
            ParcelFileDescriptor.open(file, ParcelFileDescriptor.MODE_READ_ONLY).use { pfd ->
                PdfRenderer(pfd).use { renderer ->
                    if (renderer.pageCount <= 0) return null
                    renderer.openPage(0).use { page ->
                        val ratio = minOf(maxDim.toFloat() / page.width, maxDim.toFloat() / page.height)
                        val w = (page.width * ratio).toInt().coerceAtLeast(1)
                        val h = (page.height * ratio).toInt().coerceAtLeast(1)
                        val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
                        bmp.eraseColor(android.graphics.Color.WHITE)
                        page.render(bmp, null, null, PdfRenderer.Page.RENDER_MODE_FOR_DISPLAY)
                        bmp
                    }
                }
            }
        }.getOrNull()
    }

    @Suppress("DEPRECATION")
    private fun extractApkIcon(file: File, maxDim: Int): Bitmap? {
        return runCatching {
            val pm = context.packageManager
            val pkgInfo = pm.getPackageArchiveInfo(file.absolutePath, 0) ?: return null
            val appInfo = pkgInfo.applicationInfo ?: return null
            appInfo.sourceDir = file.absolutePath
            appInfo.publicSourceDir = file.absolutePath
            val drawable = appInfo.loadIcon(pm)
            if (drawable is BitmapDrawable && drawable.bitmap != null) {
                drawable.bitmap.copy(Bitmap.Config.ARGB_8888, false)
            } else {
                val bmp = Bitmap.createBitmap(maxDim.coerceAtMost(192), maxDim.coerceAtMost(192), Bitmap.Config.ARGB_8888)
                val canvas = Canvas(bmp)
                drawable.setBounds(0, 0, canvas.width, canvas.height)
                drawable.draw(canvas)
                bmp
            }
        }.getOrNull()
    }

    private fun queryMediaUri(file: File, isVideo: Boolean = false): Uri? {
        val baseUri = if (isVideo) MediaStore.Video.Media.EXTERNAL_CONTENT_URI else MediaStore.Images.Media.EXTERNAL_CONTENT_URI
        val projection = arrayOf(MediaStore.MediaColumns._ID)
        val selection = "${MediaStore.MediaColumns.DATA} = ?"
        val args = arrayOf(file.absolutePath)
        context.contentResolver.query(baseUri, projection, selection, args, null)?.use { cursor ->
            if (cursor.moveToFirst()) {
                val id = cursor.getLong(0)
                return Uri.withAppendedPath(baseUri, id.toString())
            }
        }
        return null
    }

    private fun calculateInSampleSize(width: Int, height: Int, maxDim: Int): Int {
        var inSampleSize = 1
        while ((width / inSampleSize) > maxDim * 2 || (height / inSampleSize) > maxDim * 2) {
            inSampleSize *= 2
        }
        return inSampleSize
    }

    private fun scaleDown(bmp: Bitmap, maxDim: Int): Bitmap {
        val maxSide = maxOf(bmp.width, bmp.height)
        if (maxSide <= maxDim) return bmp
        val scale = maxDim.toFloat() / maxSide.toFloat()
        val w = (bmp.width * scale).toInt().coerceAtLeast(1)
        val h = (bmp.height * scale).toInt().coerceAtLeast(1)
        return Bitmap.createScaledBitmap(bmp, w, h, true)
    }

    @Suppress("DEPRECATION")
    private fun encodeWebP(bmp: Bitmap, quality: Int): ByteArray {
        val out = ByteArrayOutputStream()
        val fmt = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.R) {
            Bitmap.CompressFormat.WEBP_LOSSY
        } else {
            Bitmap.CompressFormat.WEBP
        }
        bmp.compress(fmt, quality, out)
        return out.toByteArray()
    }

    companion object {
        private val RAW_EXTENSIONS = setOf("dng", "arw", "cr2", "cr3", "nef", "raf", "orf", "rw2")
        private val VIDEO_EXTENSIONS = setOf("mp4", "mkv", "mov", "avi", "webm", "m4v", "3gp")
        private val OFFICE_EXTENSIONS = setOf("docx", "pptx", "xlsx")
    }
}
