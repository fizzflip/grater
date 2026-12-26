package com.grater.grater

import android.content.Context
import android.media.AudioAttributes
import android.media.SoundPool
import android.util.Log
import io.flutter.plugin.common.BinaryMessenger
import io.flutter.plugin.common.MethodChannel

/** Offline WAV playback for the design's sound-effects toggle (lazy-init; off by default). */
object AudioChannel {
  private const val TAG = "AudioChannel"
  private const val CHANNEL = "com.grater.grater/audio"
  private val ALLOWED_SOUNDS = listOf("tap", "success")

  @Volatile private var pool: SoundPool? = null
  private var appContext: Context? = null
  private val soundIds = mutableMapOf<String, Int>()
  private val readyIds = mutableSetOf<Int>()
  private val pendingPlay = mutableSetOf<Int>()

  private fun ensureInitialized(ctx: Context): SoundPool {
    pool?.let { return it }
    synchronized(this) {
      pool?.let { return it }
      val newPool = SoundPool.Builder()
        .setMaxStreams(2)
        .setAudioAttributes(
          AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()
        )
        .build()

      newPool.setOnLoadCompleteListener { sp, sampleId, status ->
        val shouldPlay = synchronized(this) {
          if (status == 0) {
            readyIds.add(sampleId)
            pendingPlay.remove(sampleId)
          } else {
            pendingPlay.remove(sampleId)
            Log.w(TAG, "SoundPool failed to load sampleId=$sampleId status=$status")
            false
          }
        }
        if (shouldPlay) {
          sp.play(sampleId, 0.7f, 0.7f, 1, 0, 1f)
        }
      }

      for (name in ALLOWED_SOUNDS) {
        try {
          ctx.assets.openFd("flutter_assets/assets/sounds/$name.wav").use { afd ->
            val id = newPool.load(afd, 1)
            if (id != 0) {
              soundIds[name] = id
            } else {
              Log.w(TAG, "SoundPool.load returned 0 for $name")
            }
          }
        } catch (e: Exception) {
          Log.w(TAG, "Failed to preload sound asset '$name'", e)
        }
      }
      pool = newPool
      return newPool
    }
  }

  fun register(context: Context, messenger: BinaryMessenger) {
    release()
    appContext = context.applicationContext

    MethodChannel(messenger, CHANNEL).setMethodCallHandler { call, result ->
      if (call.method != "play") {
        result.notImplemented()
        return@setMethodCallHandler
      }
      val name = call.argument<String>("name") ?: "tap"
      if (name !in ALLOWED_SOUNDS) {
        result.error("INVALID_SOUND", "Unknown sound name: $name", null)
        return@setMethodCallHandler
      }
      val ctx = appContext
      if (ctx == null) {
        result.error("AUDIO_UNAVAILABLE", "Audio context unavailable", null)
        return@setMethodCallHandler
      }
      val activePool = ensureInitialized(ctx)
      val sampleId = synchronized(this) { soundIds[name] }
      if (sampleId == null) {
        result.error("AUDIO_UNAVAILABLE", "Sound '$name' is not loaded", null)
        return@setMethodCallHandler
      }
      val readyNow = synchronized(this) {
        if (sampleId in readyIds) {
          true
        } else {
          pendingPlay.add(sampleId)
          false
        }
      }
      if (readyNow) {
        activePool.play(sampleId, 0.7f, 0.7f, 1, 0, 1f)
      }
      result.success(null)
    }
  }

  fun release() {
    val old = synchronized(this) {
      soundIds.clear()
      readyIds.clear()
      pendingPlay.clear()
      val p = pool
      pool = null
      p
    }
    old?.release()
    appContext = null
  }
}
