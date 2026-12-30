package com.grater.grater

import android.content.Intent
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine

class MainActivity : FlutterActivity() {
    private var contentAssetChannel: ContentAssetChannel? = null
    private var audioChannel: AudioChannel? = null
    private var backupChannel: BackupChannel? = null

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        releaseChannels()
        val messenger = flutterEngine.dartExecutor.binaryMessenger
        contentAssetChannel = ContentAssetChannel(applicationContext, messenger)
        audioChannel = AudioChannel(applicationContext, messenger)
        backupChannel = BackupChannel(this, messenger)
    }

    @Deprecated("Deprecated in Java")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        if (backupChannel?.onActivityResult(requestCode, resultCode, data) == true) return
        @Suppress("DEPRECATION")
        super.onActivityResult(requestCode, resultCode, data)
    }

    override fun onDestroy() {
        releaseChannels()
        super.onDestroy()
    }

    private fun releaseChannels() {
        backupChannel?.release()
        backupChannel = null
        audioChannel?.release()
        audioChannel = null
        contentAssetChannel?.release()
        contentAssetChannel = null
    }
}
