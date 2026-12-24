package com.grater.grater

import android.content.Context
import android.content.res.AssetManager
import io.flutter.plugin.common.MethodChannel
import java.io.File

/**
 * Streams the bundled 140 MB content.db out of the APK with a fixed 64 KB buffer.
 * rootBundle.load() would hold the entire database in RAM during cold start,
 * which can OOM on low-RAM Android devices.
 */
object ContentAssetChannel {
    private const val CHANNEL = "com.grater.grater/content_asset"
    private const val ASSET = "flutter_assets/assets/content.db"
    private const val BUFFER_SIZE = 64 * 1024

    fun register(context: Context, messenger: io.flutter.plugin.common.BinaryMessenger) {
        MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
            if (call.method != "extractContentDb") {
                result.notImplemented()
                return@setMethodCallHandler
            }
            val destPath = call.argument<String>("destPath")
            if (destPath == null) {
                result.error("BAD_ARGS", "destPath is required", null)
                return@setMethodCallHandler
            }
            val tmp = File("$destPath.tmp")
            try {
                context.assets.open(ASSET, AssetManager.ACCESS_STREAMING).use { input ->
                    tmp.outputStream().use { output ->
                        input.copyTo(output, BUFFER_SIZE)
                    }
                }
                result.success(tmp.absolutePath)
            } catch (e: java.io.FileNotFoundException) {
                // Debug/profile runs can serve assets from disk rather than the APK;
                // Dart falls back to rootBundle.load in that case.
                tmp.delete()
                result.success(null)
            } catch (e: Exception) {
                tmp.delete()
                result.error("EXTRACT_FAILED", e.message ?: "asset extraction failed", null)
            }
        }
    }
}
