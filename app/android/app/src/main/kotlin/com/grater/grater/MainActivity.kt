package com.grater.grater

import android.content.Intent
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        ContentAssetChannel.register(
            applicationContext,
            flutterEngine.dartExecutor.binaryMessenger,
        )
        AudioChannel.register(
            applicationContext,
            flutterEngine.dartExecutor.binaryMessenger,
        )
        BackupChannel.register(
            this,
            flutterEngine.dartExecutor.binaryMessenger,
        )
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (BackupChannel.onActivityResult(requestCode, resultCode, data)) return
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onDestroy() {
        BackupChannel.release()
        AudioChannel.release()
        super.onDestroy()
    }
}
