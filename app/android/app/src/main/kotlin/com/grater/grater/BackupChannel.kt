package com.grater.grater

import android.app.Activity
import android.content.ContentResolver
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileInputStream
import java.io.FileOutputStream
import java.lang.ref.WeakReference
import java.util.UUID
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Instance-scoped Android Storage Access Framework (SAF) channel for lossless
 * file-based JSON backup export/import. Streams through bounded 64 KiB buffers
 * so large backups never inflate JVM or Dart heaps and never cross MethodChannel.
 */
class BackupChannel(activity: FlutterActivity, messenger: BinaryMessenger) {
    companion object {
        private const val CHANNEL = "com.grater.grater/backup"
        private const val REQ_SAVE_FILE = 0x4752
        private const val REQ_OPEN_FILE = 0x4753
        private const val BUFFER_BYTES = 64 * 1024
        private const val MAX_IMPORT_BYTES = 64L * 1024L * 1024L
    }

    private val activityRef = WeakReference(activity)
    private val appContext = activity.applicationContext
    private val channel = MethodChannel(messenger, CHANNEL)
    private val mainHandler = Handler(Looper.getMainLooper())
    private val ioExecutor = Executors.newSingleThreadExecutor()
    private val released = AtomicBoolean(false)

    private var pendingResult: MethodChannel.Result? = null
    private var pendingSourcePath: String? = null
    private var pendingRequestCode: Int = 0

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "saveFile" -> {
                    val fileName = call.argument<String>("fileName")
                    val sourcePath = call.argument<String>("sourcePath")
                    if (fileName.isNullOrBlank() || sourcePath.isNullOrBlank()) {
                        result.error("BAD_ARGS", "fileName and sourcePath are required", null)
                        return@setMethodCallHandler
                    }
                    val src = File(sourcePath)
                    if (!src.isFile) {
                        result.error("SOURCE_MISSING", "Export temp file not found", null)
                        return@setMethodCallHandler
                    }
                    launchSavePicker(fileName, sourcePath, result)
                }

                "openFile" -> launchOpenPicker(result)

