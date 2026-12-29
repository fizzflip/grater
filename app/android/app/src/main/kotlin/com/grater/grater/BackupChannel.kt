package com.grater.grater

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import io.flutter.embedding.android.FlutterActivity
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executors

/**
 * Zero-dependency Android Storage Access Framework (SAF) channel for lossless
 * JSON backup export/import. Backups live wherever the user chooses (Downloads,
 * Drive, local folder) and survive app uninstalls with zero storage permissions.
 */
object BackupChannel {
    private const val CHANNEL = "com.grater.grater/backup"
    private const val REQ_SAVE_JSON = 0x4752
    private const val REQ_OPEN_JSON = 0x4753
    private const val MAX_IMPORT_BYTES = 64 * 1024 * 1024

    private val ioExecutor = Executors.newSingleThreadExecutor()

    private var activityRef: FlutterActivity? = null
    private var pendingResult: MethodChannel.Result? = null
    private var pendingSaveContent: String? = null
    private var pendingRequestCode: Int = 0

    fun register(activity: FlutterActivity, messenger: BinaryMessenger) {
        activityRef = activity
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            when (call.method) {
                "saveJson" -> {
                    val fileName = call.argument<String>("fileName")
                    val content = call.argument<String>("content")
                    if (fileName.isNullOrBlank() || content == null) {
                        result.error("BAD_ARGS", "fileName and content are required", null)
                        return@setMethodCallHandler
                    }
                    launchSavePicker(activity, fileName, content, result)
                }

                "openJson" -> launchOpenPicker(activity, result)

                else -> result.notImplemented()
            }
        }
    }

    private fun ensureIdle(result: MethodChannel.Result): Boolean {
        if (pendingResult != null) {
            result.error("BUSY", "Another file picker is already active", null)
            return false
        }
        return true
    }

    private fun launchSavePicker(
        activity: FlutterActivity,
        fileName: String,
        content: String,
        result: MethodChannel.Result,
    ) {
        if (!ensureIdle(result)) return
        val intent = Intent(Intent.ACTION_CREATE_DOCUMENT).apply {
            addCategory(Intent.CATEGORY_OPENABLE)
            type = "application/json"
            putExtra(Intent.EXTRA_TITLE, fileName)
        }
        pendingResult = result
        pendingSaveContent = content
        pendingRequestCode = REQ_SAVE_JSON
        try {
            @Suppress("DEPRECATION")
            activity.startActivityForResult(intent, REQ_SAVE_JSON)
        } catch (t: Throwable) {
            clearPending()
            result.error("PICKER_FAILED", t.message ?: "Failed to open save dialog", null)
        }
    }

    private fun launchOpenPicker(
        activity: FlutterActivity,
        result: MethodChannel.Result,
    ) {
        if (!ensureIdle(result)) return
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
        pendingSaveContent = null
        pendingRequestCode = REQ_OPEN_JSON
        try {
            @Suppress("DEPRECATION")
            activity.startActivityForResult(intent, REQ_OPEN_JSON)
        } catch (t: Throwable) {
            clearPending()
            result.error("PICKER_FAILED", t.message ?: "Failed to open file dialog", null)
        }
    }

    fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?): Boolean {
        if (requestCode != REQ_SAVE_JSON && requestCode != REQ_OPEN_JSON) return false
        val result = pendingResult ?: return true
        val saveContent = pendingSaveContent
        val expected = pendingRequestCode
        clearPending()
        if (requestCode != expected) {
            result.error("STATE_ERROR", "Mismatched picker request code", null)
            return true
        }
        if (resultCode != Activity.RESULT_OK || data?.data == null) {
            result.success(null)
            return true
        }
        val uri = data.data!!
        val activity = activityRef
        if (activity == null) {
            result.error("DETACHED", "Activity detached before file I/O completed", null)
            return true
        }
        if (requestCode == REQ_SAVE_JSON) {
            writeUriAsync(activity, uri, saveContent ?: "", result)
        } else {
            readUriAsync(activity, uri, result)
        }
        return true
    }

    private fun writeUriAsync(
        activity: FlutterActivity,
        uri: Uri,
        content: String,
        result: MethodChannel.Result,
    ) {
        val resolver = activity.applicationContext.contentResolver
        ioExecutor.execute {
            try {
                resolver.openOutputStream(uri, "wt")?.use { out ->
                    out.write(content.toByteArray(Charsets.UTF_8))
                    out.flush()
                } ?: throw IllegalStateException("ContentResolver returned null output stream")
                val label = queryDisplayName(resolver, uri) ?: uri.toString()
                activity.runOnUiThread { result.success(label) }
            } catch (t: Throwable) {
                activity.runOnUiThread {
                    result.error("WRITE_FAILED", t.message ?: "Failed to write backup", null)
                }
            }
        }
    }

    private fun readUriAsync(
        activity: FlutterActivity,
        uri: Uri,
        result: MethodChannel.Result,
    ) {
        val resolver = activity.applicationContext.contentResolver
        ioExecutor.execute {
            try {
                val bytes = resolver.openInputStream(uri)?.use { input ->
                    val buf = ByteArray(16 * 1024)
                    val out = ByteArrayOutputStream()
                    var total = 0
                    while (true) {
                        val n = input.read(buf)
                        if (n <= 0) break
                        total += n
                        if (total > MAX_IMPORT_BYTES) {
                            throw IllegalArgumentException("Backup file exceeds 64 MiB limit")
                        }
                        out.write(buf, 0, n)
                    }
                    out.toByteArray()
                } ?: throw IllegalStateException("ContentResolver returned null input stream")
                val text = bytes.toString(Charsets.UTF_8)
                activity.runOnUiThread { result.success(text) }
            } catch (e: IllegalArgumentException) {
                activity.runOnUiThread { result.error("FILE_TOO_LARGE", e.message, null) }
            } catch (t: Throwable) {
                activity.runOnUiThread {
                    result.error("READ_FAILED", t.message ?: "Failed to read backup", null)
                }
            }
        }
    }

    private fun queryDisplayName(
        resolver: android.content.ContentResolver,
        uri: Uri,
    ): String? =
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
            if (c.moveToFirst()) c.getString(0) else null
        }

    private fun clearPending() {
        pendingResult = null
        pendingSaveContent = null
        pendingRequestCode = 0
    }

    fun release() {
        clearPending()
        activityRef = null
    }
}
