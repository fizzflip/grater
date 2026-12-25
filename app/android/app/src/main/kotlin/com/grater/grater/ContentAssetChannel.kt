package com.grater.grater

import android.content.Context
import android.content.res.AssetManager
import android.os.Handler
import android.os.Looper
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.FileNotFoundException
import java.io.FileOutputStream
import java.security.MessageDigest
import java.util.concurrent.Executors

/**
 * Streams the bundled 140.5 MB (134 MiB) content.db out of the APK on a single background
 * thread with a fixed 64 KB buffer, computing SHA-256 in the same pass and
 * calling fsync before returning to Dart. Running this off the UI thread avoids
 * freezing the splash spinner or triggering Android ANRs on low-RAM devices.
 */
object ContentAssetChannel {
    private const val CHANNEL = "com.grater.grater/content_asset"
    private const val ASSET = "flutter_assets/assets/content.db"
    private const val BUFFER_SIZE = 64 * 1024

    // Intentionally process-lifetime on this singleton object so activity/engine
    // recreation never hits RejectedExecutionException after a premature shutdown.
    private val executor = Executors.newSingleThreadExecutor()
    private val mainHandler = Handler(Looper.getMainLooper())

    fun register(context: Context, messenger: BinaryMessenger) {
        val appContext = context.applicationContext
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            if (call.method != "extractContentDb") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            val destPath = call.argument<String>("destPath")
            if (destPath.isNullOrBlank()) {
                result.error("BAD_ARGS", "destPath is required", null)
                return@setMethodCallHandler
            }
            val expectedBytes = call.argument<Number>("expectedBytes")?.toLong()
            val expectedSha256 = call.argument<String>("expectedSha256")
            executor.execute {
                val tmp = File("$destPath.tmp")
                try {
                    tmp.parentFile?.mkdirs()
                    val digest = MessageDigest.getInstance("SHA-256")
                    val buffer = ByteArray(BUFFER_SIZE)
                    var totalBytes = 0L
                    appContext.assets.open(ASSET, AssetManager.ACCESS_STREAMING).use { input ->
                        FileOutputStream(tmp).use { output ->
                            while (true) {
                                val read = input.read(buffer)
                                if (read < 0) break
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
                        mainHandler.post {
                            result.error(
                                "SIZE_MISMATCH",
                                "Expected $expectedBytes bytes, extracted $totalBytes",
                                null,
                            )
                        }
                        return@execute
                    }
                    if (!expectedSha256.isNullOrEmpty()) {
                        val actualSha = digest.digest().joinToString("") { "%02x".format(it) }
                        if (!actualSha.equals(expectedSha256, ignoreCase = true)) {
                            tmp.delete()
                            mainHandler.post {
                                result.error(
                                    "SHA_MISMATCH",
                                    "Expected SHA-256 $expectedSha256, got $actualSha",
                                    null,
                                )
                            }
                            return@execute
                        }
                    }
                    val stagedPath = tmp.absolutePath
                    mainHandler.post { result.success(stagedPath) }
                } catch (_: FileNotFoundException) {
                    // Debug/profile runs can serve assets from disk rather than the APK;
                    // Dart falls back to rootBundle.load in that case.
                    tmp.delete()
                    mainHandler.post { result.success(null) }
                } catch (e: Exception) {
                    tmp.delete()
                    mainHandler.post {
                        result.error("EXTRACT_FAILED", e.message ?: "asset extraction failed", null)
                    }
                }
            }
        }
    }
}