                else -> result.notImplemented()
            }
        }
    }

    private fun ensureIdle(result: MethodChannel.Result): Boolean {
        if (released.get()) {
            result.error("DETACHED", "Activity is no longer active", null)
            return false
        }
        if (pendingResult != null) {
            result.error("BUSY", "Another file picker is already active", null)
            return false
        }
        return true
    }

    private fun activeActivityOrError(result: MethodChannel.Result): FlutterActivity? {
        val act = activityRef.get()
        if (released.get() || act == null || act.isDestroyed || act.isFinishing) {
            result.error("DETACHED", "Activity is no longer active", null)
            return null
        }
        return act
    }

    private fun launchSavePicker(
        fileName: String,
        sourcePath: String,
        result: MethodChannel.Result,
    ) {
        if (!ensureIdle(result)) return
        val act = activeActivityOrError(result) ?: return
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_TITLE, fileName)
        }
        pendingResult = result
        pendingSourcePath = sourcePath
        pendingRequestCode = REQ_SAVE_FILE
        try {
            @Suppress("DEPRECATION")
            act.startActivityForResult(intent, REQ_SAVE_FILE)
        } catch (e: Exception) {
            clearPending()
            result.error("PICKER_FAILED", e.message ?: "Failed to open save dialog", null)
        }
    }

    private fun launchOpenPicker(result: MethodChannel.Result) {
        if (!ensureIdle(result)) return
        val act = activeActivityOrError(result) ?: return
        val intent = Intent(Intent.ACTION_OPEN_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            // Some file managers tag .json exports as text/plain or octet-stream.
            type = "*/*"
            putExtra(
                Intent.EXTRA_MIME_TYPES,
                arrayOf("application/json", "text/json", "text/plain", "application/octet-stream"),
            )
        }
        pendingResult = result
        pendingSourcePath = null
        pendingRequestCode = REQ_OPEN_FILE
        try {
            @Suppress("DEPRECATION")
            act.startActivityForResult(intent, REQ_OPEN_FILE)
        } catch (e: Exception) {
            clearPending()
            result.error("PICKER_FAILED", e.message ?: "Failed to open file dialog", null)
        }
    }

    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        if (requestCode != REQ_SAVE_FILE && requestCode != REQ_OPEN_FILE) return false
        val result = pendingResult ?: return true
        val sourcePath = pendingSourcePath
        val expected = pendingRequestCode
        clearPending()
        if (released.get()) {
            result.error("DETACHED", "Activity detached before file picker completed", null)
            return true
        }
        if (requestCode != expected) {
            result.error("STATE_ERROR", "Mismatched picker request code", null)
            return true
        }
        if (resultCode != Activity.RESULT_OK || data?.data == null) {
            result.success(null)
            return true
        }
        val uri = data.data!!
        if (requestCode == REQ_SAVE_FILE) {
            if (sourcePath.isNullOrBlank()) {
                result.error("STATE_ERROR", "Missing export temp file path", null)
                return true
            }
            writeUriFromFileAsync(uri, File(sourcePath), result)
        } else {
            readUriToTempFileAsync(uri, result)
        }
        return true
    }

    private fun postSuccess(result: MethodChannel.Result, value: Any?) {
        mainHandler.post {
            if (!released.get()) {
                result.success(value)
            }
        }
    }

    private fun postError(result: MethodChannel.Result, code: String, message: String?) {
        mainHandler.post {
            if (!released.get()) {
                result.error(code, message, null)
            }
        }
    }

    private fun openOutputStreamTruncating(resolver: ContentResolver, uri: Uri) =
        try {
            resolver.openOutputStream(uri, "wt")
        } catch (_: UnsupportedOperationException) {
            resolver.openOutputStream(uri, "w")
        }

    private fun writeUriFromFileAsync(
        uri: Uri,
        sourceFile: File,
        result: MethodChannel.Result,
    ) {
        val resolver = appContext.contentResolver
        ioExecutor.execute {
            try {
                if (!sourceFile.isFile) {
                    throw IllegalStateException("Export temp file disappeared before copy")
                }
                val outStream = openOutputStreamTruncating(resolver, uri)
                    ?: throw IllegalStateException("ContentResolver returned null output stream")
                FileInputStream(sourceFile).use { input ->
                    outStream.use { out ->
                        val buf = ByteArray(BUFFER_BYTES)
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            if (n == 0) continue
                            out.write(buf, 0, n)
                        }
                        out.flush()
                    }
                }
                val label = queryDisplayNameSafe(resolver, uri) ?: uri.toString()
                postSuccess(result, label)
            } catch (e: Exception) {
                postError(result, "WRITE_FAILED", e.message ?: "Failed to write backup")
            }
        }
    }

    private fun readUriToTempFileAsync(
        uri: Uri,
        result: MethodChannel.Result,
    ) {
        val resolver = appContext.contentResolver
        ioExecutor.execute {
            val tmpFile = File(appContext.cacheDir, "grater-import-${UUID.randomUUID()}.json")
            try {
                val inputStream = resolver.openInputStream(uri)
                    ?: throw IllegalStateException("ContentResolver returned null input stream")
                inputStream.use { input ->
                    FileOutputStream(tmpFile).use { out ->
                        val buf = ByteArray(BUFFER_BYTES)
                        var total = 0L
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            if (n == 0) continue
                            total += n
                            if (total > MAX_IMPORT_BYTES) {
                                throw IllegalArgumentException("Backup file exceeds 64 MiB limit")
                            }
                            out.write(buf, 0, n)
                        }
                        out.flush()
                        out.fd.sync()
                    }
                }
                if (released.get()) {
                    tmpFile.delete()
                    return@execute
                }
                mainHandler.post {
                    if (released.get()) {
                        tmpFile.delete()
                    } else {
                        result.success(tmpFile.absolutePath)
                    }
                }
            } catch (e: IllegalArgumentException) {
                tmpFile.delete()
                postError(result, "FILE_TOO_LARGE", e.message)
            } catch (e: Exception) {
                tmpFile.delete()
                postError(result, "READ_FAILED", e.message ?: "Failed to read backup")
            }
        }
    }

    private fun queryDisplayNameSafe(
        resolver: ContentResolver,
        uri: Uri,
    ): String? =
        try {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst() && !c.isNull(0)) c.getString(0) else null
            }
        } catch (_: Exception) {
            null
        }

    private fun clearPending() {
        pendingResult = null
        pendingSourcePath = null
        pendingRequestCode = 0
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        channel.setMethodCallHandler(null)
        val pending = pendingResult
        clearPending()
        pending?.error("DETACHED", "Activity destroyed before backup picker completed", null)
        ioExecutor.shutdown()
    }
}
