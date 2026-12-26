package com.grater.grater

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
    }

    override fun onDestroy() {
        AudioChannel.release()
        super.onDestroy()
    }
}
