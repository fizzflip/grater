package com.grater.grater

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/// Offline WAV playback for the design's sound-effects toggle (off by default).
object AudioChannel {
  private const val CHANNEL = "com.grater.grater/audio"

  fun register(context: Context, messenger: BinaryMessenger) {
    val pool = SoundPool.Builder()
      .setMaxStreams(2)
      .setAudioAttributes(
        AudioAttributes.Builder()
          .setUsage(AudioAttributes.USAGE_MEDIA)
          .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
          .build()
      )
      .build()
    MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
      if (call.method != "play") {
        result.notImplemented()
        return@setMethodCallHandler
      }
      val name = call.argument<String>("name") ?: "tap"
      if (name != "tap" && name != "success") {
        result.success(null)
        return@setMethodCallHandler
      }
      try {
        val afd = context.assets.openFd("flutter_assets/sounds/$name.wav")
        val id = pool.load(afd, 1)
        afd.close()
        pool.setOnLoadCompleteListener { sp, soundId, status ->
          if (status == 0) sp.play(soundId, 0.7f, 0.7f, 0, 0, 1f)
        }
        result.success(null)
      } catch (e: Exception) {
        result.success(null)
      }
    }
  }
}
