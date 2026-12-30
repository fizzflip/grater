package com.grater.grater

import android.content.Context
import android.content.res.AssetManager
import android.os.Handler
import android.os.Looper
import android.os.StatFs
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Streams the compact content.db out of the APK on a background thread with a
 * 256 KB buffer, checking free space upfront and computing SHA-256 in the same
 * pass before calling fsync. Also exposes the exact APK offset/length of
 * uncompressed `assets.bin` so Rust reads WebP crops directly via zero-copy `pread`.
 */
class ContentAssetChannel(context: Context, messenger: BinaryMessenger) {
    companion object {
        private const val CHANNEL = "com.grater.grater/content_asset"
        private const val ASSET = "flutter_assets/assets/content.db"
        private const val ASSETS_BIN = "flutter_assets/assets/assets.bin"
        private const val BUFFER_SIZE = 256 * 1024
        private const val STORAGE_MARGIN_BYTES = 16L * 1024L * 1024L
        private val HEX = "0123456789abcdef".toCharArray()

        private fun toHex(bytes: ByteArray): String {
            val out = CharArray(bytes.size * 2)
            for (i in bytes.indices) {
                val v = bytes[i].toInt() and 0xFF
                out[i * 2] = HEX[v ushr 4]
                out[i * 2 + 1] = HEX[v and 0x0F]
            }
            return String(out)
        }
    }

    private val appContext = context.applicationContext
    private val channel = MethodChannel(messenger, CHANNEL)
    private val executor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())
    private val released = AtomicBoolean(false)

    init {
        channel.setMethodCallHandler { call, result ->
            when (call.method) {
                "getAssetsPackLocation" -> {
                    try {
                        appContext.assets.openFd(ASSETS_BIN).use { afd ->
                            result.success(
                                mapOf(
                                    "path" to appContext.applicationInfo.sourceDir,
                                    "offset" to afd.startOffset,
                                    "length" to afd.length,
                                ),
                            )
                        }
                    } catch (_: FileNotFoundException) {
                        result.success(null)
                    } catch (e: Exception) {
                        result.error(
                            "ASSETS_BIN_LOCATE_FAILED",
                            e.message ?: "failed to locate assets.bin",
                            null,
                        )
                    }
                }

                "extractContentDb" -> handleExtractContentDb(call.arguments, result)
                else -> result.notImplemented()
            }
        }
    }

    private fun postSuccess(result: MethodChannel.Result, value: Any?) {
        mainHandler.post {
            if (!released.get()) {
                result.success(value)
            }
        }
    }

    private fun postError(result: MethodChannel.Result, code: String, message: String) {
        mainHandler.post {
            if (!released.get()) {
                result.error(code, message, null)
            }
        }
    }

    private fun handleExtractContentDb(rawArgs: Any?, result: MethodChannel.Result) {
        @Suppress("UNCHECKED_CAST")
        val args = rawArgs as? Map<String, Any?>
        val destPath = args?.get("destPath") as? String
        if (destPath.isNullOrBlank()) {
            result.error("BAD_ARGS", "destPath is required", null)
            return
        }
        val expectedBytes = (args["expectedBytes"] as? Number)?.toLong()
        val expectedSha256 = args["expectedSha256"] as? String
        executor.execute {
            val tmp = File("$destPath.tmp")
            try {
                val parent = tmp.parentFile
                if (parent != null && !parent.exists() && !parent.mkdirs() && !parent.exists()) {
                    postError(result, "EXTRACT_FAILED", "Cannot create directory ${parent.path}")
                    return@execute
                }
                if (expectedBytes != null && parent != null) {
                    val avail = StatFs(parent.path).availableBytes
                    val required = expectedBytes + STORAGE_MARGIN_BYTES
                    if (avail < required) {
                        val needMb = (required + (1024 * 1024 - 1)) / (1024 * 1024)
                        val availMb = avail / (1024 * 1024)
                        postError(
                            result,
                            "LOW_STORAGE",
                            "Need at least ${needMb} MB free (${availMb} MB available)",
                        )
                        return@execute
                    }
                }
                val digest = MessageDigest.getInstance("SHA-256")
                val buffer = ByteArray(BUFFER_SIZE)
                var totalBytes = 0L
                appContext.assets.open(ASSET, AssetManager.ACCESS_STREAMING).use { input ->
                    FileOutputStream(tmp).use { output ->
                        while (true) {
                            val read = input.read(buffer)
                            if (read < 0) break
                            if (read == 0) continue
                            output.write(buffer, 0, read)
                            digest.update(buffer, 0, read)
                            totalBytes += read
                        }
                        output.flush()
                        output.fd.sync()
                    }
                }
                if (expectedBytes != null && totalBytes != expectedBytes) {
                    tmp.delete()
                    postError(
                        result,
                        "SIZE_MISMATCH",
                        "Expected $expectedBytes bytes, extracted $totalBytes",
                    )
                    return@execute
                }
                if (!expectedSha256.isNullOrEmpty()) {
                    val actualSha = toHex(digest.digest())
                    if (!actualSha.equals(expectedSha256, ignoreCase = true)) {
                        tmp.delete()
                        postError(
                            result,
                            "SHA_MISMATCH",
                            "Expected SHA-256 $expectedSha256, got $actualSha",
                        )
                        return@execute
                    }
                }
                postSuccess(result, tmp.absolutePath)
            } catch (_: FileNotFoundException) {
                tmp.delete()
                postSuccess(result, null)
            } catch (e: Exception) {
                tmp.delete()
                postError(result, "EXTRACT_FAILED", e.message ?: "asset extraction failed")
            }
        }
    }

    fun release() {
        if (!released.compareAndSet(false, true)) return
        channel.setMethodCallHandler(null)
        executor.shutdown()
    }
}
